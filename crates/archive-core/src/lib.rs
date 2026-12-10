//! Archive engine: create, list, test and safely extract archives.
//!
//! Archives can also be split into volumes (.001, .002, ... or the spanned-ZIP .z01, ... layout).
//!
//! Supported: ZIP (Store/Deflate, optional AES-256), TZIP (parallel zstd blocks, optional encryption), TAR, TAR.GZ, TAR.BZ2, TAR.XZ, TAR.ZST
//! and the single-file stream formats GZ, BZ2, XZ and ZST.

mod codec;
mod control;
mod create;
mod engine;
mod entry;
mod error;
mod format;
mod fsutil;
mod options;
mod report;
pub mod safe_path;
mod sources;
mod stream;
mod tzip;
mod volume;

use engine::{Engine, ExtractState, Mode};
use std::path::{Path, PathBuf};
use std::time::Instant;

pub use control::{CancellationToken, ConflictCallback, ConflictInfo, Control, Operation, Phase, Progress, ProgressCallback, Resolution};
pub use create::create_archive;
pub use entry::{ArchiveEntry, EntryKind};
pub use error::{ArchiveError, ErrorInfo, ErrorKind, Result};
pub use format::{detect_format, ArchiveFormat, Codec, FormatCapabilities};
pub use options::{CompressionLevel, CreateOptions, ExtractOptions, OverwritePolicy, SafetyLimits, Secret, UnreadablePolicy, VolumeStyle};
pub use report::{ArchiveListing, CreateReport, ExtractReport, FailedItem, SkippedItem, StreamReport, TestReport};
pub use stream::{compress_file, decompress_file, default_compress_output, default_decompress_output};

/// Lists the entries of an archive without extracting anything.
///
/// `password` is only needed for TZIP archives made with a password (their index is encrypted).
pub fn list_archive(path: &Path, password: Option<&Secret>, limits: &SafetyLimits, ctl: &Control) -> Result<ArchiveListing> {
    let format = detect_format(path)?;
    let strict = cfg!(windows);
    let out = Engine::new(ctl, Operation::List, Mode::List, limits, strict, &[]).with_password(password.cloned()).run(path, format)?;
    let (volumes, archive_size) = volume::volume_info(path)?;
    let mut listing = ArchiveListing {
        format,
        archive_size,
        file_count: 0,
        dir_count: 0,
        total_size: 0,
        total_compressed_size: None,
        unsafe_entry_count: 0,
        encrypted: false,
        volume_count: volumes.len() as u32,
        entries: out.entries,
    };
    let mut compressed = Some(0u64);
    for e in &listing.entries {
        match e.kind {
            EntryKind::Dir => listing.dir_count += 1,
            EntryKind::File => {
                listing.file_count += 1;
                listing.total_size += e.size;
            }
            _ => {}
        }
        listing.unsafe_entry_count += e.unsafe_reason.is_some() as u64;
        listing.encrypted |= e.encrypted;
        compressed = match (compressed, e.compressed_size) {
            (Some(c), Some(n)) => Some(c + n),
            _ => None,
        };
    }
    listing.total_compressed_size = if format.is_tar() { None } else { compressed };
    Ok(listing)
}

/// Reads every entry completely to verify checksums and stream integrity. Nothing is written to disk.
pub fn test_archive(path: &Path, password: Option<&Secret>, limits: &SafetyLimits, ctl: &Control) -> Result<TestReport> {
    test_archive_with_threads(path, password, limits, 0, ctl)
}

/// Like [`test_archive`] with an explicit number of worker threads for formats that verify in parallel (`0` = automatic).
pub fn test_archive_with_threads(
    path: &Path,
    password: Option<&Secret>,
    limits: &SafetyLimits,
    threads: usize,
    ctl: &Control,
) -> Result<TestReport> {
    let started = Instant::now();
    let format = detect_format(path)?;
    let out = Engine::new(ctl, Operation::Test, Mode::Test, limits, cfg!(windows), &[])
        .with_password(password.cloned())
        .with_threads(threads)
        .run(path, format)?;
    Ok(TestReport {
        format,
        files: out.files,
        directories: out.dirs,
        bytes: out.bytes,
        issues: out.failed,
        unsafe_entries: out.unsafe_entries,
        duration_secs: started.elapsed().as_secs_f64(),
    })
}

/// Extracts an archive into `opts.output_dir`.
///
/// Entries that cannot be extracted (unsafe paths, links, conflicts, damaged entries) are
/// listed in the report; fatal problems (cancellation, safety limits, wrong password,
/// a damaged TAR stream) abort with an error.
pub fn extract_archive(path: &Path, opts: &ExtractOptions, ctl: &Control) -> Result<ExtractReport> {
    let started = Instant::now();
    if opts.output_dir.as_os_str().is_empty() {
        return Err(ArchiveError::InvalidInput("no output folder given".into()));
    }
    let format = detect_format(path)?;
    let mode = Mode::Extract(Box::new(ExtractState::new(opts)));
    let out = Engine::new(ctl, Operation::Extract, mode, &opts.limits, opts.strict_windows_names, &opts.select)
        .with_password(opts.password.clone())
        .with_threads(opts.threads)
        .with_exact_paths(&opts.select_exact)
        .run(path, format)?;
    Ok(ExtractReport {
        format,
        output_dir: opts.output_dir.clone(),
        files: out.files,
        directories: out.dirs,
        bytes: out.bytes,
        skipped: out.skipped,
        failed: out.failed,
        duration_secs: started.elapsed().as_secs_f64(),
    })
}

/// The folder an archive extracts to by default: next to the archive, named like it without the extension.
pub fn default_extract_dir(archive: &Path) -> PathBuf {
    let archive = &volume::logical_path(archive);
    let name = archive.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let stem = ArchiveFormat::from_path_extension(archive)
        .and_then(|f| f.strip_extension(&name))
        .unwrap_or_else(|| archive.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "extracted".into()));
    let stem = if stem.is_empty() { "extracted".to_string() } else { stem };
    archive.with_file_name(stem)
}
