//! Command-line actions passed by the file manager context menu (see the `archive-shell` crate).
//!
//! `tzip-desktop <action> [--format <id>] [--] <path>...` where `<action>` is one of
//! `open`, `compress`, `compress-dialog`, `extract-here`, `extract-folder`, `extract-to`, `test`.
//! Without a known action, every existing path argument is opened as an archive ("Open with").

use archive_core::ArchiveFormat;
use serde::Serialize;
use std::path::{Path, PathBuf};

const ACTIONS: [&str; 7] = ["open", "compress", "compress-dialog", "extract-here", "extract-folder", "extract-to", "test"];

/// Actions that run to completion without further interaction; the app closes itself afterwards when
/// it was started only to perform them.
pub const QUICK_ACTIONS: [&str; 3] = ["compress", "extract-here", "extract-folder"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LaunchAction {
    pub action: String,
    pub format: Option<ArchiveFormat>,
    pub paths: Vec<String>,
}

impl LaunchAction {
    pub fn is_quick(&self) -> bool {
        QUICK_ACTIONS.contains(&self.action.as_str())
    }

    fn same_kind(&self, other: &LaunchAction) -> bool {
        self.action == other.action && self.format == other.format
    }
}

/// Adds `incoming` to `list`, merging paths when the same action is already queued (Explorer starts one
/// process per selected file, so a multi-selection arrives as several single-path invocations).
pub fn merge_action(list: &mut Vec<LaunchAction>, incoming: LaunchAction) {
    if let Some(existing) = list.iter_mut().find(|a| a.same_kind(&incoming)) {
        for p in incoming.paths {
            if !existing.paths.contains(&p) {
                existing.paths.push(p);
            }
        }
    } else {
        list.push(incoming);
    }
}

fn absolutize(p: &str, cwd: Option<&Path>) -> PathBuf {
    let path = Path::new(p);
    match cwd {
        Some(c) if path.is_relative() => c.join(path),
        _ => path.to_path_buf(),
    }
}

/// `args` excludes the program name. Paths that do not exist are dropped.
pub fn parse_args<I: IntoIterator<Item = String>>(args: I, cwd: Option<&Path>) -> Option<LaunchAction> {
    let mut it = args.into_iter().peekable();
    let action = match it.peek() {
        Some(a) if ACTIONS.contains(&a.as_str()) => it.next().unwrap_or_default(),
        _ => "open".to_string(),
    };
    let mut format = None;
    let mut paths = Vec::new();
    let mut only_paths = false;
    while let Some(a) = it.next() {
        if only_paths {
            paths.push(a);
        } else if a == "--" {
            only_paths = true;
        } else if a == "--format" {
            format = it.next().and_then(|f| serde_json::from_value::<ArchiveFormat>(serde_json::Value::String(f)).ok());
        } else if !a.starts_with("--") {
            paths.push(a);
        }
    }
    let paths: Vec<String> = paths.iter().map(|p| absolutize(p, cwd)).filter(|p| p.exists()).map(|p| p.display().to_string()).collect();
    if paths.is_empty() {
        return None;
    }
    if action == "compress" && !format.is_some_and(|f| f.capabilities().multiple_files) {
        return None;
    }
    Some(LaunchAction { action, format, paths })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    fn tmpfile(name: &str) -> String {
        let p = std::env::temp_dir().join(format!("tzip-launch-{}-{name}", std::process::id()));
        std::fs::write(&p, b"x").unwrap();
        p.display().to_string()
    }

    #[test]
    fn parses_actions_formats_and_paths() {
        let f = tmpfile("a.txt");
        let a = parse_args(s(&["compress", "--format", "tar_gz", "--", &f]), None).unwrap();
        assert_eq!((a.action.as_str(), a.format, a.paths.len()), ("compress", Some(ArchiveFormat::TarGz), 1));
        assert!(a.is_quick());
        let a = parse_args(s(&["extract-here", "--", &f]), None).unwrap();
        assert_eq!(a.action, "extract-here");
        assert!(a.is_quick() && a.format.is_none());
        assert!(!parse_args(s(&["extract-to", "--", &f]), None).unwrap().is_quick());
        assert!(!parse_args(s(&["compress-dialog", "--", &f]), None).unwrap().is_quick());
        let _ = std::fs::remove_file(&f);
    }

    #[test]
    fn bare_paths_mean_open_and_missing_paths_are_dropped() {
        let f = tmpfile("b.zip");
        let a = parse_args(s(&[&f, "C:\\definitely\\missing\\x.zip"]), None).unwrap();
        assert_eq!((a.action.as_str(), a.paths.len()), ("open", 1));
        assert!(parse_args(s(&["open", "--", "C:\\definitely\\missing\\x.zip"]), None).is_none());
        assert!(parse_args(Vec::<String>::new(), None).is_none());
        let _ = std::fs::remove_file(&f);
    }

    #[test]
    fn compress_needs_a_multi_file_format() {
        let f = tmpfile("c.txt");
        assert!(parse_args(s(&["compress", "--", &f]), None).is_none());
        assert!(parse_args(s(&["compress", "--format", "gz", "--", &f]), None).is_none());
        assert!(parse_args(s(&["compress", "--format", "bogus", "--", &f]), None).is_none());
        assert!(parse_args(s(&["compress", "--format", "zip", "--", &f]), None).is_some());
        let _ = std::fs::remove_file(&f);
    }

    #[test]
    fn relative_paths_use_the_forwarded_working_directory() {
        let f = tmpfile("d.txt");
        let p = Path::new(&f);
        let a = parse_args(s(&["open", "--", p.file_name().unwrap().to_str().unwrap()]), p.parent()).unwrap();
        assert_eq!(a.paths, vec![f.clone()]);
        let _ = std::fs::remove_file(&f);
    }

    #[test]
    fn merging_combines_paths_of_the_same_action() {
        let mut list = Vec::new();
        let mk = |action: &str, p: &str| LaunchAction { action: action.into(), format: None, paths: vec![p.into()] };
        merge_action(&mut list, mk("extract-here", "a.zip"));
        merge_action(&mut list, mk("extract-here", "b.zip"));
        merge_action(&mut list, mk("extract-here", "a.zip"));
        merge_action(&mut list, mk("test", "a.zip"));
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].paths, vec!["a.zip", "b.zip"]);
    }
}
