use crate::control::Control;
use crate::error::{ArchiveError, Result};
use crate::fsutil::{absolute, display_name, file_mode, is_link_like, same_path};
use crate::options::{UnreadablePolicy, VolumeStyle};
use crate::report::SkippedItem;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SourceKind {
    File,
    Dir,
}

#[derive(Debug, Clone)]
pub(crate) struct SourceItem {
    pub fs_path: PathBuf,
    pub name: String,
    pub kind: SourceKind,
    pub size: u64,
    pub mtime: Option<SystemTime>,
    pub mode: Option<u32>,
}

#[derive(Debug, Default)]
pub(crate) struct SourceScan {
    pub items: Vec<SourceItem>,
    pub total_bytes: u64,
    pub skipped: Vec<SkippedItem>,
}

struct Scanner<'a> {
    scan: SourceScan,
    names: HashSet<String>,
    exclude: &'a Path,
    volumes: Option<VolumeStyle>,
    policy: UnreadablePolicy,
    ctl: &'a Control,
}

impl Scanner<'_> {
    fn unreadable(&mut self, path: &Path, e: std::io::Error) -> Result<()> {
        match self.policy {
            UnreadablePolicy::Fail => Err(ArchiveError::io(format!("cannot read {}", path.display()), e)),
            UnreadablePolicy::Skip => {
                self.scan.skipped.push(SkippedItem { path: display_name(path), reason: format!("cannot read: {e}") });
                Ok(())
            }
        }
    }

    fn push(&mut self, item: SourceItem) -> Result<()> {
        if !self.names.insert(item.name.clone()) {
            if item.kind == SourceKind::Dir {
                return Ok(());
            }
            return Err(ArchiveError::DuplicateEntry(item.name));
        }
        self.scan.total_bytes += item.size;
        self.scan.items.push(item);
        Ok(())
    }

    fn add_path(&mut self, path: &Path, name: String, top_level: bool, include_dir_entry: bool) -> Result<()> {
        self.ctl.check_cancelled()?;
        if same_path(path, self.exclude) || self.volumes.is_some_and(|s| crate::volume::is_part_of_output(path, self.exclude, s)) {
            return Ok(());
        }
        let meta = match fs::symlink_metadata(path) {
            Ok(m) => m,
            Err(e) => return self.unreadable(path, e),
        };
        if is_link_like(&meta) {
            self.scan.skipped.push(SkippedItem { path: display_name(path), reason: "symbolic link (not followed)".into() });
            return Ok(());
        }
        if meta.is_file() {
            return self.push(SourceItem {
                fs_path: path.to_path_buf(),
                name,
                kind: SourceKind::File,
                size: meta.len(),
                mtime: meta.modified().ok(),
                mode: file_mode(&meta),
            });
        }
        if !meta.is_dir() {
            self.scan.skipped.push(SkippedItem { path: display_name(path), reason: "not a regular file or directory".into() });
            return Ok(());
        }
        if include_dir_entry || !top_level {
            self.push(SourceItem {
                fs_path: path.to_path_buf(),
                name: name.clone(),
                kind: SourceKind::Dir,
                size: 0,
                mtime: meta.modified().ok(),
                mode: file_mode(&meta),
            })?;
        }
        let mut children = match fs::read_dir(path) {
            Ok(rd) => rd.filter_map(|e| e.ok()).map(|e| (e.file_name(), e.path())).collect::<Vec<_>>(),
            Err(e) => return self.unreadable(path, e),
        };
        children.sort();
        for (child_name, child_path) in children {
            let child_name = child_name.to_string_lossy();
            let full = if name.is_empty() { child_name.into_owned() } else { format!("{name}/{child_name}") };
            self.add_path(&child_path, full, false, true)?;
        }
        Ok(())
    }
}

/// Walks the sources without following symbolic links and returns the archive items.
pub(crate) fn scan_sources(
    sources: &[PathBuf],
    include_root_dir: bool,
    exclude: &Path,
    volumes: Option<VolumeStyle>,
    policy: UnreadablePolicy,
    ctl: &Control,
) -> Result<SourceScan> {
    let mut sc = Scanner { scan: SourceScan::default(), names: HashSet::new(), exclude, volumes, policy, ctl };
    for src in sources {
        let meta = fs::symlink_metadata(src).map_err(|e| ArchiveError::io(format!("cannot read {}", src.display()), e))?;
        let abs = absolute(src);
        let base = abs
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .ok_or_else(|| ArchiveError::InvalidInput(format!("cannot determine a name for {}", src.display())))?;
        let is_real_dir = meta.is_dir() && !is_link_like(&meta);
        if is_real_dir && !include_root_dir {
            sc.add_path(src, String::new(), true, false)?;
        } else {
            sc.add_path(src, base, true, true)?;
        }
    }
    Ok(sc.scan)
}
