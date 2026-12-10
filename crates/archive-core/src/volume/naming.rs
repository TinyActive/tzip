//! Volume file names: generating them for new archives and finding the whole set from any one file.

use super::zipspan;
use crate::error::{ArchiveError, Result};
use crate::fsutil::same_path;
use crate::options::VolumeStyle;
use std::fs;
use std::path::{Path, PathBuf};

pub(crate) const MIN_VOLUME_SIZE: u64 = 64 * 1024;
/// Volume numbers must fit the 16-bit disk fields of a spanned ZIP; the same cap is applied to numbered volumes.
pub(crate) const MAX_VOLUMES: u64 = 65_534;
/// How far past a gap to look for volumes that would prove a middle volume is missing.
const GAP_PROBE: u64 = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SetKind {
    Numbered,
    ZipSpan,
}

#[derive(Debug)]
pub(crate) struct VolumeSet {
    pub kind: SetKind,
    /// In reading order. For a spanned ZIP the last entry is the `.zip` file.
    pub paths: Vec<PathBuf>,
}

pub(crate) fn numbered_path(output: &Path, n: u64) -> PathBuf {
    let mut s = output.as_os_str().to_os_string();
    s.push(format!(".{n:03}"));
    PathBuf::from(s)
}

/// `name.z01`-style path of the `n`th (1-based) non-final disk of a spanned ZIP whose last disk is `output`.
pub(crate) fn span_path(output: &Path, n: u64) -> PathBuf {
    let upper = output.extension().is_some_and(|e| e.to_string_lossy().chars().all(|c| c.is_ascii_uppercase()));
    output.with_extension(format!("{}{n:02}", if upper { 'Z' } else { 'z' }))
}

pub(crate) fn is_file(p: &Path) -> bool {
    fs::metadata(p).is_ok_and(|m| m.is_file())
}

fn name_of(p: &Path) -> Option<String> {
    p.file_name().map(|n| n.to_string_lossy().into_owned())
}

/// `name.ext.007` -> (`name.ext`, 7, 3)
fn numeric_suffix(name: &str) -> Option<(&str, u64, usize)> {
    let (base, ext) = name.rsplit_once('.')?;
    if base.is_empty() || ext.len() < 3 || !ext.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((base, ext.parse().ok()?, ext.len()))
}

/// `name.z07` -> (`name`, 7, is_upper)
fn span_suffix(name: &str) -> Option<(&str, u64, bool)> {
    let (base, ext) = name.rsplit_once('.')?;
    let mut chars = ext.chars();
    let z = chars.next()?;
    let digits = chars.as_str();
    if base.is_empty() || !matches!(z, 'z' | 'Z') || digits.len() < 2 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((base, digits.parse().ok()?, z == 'Z'))
}

/// The name an archive has without its volume suffix: `a.zip.001` -> `a.zip`, `a.z01` -> `a.zip`. Other names are unchanged.
pub(crate) fn logical_path(path: &Path) -> PathBuf {
    let Some(name) = name_of(path) else { return path.to_path_buf() };
    if let Some((base, _, _)) = numeric_suffix(&name) {
        return path.with_file_name(base);
    }
    if let Some((base, _, upper)) = span_suffix(&name) {
        return path.with_file_name(format!("{base}.{}", if upper { "ZIP" } else { "zip" }));
    }
    path.to_path_buf()
}

/// True when `candidate` is one of the volume files that creating `output` with `style` produces
/// (used to keep an archive from being added to itself).
pub(crate) fn is_part_of_output(candidate: &Path, output: &Path, style: VolumeStyle) -> bool {
    let (Some(cn), Some(on)) = (name_of(candidate), name_of(output)) else { return false };
    let same_dir = match (candidate.parent(), output.parent()) {
        (Some(a), Some(b)) => same_path(a, b),
        _ => false,
    };
    if !same_dir {
        return false;
    }
    match style {
        VolumeStyle::Numbered => numeric_suffix(&cn).is_some_and(|(base, _, _)| base.eq_ignore_ascii_case(&on)),
        VolumeStyle::ZipSpan => {
            let stem = output.with_extension("");
            let stem = name_of(&stem).unwrap_or_default();
            span_suffix(&cn).is_some_and(|(base, _, _)| base.eq_ignore_ascii_case(&stem))
        }
    }
}

/// The first existing file among the paths a new volume set would use (so that nothing is replaced by accident).
pub(crate) fn first_existing(output: &Path, style: VolumeStyle) -> Option<PathBuf> {
    let candidates = match style {
        VolumeStyle::Numbered => vec![numbered_path(output, 1)],
        VolumeStyle::ZipSpan => vec![output.to_path_buf(), span_path(output, 1)],
    };
    candidates.into_iter().find(|p| fs::symlink_metadata(p).is_ok())
}

