use crate::codec::Encoder;
use crate::control::{Control, Operation, Phase, Progress, TrackedReader, Tracker};
use crate::engine::{Engine, Mode};
use crate::entry::{system_time_to_unix, unix_to_zip_datetime};
use crate::error::{ArchiveError, Result};
use crate::format::{ArchiveFormat, Codec};
use crate::fsutil::{absolute, display_name};
use crate::options::{CompressionLevel, CreateOptions, SafetyLimits, Secret, UnreadablePolicy};
use crate::report::{CreateReport, SkippedItem};
use crate::sources::{scan_sources, SourceItem, SourceKind};
use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Write};
use std::path::Path;
use std::time::Instant;
use tempfile::NamedTempFile;

const BIG_FILE: u64 = 2 * 1024 * 1024 * 1024;

pub(crate) fn prepare_output(output: &Path, overwrite: bool) -> Result<NamedTempFile> {
    if output.as_os_str().is_empty() {
        return Err(ArchiveError::InvalidInput("no output path given".into()));
    }
    if let Ok(m) = fs::symlink_metadata(output) {
        if m.is_dir() {
            return Err(ArchiveError::InvalidInput(format!("{} is a directory", output.display())));
        }
        if !overwrite {
            return Err(ArchiveError::OutputExists(output.to_path_buf()));
        }
    }
    let dir = absolute(output).parent().map(Path::to_path_buf).unwrap_or_else(|| ".".into());
    fs::create_dir_all(&dir).map_err(|e| ArchiveError::io(format!("cannot create {}", dir.display()), e))?;
    tempfile::Builder::new()
        .prefix(".tzip-")
        .suffix(".tmp")
        .tempfile_in(&dir)
        .map_err(|e| ArchiveError::io(format!("cannot create a temporary file in {}", dir.display()), e))
}

pub(crate) fn commit_output(temp: NamedTempFile, output: &Path, overwrite: bool) -> Result<()> {
    let ctx = || format!("cannot write {}", output.display());
    if overwrite {
        temp.persist(output).map_err(|e| ArchiveError::io(ctx(), e.error))?;
    } else {
        temp.persist_noclobber(output).map_err(|e| {
            if e.error.kind() == io::ErrorKind::AlreadyExists {
                ArchiveError::OutputExists(output.to_path_buf())
            } else {
                ArchiveError::io(ctx(), e.error)
            }
        })?;
    }
    sync_parent_dir(output);
    Ok(())
}

/// Makes the rename durable (a power loss right after it could otherwise lose the new name). Best effort, Unix only.
#[cfg(unix)]
fn sync_parent_dir(output: &Path) {
    if let Some(dir) = absolute(output).parent() {
        if let Ok(f) = File::open(dir) {
            let _ = f.sync_all();
        }
    }
}

#[cfg(not(unix))]
fn sync_parent_dir(_output: &Path) {}

pub(crate) fn finish_file(w: BufWriter<File>) -> Result<u64> {
    let file = w.into_inner().map_err(|e| ArchiveError::io("cannot flush output", e.into_error()))?;
    file.sync_all().map_err(|e| ArchiveError::io("cannot sync output", e))?;
    Ok(file.metadata().map(|m| m.len()).unwrap_or(0))
}

