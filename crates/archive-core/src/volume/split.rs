//! Turns a finished archive into volumes.

use super::naming::{is_file, numbered_path, span_path, MAX_VOLUMES};
use super::zipspan::{self, MARKER};
use crate::control::{Control, Operation, Tracker};
use crate::create::commit_output;
use crate::error::{ArchiveError, Result};
use crate::fsutil::absolute;
use crate::options::VolumeStyle;
use std::fs::{self, File};
use std::io::{self, BufWriter, Cursor, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

/// Splits the finished archive `temp` into volumes of at most `size` bytes next to `output` and returns the files written.
///
/// Every volume is first written to a temporary file in the destination folder and the set is renamed into place only once all of
/// it is complete, so a failure or cancellation leaves no partial set behind.
pub(crate) fn commit_volumes(
    temp: NamedTempFile,
    output: &Path,
    size: u64,
    style: VolumeStyle,
    overwrite: bool,
    ctl: &Control,
) -> Result<Vec<PathBuf>> {
    let len = temp.as_file().metadata().map_err(|e| ArchiveError::io("cannot read the new archive", e))?.len();
    let open = || File::open(temp.path()).map_err(|e| ArchiveError::io("cannot read the new archive", e));
    match style {
        VolumeStyle::Numbered => {
            let count = len.div_ceil(size).max(1);
            if count > MAX_VOLUMES {
                return Err(too_many());
            }
            let names: Vec<PathBuf> = (1..=count).map(|i| numbered_path(output, i)).collect();
            if count == 1 {
                commit_output(temp, &names[0], overwrite)?;
            } else {
                let lens: Vec<u64> = (0..count).map(|i| if i + 1 < count { size } else { len - size * (count - 1) }).collect();
                let mut src = open()?;
                let parts = write_parts(&mut src, &lens, &names, ctl)?;
                ctl.check_cancelled()?;
                publish(parts, &names, overwrite)?;
            }
            if overwrite {
                remove_stale(|i| numbered_path(output, i), count + 1);
            }
            Ok(names)
        }
        VolumeStyle::ZipSpan => {
            let mut src = open()?;
            let plan = zipspan::plan(&mut src, len, size, temp.path())?;
            let disks = plan.disk_lens.len() as u64;
            if disks == 1 {
                commit_output(temp, output, overwrite)?;
                if overwrite {
                    remove_stale(|i| span_path(output, i), 1);
                }
                return Ok(vec![output.to_path_buf()]);
            }
            let mut names: Vec<PathBuf> = (1..disks).map(|i| span_path(output, i)).collect();
            names.push(output.to_path_buf());
            src.seek(SeekFrom::Start(0)).map_err(|e| ArchiveError::io("cannot read the new archive", e))?;
            let mut chain = Cursor::new(MARKER).chain((&mut src).take(plan.head_len)).chain(Cursor::new(plan.tail));
            let parts = write_parts(&mut chain, &plan.disk_lens, &names, ctl)?;
            ctl.check_cancelled()?;
            publish(parts, &names, overwrite)?;
            if overwrite {
                remove_stale(|i| span_path(output, i), disks);
            }
            Ok(names)
        }
    }
}

fn too_many() -> ArchiveError {
    ArchiveError::InvalidInput(format!("too many volumes (more than {MAX_VOLUMES}); use a larger volume size"))
}

fn write_parts(source: &mut dyn Read, lens: &[u64], names: &[PathBuf], ctl: &Control) -> Result<Vec<NamedTempFile>> {
    let dir = absolute(&names[0]).parent().map(Path::to_path_buf).unwrap_or_else(|| ".".into());
    let mut tracker = Tracker::new(ctl, Operation::Create).with_totals(Some(lens.len() as u64), Some(lens.iter().sum()));
    tracker.start();
    let mut parts = Vec::with_capacity(lens.len());
    for (len, name) in lens.iter().zip(names) {
        tracker.begin_entry(&name.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())?;
        let tmp = tempfile::Builder::new()
            .prefix(".tzip-")
            .suffix(".tmp")
            .tempfile_in(&dir)
            .map_err(|e| ArchiveError::io(format!("cannot create a temporary file in {}", dir.display()), e))?;
        let file = tmp.as_file().try_clone().map_err(|e| ArchiveError::io("cannot open temporary file", e))?;
        let mut w = BufWriter::with_capacity(256 * 1024, file);
        let copied = tracker.copy(&mut (&mut *source).take(*len), &mut w, |_| Ok(()))?;
        if copied != *len {
            return Err(ArchiveError::Corrupt("the new archive is shorter than expected".into()));
        }
        w.flush().map_err(|e| ArchiveError::io("cannot write a volume", e))?;
        let file = w.into_inner().map_err(|e| ArchiveError::io("cannot write a volume", e.into_error()))?;
        file.sync_all().map_err(|e| ArchiveError::io("cannot sync a volume", e))?;
        tracker.finish_entry();
        parts.push(tmp);
    }
    Ok(parts)
}

fn publish(parts: Vec<NamedTempFile>, names: &[PathBuf], overwrite: bool) -> Result<()> {
    let mut done: Vec<&PathBuf> = Vec::new();
    for (tmp, name) in parts.into_iter().zip(names) {
        let ctx = || format!("cannot write {}", name.display());
        let res = if overwrite {
            tmp.persist(name).map(|_| ()).map_err(|e| ArchiveError::io(ctx(), e.error))
        } else {
            tmp.persist_noclobber(name).map(|_| ()).map_err(|e| {
                if e.error.kind() == io::ErrorKind::AlreadyExists {
                    ArchiveError::OutputExists(name.clone())
                } else {
                    ArchiveError::io(ctx(), e.error)
                }
            })
        };
        if let Err(e) = res {
            for p in done {
                let _ = fs::remove_file(p);
            }
            return Err(e);
        }
        done.push(name);
    }
    Ok(())
}

/// Removes leftover volumes of an older, larger set that has just been replaced (best effort).
fn remove_stale(path: impl Fn(u64) -> PathBuf, first: u64) {
    let mut i = first;
    while i <= MAX_VOLUMES {
        let p = path(i);
        if !is_file(&p) || fs::remove_file(&p).is_err() {
            break;
        }
        i += 1;
    }
}