/// Finds the whole volume set that `path` belongs to. Returns `None` for an ordinary single-file archive.
pub(crate) fn resolve(path: &Path) -> Result<Option<VolumeSet>> {
    let Some(name) = name_of(path) else { return Ok(None) };
    if let Some((base, given, width)) = numeric_suffix(&name) {
        let name_of_nth = |n: u64| path.with_file_name(format!("{base}.{n:03}"));
        if !is_file(&name_of_nth(1)) {
            // Names such as `report.2024` are not volumes; three digits (`.002`) clearly are.
            return if width == 3 && given >= 2 { Err(ArchiveError::MissingVolume(name_of_nth(1))) } else { Ok(None) };
        }
        let (paths, missing) = collect_contiguous(&name_of_nth, given)?;
        return match missing {
            Some(m) => Err(ArchiveError::MissingVolume(m)),
            None => Ok(Some(VolumeSet { kind: SetKind::Numbered, paths })),
        };
    }
    if let Some((base, given, upper)) = span_suffix(&name) {
        let last = path.with_file_name(format!("{base}.{}", if upper { "ZIP" } else { "zip" }));
        let z = if upper { 'Z' } else { 'z' };
        let name_of_nth = |n: u64| path.with_file_name(format!("{base}.{z}{n:02}"));
        let (mut paths, missing) = collect_contiguous(&name_of_nth, given)?;
        if let Some(m) = missing {
            return Err(ArchiveError::MissingVolume(m));
        }
        if !is_file(&last) {
            return Err(ArchiveError::MissingVolume(last));
        }
        paths.push(last);
        return Ok(Some(VolumeSet { kind: SetKind::ZipSpan, paths }));
    }
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) {
        let upper = path.extension().is_some_and(|e| e.to_string_lossy().chars().all(|c| c.is_ascii_uppercase()));
        let z = if upper { 'Z' } else { 'z' };
        let first = path.with_extension(format!("{z}01"));
        if is_file(&first) && zipspan::is_last_disk(path) {
            let name_of_nth = |n: u64| path.with_extension(format!("{z}{n:02}"));
            let (mut paths, missing) = collect_contiguous(&name_of_nth, 1)?;
            if let Some(m) = missing {
                return Err(ArchiveError::MissingVolume(m));
            }
            paths.push(path.to_path_buf());
            return Ok(Some(VolumeSet { kind: SetKind::ZipSpan, paths }));
        }
    }
    Ok(None)
}

/// Collects volumes 1, 2, 3, ... while they exist. The second value is the first missing volume when the set is
/// provably incomplete (the volume the user gave lies beyond the gap, or later volumes exist after it).
fn collect_contiguous(nth: &dyn Fn(u64) -> PathBuf, given: u64) -> Result<(Vec<PathBuf>, Option<PathBuf>)> {
    let mut paths = Vec::new();
    let mut n = 1;
    while n <= MAX_VOLUMES && is_file(&nth(n)) {
        paths.push(nth(n));
        n += 1;
    }
    let beyond_gap = given > paths.len() as u64 || (n + 1..=n + GAP_PROBE).any(|k| k <= MAX_VOLUMES && is_file(&nth(k)));
    Ok((paths, beyond_gap.then(|| nth(n))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(numbered_path(Path::new("d/a.zip"), 7), PathBuf::from("d/a.zip.007"));
        assert_eq!(numbered_path(Path::new("a.tar.gz"), 1000), PathBuf::from("a.tar.gz.1000"));
        assert_eq!(span_path(Path::new("d/a.zip"), 3), PathBuf::from("d/a.z03"));
        assert_eq!(span_path(Path::new("A.ZIP"), 12), PathBuf::from("A.Z12"));
        assert_eq!(logical_path(Path::new("x/a.tar.gz.002")), PathBuf::from("x/a.tar.gz"));
        assert_eq!(logical_path(Path::new("a.z01")), PathBuf::from("a.zip"));
        assert_eq!(logical_path(Path::new("a.zip")), PathBuf::from("a.zip"));
        assert_eq!(logical_path(Path::new("report.12")), PathBuf::from("report.12"));
    }

    #[test]
    fn part_detection() {
        let out = Path::new("d/a.zip");
        assert!(is_part_of_output(Path::new("d/a.zip.003"), out, VolumeStyle::Numbered));
        assert!(!is_part_of_output(Path::new("d/b.zip.003"), out, VolumeStyle::Numbered));
        assert!(!is_part_of_output(Path::new("e/a.zip.003"), out, VolumeStyle::Numbered));
        assert!(is_part_of_output(Path::new("d/a.z02"), out, VolumeStyle::ZipSpan));
        assert!(!is_part_of_output(Path::new("d/a.zip.003"), out, VolumeStyle::ZipSpan));
    }
}