pub fn create_archive(opts: &CreateOptions, ctl: &Control) -> Result<CreateReport> {
    let started = Instant::now();
    let fmt = opts.format;
    if fmt.is_single_stream() {
        return Err(ArchiveError::InvalidInput(format!("{fmt} compresses a single file; use the compress command instead of create")));
    }
    if opts.sources.is_empty() {
        return Err(ArchiveError::InvalidInput("no input files or folders given".into()));
    }
    let password = match &opts.password {
        Some(p) if p.expose().is_empty() => None,
        Some(p) if fmt.capabilities().password => Some(p.expose().to_string()),
        Some(_) => {
            return Err(ArchiveError::Unsupported(format!("{fmt} archives cannot be encrypted (only ZIP and TZIP support passwords)")))
        }
        None => None,
    };
    let chosen_block_log2 = match (fmt, opts.block_size) {
        (ArchiveFormat::Tzip, n) if n > 0 => Some(
            crate::tzip::block_log2_for(n)
                .ok_or_else(|| ArchiveError::InvalidInput(format!("invalid block size {n} (use a power of two from 65536 to 67108864)")))?,
        ),
        _ => None,
    };
    if opts.level == CompressionLevel::Store && !fmt.capabilities().store_level {
        return Err(ArchiveError::Unsupported(format!("the 'store' level is not available for {fmt}")));
    }
    if let Some(size) = opts.volume_size {
        crate::volume::validate(fmt, opts.volume_style, size)?;
        if let Some(existing) = crate::volume::first_existing(&opts.output, opts.volume_style).filter(|_| !opts.overwrite) {
            return Err(ArchiveError::OutputExists(existing));
        }
    } else if let Ok(m) = fs::symlink_metadata(&opts.output) {
        if !opts.overwrite && !m.is_dir() {
            return Err(ArchiveError::OutputExists(opts.output.clone()));
        }
    }

    let mut tracker = Tracker::new(ctl, Operation::Create);
    tracker.emit(Phase::Scanning, true);
    let scan = scan_sources(
        &opts.sources,
        opts.include_root_dir,
        &opts.output,
        opts.volume_size.map(|_| opts.volume_style),
        opts.on_unreadable,
        ctl,
    )?;
    let mut tracker = tracker.with_totals(Some(scan.items.len() as u64), Some(scan.total_bytes));
    tracker.start();

    let temp = prepare_output(&opts.output, opts.overwrite || opts.volume_size.is_some())?;
    let file = temp.as_file().try_clone().map_err(|e| ArchiveError::io("cannot open temporary file", e))?;
    let writer = BufWriter::with_capacity(256 * 1024, file);
    let mut skipped = scan.skipped;
    let (mut warnings, mut threads_used) = (Vec::<String>::new(), 1usize);
    let (files, dirs, out_len) = match fmt {
        ArchiveFormat::Zip => write_zip(writer, &scan.items, opts, password.as_deref(), &mut tracker, &mut skipped, &mut warnings)?,
        ArchiveFormat::Tzip => {
            let block_log2 = chosen_block_log2.unwrap_or_else(|| crate::tzip::auto_block_log2(opts.level, scan.total_bytes));
            let zstd_level = if opts.level == CompressionLevel::Store { 0 } else { opts.level.for_codec(Codec::Zstd)? };
            let params = crate::tzip::WriteParams {
                block_log2,
                zstd_level,
                store: opts.level == CompressionLevel::Store,
                threads: opts.threads,
                password: password.as_deref(),
                total_bytes: scan.total_bytes,
                long_range: crate::tzip::long_range(zstd_level, block_log2),
            };
            let out = crate::tzip::write_tzip(writer, &scan.items, opts, &params, &mut tracker, &mut skipped)?;
            warnings.extend(out.warnings);
            threads_used = out.threads;
            (out.files, out.dirs, out.len)
        }
        _ => write_tar(writer, &scan.items, opts, &mut tracker, &mut skipped, &mut warnings)?,
    };
    tracker.check_cancelled()?;
    let verified = opts.verify.unwrap_or(fmt == ArchiveFormat::Tzip);
    if verified {
        verify_output(temp.path(), password.as_deref(), opts.threads, ctl)?;
    }
    let (volumes, out_len) = match opts.volume_size {
        Some(size) => {
            let volumes = crate::volume::commit_volumes(temp, &opts.output, size, opts.volume_style, opts.overwrite, ctl)?;
            let total = volumes.iter().map(|p| fs::metadata(p).map(|m| m.len()).unwrap_or(0)).sum();
            (volumes, total)
        }
        None => {
            commit_output(temp, &opts.output, opts.overwrite)?;
            (vec![opts.output.clone()], out_len)
        }
    };
    let bytes_in = tracker.bytes_done;
    tracker.finish();
    Ok(CreateReport {
        format: fmt,
        output: volumes[0].clone(),
        volumes,
        files,
        directories: dirs,
        bytes_in,
        bytes_out: out_len,
        skipped,
        warnings,
        threads_used,
        verified,
        duration_secs: started.elapsed().as_secs_f64(),
    })
}

