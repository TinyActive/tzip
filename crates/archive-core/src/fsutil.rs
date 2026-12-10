use crate::error::{ArchiveError, Result};
use std::fs::Metadata;
use std::path::{Path, PathBuf};

/// True for symlinks (and on Windows for junctions); these are never followed.
pub(crate) fn is_link_like(m: &Metadata) -> bool {
    m.file_type().is_symlink()
}

#[cfg(unix)]
pub(crate) fn file_mode(m: &Metadata) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt;
    Some(m.permissions().mode() & 0o7777)
}

#[cfg(not(unix))]
pub(crate) fn file_mode(m: &Metadata) -> Option<u32> {
    Some(if m.is_dir() { 0o755 } else { 0o644 })
}

pub(crate) fn exists_nofollow(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok()
}

/// Returns `dir/name (n).ext` for the first `n` that does not exist.
pub(crate) fn unique_rename(target: &Path) -> Result<PathBuf> {
    let parent = target.parent().unwrap_or_else(|| Path::new(""));
    let stem = target.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = target.extension().map(|s| format!(".{}", s.to_string_lossy())).unwrap_or_default();
    for n in 1..100_000u32 {
        let candidate = parent.join(format!("{stem} ({n}){ext}"));
        if !exists_nofollow(&candidate) {
            return Ok(candidate);
        }
    }
    Err(ArchiveError::InvalidInput(format!("cannot find a free file name for {}", target.display())))
}

pub(crate) fn absolute(p: &Path) -> PathBuf {
    std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf())
}

pub(crate) fn same_path(a: &Path, b: &Path) -> bool {
    let (a, b) = (absolute(a), absolute(b));
    if cfg!(windows) {
        a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy())
    } else {
        a == b
    }
}

pub(crate) fn display_name(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}
