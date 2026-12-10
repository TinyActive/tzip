//! Right-click menu integration.
//!
//! The menu entries never run archive code themselves: each entry launches the TZip desktop app
//! with an action (`extract-here`, `compress --format zip`, ...) and the selected paths.
//!
//! * Windows: per-user registry keys under `HKCU\Software\Classes` (no administrator rights). On
//!   Windows 11 the entries appear in the classic menu ("Show more options").
//! * Linux: Dolphin service menus, Nemo actions and Nautilus scripts under `$XDG_DATA_HOME`.
//! * macOS: not supported yet.
//!
//! The `cli_path` functions put the `tzip` command on the user's `PATH` after installation (Windows, macOS, Linux AppImage).
//!
//! The ssoc functions make TZip the default program for archive extensions (double-click to open); Windows only.

mod assoc;
mod cli_path;
#[cfg_attr(windows, allow(dead_code))]
mod linux;
#[cfg(windows)]
mod windows;

pub use assoc::{
    assoc_apply, assoc_remove, assoc_remove_all, assoc_status, open_default_apps_settings, AssocEntry, AssocInfo, AssocOutcome, AssocState,
};
pub use cli_path::{
    bundled_cli, cli_path_ensure, cli_path_install, cli_path_status, cli_path_uninstall, CliPathOutcome, CliPathReport, CliPathStatus,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum ShellError {
    #[error("{0}")]
    Unsupported(String),
    /// Something that TZip did not create is in the way.
    #[error("{0}")]
    Conflict(String),
    #[error("{context}: {source}")]
    Io {
        context: String,
        #[source]
        source: std::io::Error,
    },
}

impl ShellError {
    pub(crate) fn io(context: impl Into<String>, source: std::io::Error) -> Self {
        Self::Io { context: context.into(), source }
    }
}

pub type Result<T> = std::result::Result<T, ShellError>;

/// Archive extensions that get the "extract" entries.
pub const ARCHIVE_EXTENSIONS: [&str; 11] = [".zip", ".tzip", ".tar", ".gz", ".tgz", ".bz2", ".tbz2", ".xz", ".txz", ".zst", ".tzst"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemId {
    CompressTzip,
    CompressZip,
    CompressTarGz,
    CompressTarXz,
    CompressTarZst,
    CompressDialog,
    ExtractHere,
    ExtractFolder,
    ExtractTo,
    Test,
    Open,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppliesTo {
    /// Files that are not archives, and folders.
    Sources,
    /// Archive files.
    Archives,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    #[default]
    Vi,
    En,
}

impl ItemId {
    pub const ALL: [ItemId; 11] = [
        Self::CompressTzip,
        Self::CompressZip,
        Self::CompressTarGz,
        Self::CompressTarXz,
        Self::CompressTarZst,
        Self::CompressDialog,
        Self::ExtractHere,
        Self::ExtractFolder,
        Self::ExtractTo,
        Self::Test,
        Self::Open,
    ];

    pub fn from_key(key: &str) -> Option<ItemId> {
        Self::ALL.into_iter().find(|i| i.key() == key)
    }

    pub fn applies_to(self) -> AppliesTo {
        match self {
            Self::CompressTzip
            | Self::CompressZip
            | Self::CompressTarGz
            | Self::CompressTarXz
            | Self::CompressTarZst
            | Self::CompressDialog => AppliesTo::Sources,
            _ => AppliesTo::Archives,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::CompressTzip => "compress_tzip",
            Self::CompressZip => "compress_zip",
            Self::CompressTarGz => "compress_tar_gz",
            Self::CompressTarXz => "compress_tar_xz",
            Self::CompressTarZst => "compress_tar_zst",
            Self::CompressDialog => "compress_dialog",
            Self::ExtractHere => "extract_here",
            Self::ExtractFolder => "extract_folder",
            Self::ExtractTo => "extract_to",
            Self::Test => "test",
            Self::Open => "open",
        }
    }

    /// Command-line arguments (before `--` and the paths) understood by the desktop app.
    pub fn action_args(self) -> &'static [&'static str] {
        match self {
            Self::CompressTzip => &["compress", "--format", "tzip"],
            Self::CompressZip => &["compress", "--format", "zip"],
            Self::CompressTarGz => &["compress", "--format", "tar_gz"],
            Self::CompressTarXz => &["compress", "--format", "tar_xz"],
            Self::CompressTarZst => &["compress", "--format", "tar_zst"],
            Self::CompressDialog => &["compress-dialog"],
            Self::ExtractHere => &["extract-here"],
            Self::ExtractFolder => &["extract-folder"],
            Self::ExtractTo => &["extract-to"],
            Self::Test => &["test"],
            Self::Open => &["open"],
        }
    }

    pub fn label(self, lang: Lang) -> &'static str {
        match (lang, self) {
            (Lang::Vi, Self::CompressTzip) => "Nén thành .tzip",
            (Lang::Vi, Self::CompressZip) => "Nén thành .zip",
            (Lang::Vi, Self::CompressTarGz) => "Nén thành .tar.gz",
            (Lang::Vi, Self::CompressTarXz) => "Nén thành .tar.xz",
            (Lang::Vi, Self::CompressTarZst) => "Nén thành .tar.zst",
            (Lang::Vi, Self::CompressDialog) => "Thêm vào archive…",
            (Lang::Vi, Self::ExtractHere) => "Giải nén tại đây",
            (Lang::Vi, Self::ExtractFolder) => "Giải nén vào thư mục cùng tên",
            (Lang::Vi, Self::ExtractTo) => "Giải nén vào…",
            (Lang::Vi, Self::Test) => "Kiểm tra archive",
            (Lang::Vi, Self::Open) => "Mở bằng TZip",
            (Lang::En, Self::CompressTzip) => "Compress to .tzip",
            (Lang::En, Self::CompressZip) => "Compress to .zip",
            (Lang::En, Self::CompressTarGz) => "Compress to .tar.gz",
            (Lang::En, Self::CompressTarXz) => "Compress to .tar.xz",
            (Lang::En, Self::CompressTarZst) => "Compress to .tar.zst",
            (Lang::En, Self::CompressDialog) => "Add to archive…",
            (Lang::En, Self::ExtractHere) => "Extract here",
            (Lang::En, Self::ExtractFolder) => "Extract to folder named after the archive",
            (Lang::En, Self::ExtractTo) => "Extract to…",
            (Lang::En, Self::Test) => "Test archive",
            (Lang::En, Self::Open) => "Open with TZip",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShellSettings {
    pub items: BTreeSet<ItemId>,
    /// Group the entries in a "TZip" submenu instead of listing them at the top level.
    pub cascade: bool,
    pub lang: Lang,
}

impl Default for ShellSettings {
    fn default() -> Self {
        Self {
            items: [
                ItemId::CompressTzip,
                ItemId::CompressZip,
                ItemId::CompressTarGz,
                ItemId::CompressDialog,
                ItemId::ExtractHere,
                ItemId::ExtractFolder,
                ItemId::ExtractTo,
                ItemId::Open,
            ]
            .into_iter()
            .collect(),
            cascade: true,
            lang: Lang::Vi,
        }
    }
}

impl ShellSettings {
    pub fn items_for(&self, target: AppliesTo) -> Vec<ItemId> {
        ItemId::ALL.into_iter().filter(|i| self.items.contains(i) && i.applies_to() == target).collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ShellStatus {
    /// Whether this platform has an integration backend.
    pub supported: bool,
    pub installed: bool,
    pub platform: &'static str,
    /// Platform-specific remark shown to the user (for example the Windows 11 "Show more options" note).
    pub note: &'static str,
}

/// Command line registered for a menu entry; `placeholder` stands for the selected path(s).
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn command_line(exe: &Path, item: ItemId, placeholder: &str) -> String {
    let mut s = format!("\"{}\"", exe.display());
    for a in item.action_args() {
        s.push(' ');
        s.push_str(a);
    }
    s.push_str(&format!(" -- \"{placeholder}\""));
    s
}

pub fn platform_name() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}

/// Installs (or replaces) the menu entries for the current user.
pub fn install(exe: &Path, settings: &ShellSettings) -> Result<()> {
    #[cfg(windows)]
    {
        windows::install_at(windows::DEFAULT_ROOT, exe, settings)
    }
    #[cfg(not(windows))]
    {
        if cfg!(target_os = "macos") {
            return Err(ShellError::Unsupported("context-menu integration is not available on macOS yet".into()));
        }
        linux::install_at(&linux::data_home()?, exe, settings)
    }
}

/// Removes every menu entry installed by [`install`]. Safe to call when nothing is installed.
pub fn uninstall() -> Result<()> {
    #[cfg(windows)]
    {
        windows::uninstall_at(windows::DEFAULT_ROOT)
    }
    #[cfg(not(windows))]
    {
        if cfg!(target_os = "macos") {
            return Ok(());
        }
        linux::uninstall_at(&linux::data_home()?)
    }
}

pub fn status() -> ShellStatus {
    #[cfg(windows)]
    let installed = windows::is_installed_at(windows::DEFAULT_ROOT);
    #[cfg(not(windows))]
    let installed = !cfg!(target_os = "macos") && linux::data_home().map(|d| linux::is_installed_at(&d)).unwrap_or(false);
    ShellStatus {
        supported: !cfg!(target_os = "macos"),
        installed,
        platform: platform_name(),
        note: if cfg!(windows) {
            "Windows 11: the entries appear under \"Show more options\" (Shift+F10)."
        } else if cfg!(target_os = "macos") {
            "Not supported on macOS yet."
        } else {
            "Linux: Dolphin, Nemo and Nautilus are supported; file managers cannot hide the compress entries for archives."
        },
    }
}

/// Default location of the desktop app executable: next to the running executable.
pub fn default_app_path() -> Option<PathBuf> {
    let me = std::env::current_exe().ok()?;
    let dir = me.parent()?;
    let name = if cfg!(windows) { "tzip-desktop.exe" } else { "tzip-desktop" };
    let candidate = dir.join(name);
    candidate.exists().then_some(candidate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_settings_have_both_kinds_of_items() {
        let s = ShellSettings::default();
        assert!(!s.items_for(AppliesTo::Sources).is_empty());
        assert!(!s.items_for(AppliesTo::Archives).is_empty());
        assert!(s.cascade);
    }

    #[test]
    fn items_keep_declaration_order() {
        let s = ShellSettings { items: ItemId::ALL.into_iter().rev().collect(), cascade: false, ..Default::default() };
        assert_eq!(
            s.items_for(AppliesTo::Archives),
            vec![ItemId::ExtractHere, ItemId::ExtractFolder, ItemId::ExtractTo, ItemId::Test, ItemId::Open]
        );
    }

    #[test]
    fn command_lines_quote_the_executable_and_placeholder() {
        let c = command_line(Path::new("C:\\Program Files\\TZip\\tzip-desktop.exe"), ItemId::CompressZip, "%1");
        assert_eq!(c, "\"C:\\Program Files\\TZip\\tzip-desktop.exe\" compress --format zip -- \"%1\"");
        assert_eq!(
            command_line(Path::new("/usr/bin/tzip-desktop"), ItemId::ExtractHere, "%f"),
            "\"/usr/bin/tzip-desktop\" extract-here -- \"%f\""
        );
    }

    #[test]
    fn labels_exist_in_both_languages() {
        for id in ItemId::ALL {
            assert!(!id.label(Lang::Vi).is_empty() && !id.label(Lang::En).is_empty());
            assert_ne!(id.label(Lang::Vi), id.label(Lang::En));
            assert!(!id.action_args().is_empty());
        }
    }

    #[test]
    fn settings_deserialize_with_defaults() {
        let s: ShellSettings = serde_json::from_str("{\"cascade\":false,\"lang\":\"en\"}").unwrap();
        assert!(!s.cascade && s.lang == Lang::En);
        assert_eq!(s.items, ShellSettings::default().items);
        let s: ShellSettings = serde_json::from_str("{\"items\":[\"extract_here\",\"compress_zip\"]}").unwrap();
        assert_eq!(s.items.len(), 2);
        assert!(serde_json::from_str::<ShellSettings>("{\"items\":[\"rm_rf\"]}").is_err());
    }
}