/// Reads the finished (still temporary) archive back completely and fails if anything is wrong,
/// so that a damaged archive is never moved to its final name. Progress is reported as Phase::Verifying.
fn verify_output(path: &Path, password: Option<&str>, threads: usize, ctl: &Control) -> Result<()> {
    let format = crate::format::detect_format(path)?;
    let mut quiet = Control::new().with_cancel(ctl.cancel.clone());
    if let Some(cb) = ctl.on_progress.clone() {
        quiet = quiet.with_progress(move |p| {
            if p.phase != Phase::Finished {
                cb(&Progress { operation: Operation::Create, phase: Phase::Verifying, ..p.clone() });
            }
        });
    }
    let out = Engine::new(&quiet, Operation::Test, Mode::Test, &SafetyLimits::unlimited(), false, &[])
        .with_password(password.map(Secret::new))
        .with_threads(threads)
        .run(path, format)?;
    match out.failed.first() {
        None => Ok(()),
        Some(f) => Err(ArchiveError::Corrupt(format!("verification of the new archive failed at {}: {}", f.path, f.error.message))),
    }
}

pub(crate) fn open_source(item: &SourceItem, policy: UnreadablePolicy, skipped: &mut Vec<SkippedItem>) -> Result<Option<File>> {
    match File::open(&item.fs_path) {
        Ok(f) => Ok(Some(f)),
        Err(e) if policy == UnreadablePolicy::Skip => {
            skipped.push(SkippedItem { path: display_name(&item.fs_path), reason: format!("cannot read: {e}") });
            Ok(None)
        }
        Err(e) => Err(ArchiveError::io(format!("cannot read {}", item.fs_path.display()), e)),
    }
}

fn changed_warning(name: &str, expected: u64, read: u64) -> String {
    format!("{name}: the file changed while it was being archived ({expected} bytes expected, {read} read)")
}

fn write_zip(
    writer: BufWriter<File>,
    items: &[SourceItem],
    opts: &CreateOptions,
    password: Option<&str>,
    tracker: &mut Tracker<'_>,
    skipped: &mut Vec<SkippedItem>,
    warnings: &mut Vec<String>,
) -> Result<(u64, u64, u64)> {
    use zip::write::SimpleFileOptions;
    let mut zip = zip::ZipWriter::new(writer);
    let (mut files, mut dirs) = (0u64, 0u64);
    let method = if opts.level == CompressionLevel::Store { zip::CompressionMethod::Stored } else { zip::CompressionMethod::Deflated };
    let zerr = |e| ArchiveError::from_zip(e, "cannot write ZIP entry");
    for item in items {
        tracker.begin_entry(&item.name)?;
        let mut o = SimpleFileOptions::default().compression_method(method).compression_level(opts.level.zip_level());
        if let Some(t) = item.mtime {
            o = o.last_modified_time(unix_to_zip_datetime(system_time_to_unix(t)));
        }
        if let Some(m) = item.mode {
            o = o.unix_permissions(m);
        }
        match item.kind {
            SourceKind::Dir => {
                let dir_opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
                let dir_opts = match item.mtime {
                    Some(t) => dir_opts.last_modified_time(unix_to_zip_datetime(system_time_to_unix(t))),
                    None => dir_opts,
                };
                zip.add_directory(format!("{}/", item.name), dir_opts).map_err(zerr)?;
                dirs += 1;
            }
            SourceKind::File => {
                let Some(mut f) = open_source(item, opts.on_unreadable, skipped)? else {
                    tracker.finish_entry();
                    continue;
                };
                if item.size >= BIG_FILE {
                    o = o.large_file(true);
                }
                if let Some(pw) = password {
                    o = o.with_aes_encryption(zip::AesMode::Aes256, pw);
                }
                zip.start_file(&item.name, o).map_err(zerr)?;
                let copied = tracker.copy(&mut f, &mut zip, |_| Ok(()))?;
                if copied != item.size {
                    warnings.push(changed_warning(&item.name, item.size, copied));
                }
                files += 1;
            }
        }
        tracker.finish_entry();
    }
    let mut w = zip.finish().map_err(zerr)?;
    w.flush().map_err(|e| ArchiveError::io("cannot flush output", e))?;
    let len = finish_file(w)?;
    Ok((files, dirs, len))
}

fn write_tar(
    writer: BufWriter<File>,
    items: &[SourceItem],
    opts: &CreateOptions,
    tracker: &mut Tracker<'_>,
    skipped: &mut Vec<SkippedItem>,
    warnings: &mut Vec<String>,
) -> Result<(u64, u64, u64)> {
    let enc = Encoder::new(opts.format.codec(), opts.level, writer)?;
    let mut builder = tar::Builder::new(enc);
    builder.follow_symlinks(false);
    let (mut files, mut dirs) = (0u64, 0u64);
    for item in items {
        tracker.begin_entry(&item.name)?;
        let mut header = tar::Header::new_gnu();
        header.set_uid(0);
        header.set_gid(0);
        header.set_mtime(item.mtime.map(|t| system_time_to_unix(t).max(0) as u64).unwrap_or(0));
        match item.kind {
            SourceKind::Dir => {
                header.set_entry_type(tar::EntryType::Directory);
                header.set_mode(item.mode.unwrap_or(0o755) & 0o777);
                header.set_size(0);
                builder
                    .append_data(&mut header, format!("{}/", item.name), io::empty())
                    .map_err(|e| ArchiveError::io(format!("cannot add {}", item.name), e))?;
                dirs += 1;
            }
            SourceKind::File => {
                let Some(mut f) = open_source(item, opts.on_unreadable, skipped)? else {
                    tracker.finish_entry();
                    continue;
                };
                header.set_entry_type(tar::EntryType::Regular);
                header.set_mode(item.mode.unwrap_or(0o644) & 0o777);
                header.set_size(item.size);
                // The header already holds the size seen by the scan: archive exactly that many bytes or fail.
                let before = tracker.bytes_done;
                let mut reader = TrackedReader { inner: (&mut f).take(item.size), tracker: &mut *tracker, error: None };
                let res = builder.append_data(&mut header, &item.name, &mut reader);
                if let Some(e) = reader.error.take() {
                    return Err(e);
                }
                if tracker.bytes_done - before < item.size {
                    return Err(ArchiveError::Io {
                        context: format!("{} changed while it was being archived", item.name),
                        source: io::Error::other("the file became shorter"),
                    });
                }
                res.map_err(|e| ArchiveError::io(format!("cannot add {}", item.name), e))?;
                if f.read(&mut [0u8; 1]).is_ok_and(|n| n > 0) {
                    warnings.push(format!(
                        "{}: the file grew while it was being archived; only the first {} bytes were stored",
                        item.name, item.size
                    ));
                }
                files += 1;
            }
        }
        tracker.finish_entry();
    }
    builder.finish().map_err(|e| ArchiveError::io("cannot finish TAR stream", e))?;
    let enc = builder.into_inner().map_err(|e| ArchiveError::io("cannot finish TAR stream", e))?;
    let w = enc.finish().map_err(|e| ArchiveError::io("cannot finish compression", e))?;
    let len = finish_file(w)?;
    Ok((files, dirs, len))
}
