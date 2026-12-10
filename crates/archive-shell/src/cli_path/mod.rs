//! Makes the `tzip` command available in a terminal after TZip is installed.
//!
//! The installers ship the command-line program next to the desktop app. This module registers it for the
//! current user (no administrator rights, idempotent):
//!
//! * Windows: the folder that holds `tzip.exe` is appended to the user `PATH` (`HKCU\Environment`).
//! * macOS and Linux (AppImage, portable): `~/.local/bin/tzip` is a symlink to the program (AppImage: to a copy kept in
//!   `~/.local/share/tzip/bin`, because the AppImage mount point disappears), and a marked block in the shell profile puts
//!   `~/.local/bin` on `PATH`.
//! * Linux packages (deb/rpm) install `/usr/bin/tzip` themselves, so nothing is changed there.
//!
//! `tzip path uninstall` records that the user does not want the command; automatic repair on app start then stays off
//! until `tzip path install` is run again.

use crate::{Result, ShellError};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
use unix as imp;
#[cfg(windows)]
use windows as imp;

const OPT_OUT_FILE: &str = "cli-path-disabled";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CliPathOutcome {
    /// The command was registered (open a new terminal to use it).
    Registered,
    /// Everything was already in place.
    Unchanged,
    /// A system package already provides `/usr/bin/tzip`.
    SkippedSystemPackage,
    /// The user removed the registration earlier; automatic repair is off.
    SkippedOptOut,
    /// The registration was removed.
    Removed,
}

#[derive(Debug, Clone, Serialize)]
pub struct CliPathReport {
    pub outcome: CliPathOutcome,
    pub message: String,
}

impl CliPathReport {
    pub(crate) fn new(outcome: CliPathOutcome, message: impl Into<String>) -> Self {
        Self { outcome, message: message.into() }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct CliPathStatus {
    /// The `tzip` program that ships with this installation, if present.
    pub bundled_cli: Option<String>,
    /// A new terminal will find `tzip`.
    pub registered: bool,
    pub opted_out: bool,
    pub message: String,
}

/// The command-line program installed next to `app_exe` (the desktop app or `tzip` itself).
pub fn bundled_cli(app_exe: &Path) -> Option<PathBuf> {
    let name = if cfg!(windows) { "tzip.exe" } else { "tzip" };
    let cli = app_exe.parent()?.join(name);
    cli.is_file().then_some(cli)
}

fn opt_out_path() -> Option<PathBuf> {
    #[cfg(windows)]
    let dir = std::env::var_os("APPDATA").filter(|v| !v.is_empty()).map(|a| PathBuf::from(a).join("TZip"));
    #[cfg(not(windows))]
    let dir = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").filter(|v| !v.is_empty()).map(|h| PathBuf::from(h).join(".config")))
        .map(|d| d.join("tzip"));
    dir.map(|d| d.join(OPT_OUT_FILE))
}

fn is_opted_out(marker: Option<&Path>) -> bool {
    marker.is_some_and(Path::exists)
}

fn set_opted_out(marker: Option<&Path>, out: bool) -> Result<()> {
    let Some(marker) = marker else { return Ok(()) };
    if out {
        if let Some(dir) = marker.parent() {
            std::fs::create_dir_all(dir).map_err(|e| ShellError::io(format!("cannot create {}", dir.display()), e))?;
        }
        std::fs::write(marker, "The tzip command was removed on purpose; TZip will not register it again until `tzip path install`.\n")
            .map_err(|e| ShellError::io(format!("cannot write {}", marker.display()), e))
    } else {
        match std::fs::remove_file(marker) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(ShellError::io(format!("cannot remove {}", marker.display()), e)),
            _ => Ok(()),
        }
    }
}

fn need_cli(app_exe: &Path) -> Result<PathBuf> {
    bundled_cli(app_exe).ok_or_else(|| ShellError::Unsupported(format!("the tzip program was not found next to {}", app_exe.display())))
}

/// Registers the command for the current user. `force` replaces a `~/.local/bin/tzip` that TZip did not create.
pub fn cli_path_install(app_exe: &Path, force: bool) -> Result<CliPathReport> {
    let cli = need_cli(app_exe)?;
    set_opted_out(opt_out_path().as_deref(), false)?;
    imp::install(&cli, force)
}

/// Registers the command unless the user removed it on purpose. Meant for application start.
pub fn cli_path_ensure(app_exe: &Path) -> Result<CliPathReport> {
    if is_opted_out(opt_out_path().as_deref()) {
        return Ok(CliPathReport::new(CliPathOutcome::SkippedOptOut, "the tzip command was removed on purpose"));
    }
    match bundled_cli(app_exe) {
        Some(cli) => imp::install(&cli, false),
        None => Ok(CliPathReport::new(CliPathOutcome::Unchanged, "no tzip program next to the app")),
    }
}

/// Removes the registration. `remember` records that the user wants it gone (not set by the uninstaller).
pub fn cli_path_uninstall(app_exe: &Path, remember: bool) -> Result<CliPathReport> {
    let report = imp::uninstall(app_exe)?;
    if remember {
        set_opted_out(opt_out_path().as_deref(), true)?;
    }
    Ok(report)
}

pub fn cli_path_status(app_exe: &Path) -> CliPathStatus {
    let bundled = bundled_cli(app_exe);
    let opted_out = is_opted_out(opt_out_path().as_deref());
    let (registered, message) = match &bundled {
        Some(cli) => imp::status(cli),
        None => (false, "no tzip program next to the app".to_string()),
    };
    CliPathStatus { bundled_cli: bundled.map(|p| p.display().to_string()), registered, opted_out, message }
}

/// Lines of a shell profile; shared by the Unix backend and tested on every platform.
#[cfg_attr(windows, allow(dead_code))]
mod profile {
    pub const START: &str = "# >>> tzip >>>";
    pub const END: &str = "# <<< tzip <<<";

    pub fn block() -> String {
        format!(
            "{START}\n# Added by TZip so the tzip command works in a terminal. Remove it with: tzip path uninstall\n\
             case \":$PATH:\" in *\":$HOME/.local/bin:\"*) ;; *) export PATH=\"$HOME/.local/bin:$PATH\" ;; esac\n{END}\n"
        )
    }

    /// Byte range of the marked block (including its last newline).
    fn find(content: &str) -> Option<(usize, usize)> {
        let mut offset = 0;
        let mut start = None;
        for line in content.split_inclusive('\n') {
            let end = offset + line.len();
            match start {
                None if line.trim_end() == START => start = Some(offset),
                Some(s) if line.trim_end() == END => return Some((s, end)),
                _ => {}
            }
            offset = end;
        }
        None
    }

    pub fn has_block(content: &str) -> bool {
        find(content).is_some()
    }

    pub fn with_block(content: &str) -> String {
        if let Some((s, e)) = find(content) {
            return format!("{}{}{}", &content[..s], block(), &content[e..]);
        }
        let mut out = content.to_string();
        if !out.is_empty() {
            if !out.ends_with('\n') {
                out.push('\n');
            }
            out.push('\n');
        }
        out + &block()
    }

    pub fn without_block(content: &str) -> String {
        let Some((s, e)) = find(content) else { return content.to_string() };
        let (before, after) = (&content[..s], &content[e..]);
        let before = if after.is_empty() && before.ends_with("\n\n") { &before[..before.len() - 1] } else { before };
        format!("{before}{after}")
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn appends_once_and_keeps_user_content() {
            let once = with_block("export A=1\n");
            assert!(once.starts_with("export A=1\n\n# >>> tzip >>>\n") && once.ends_with("# <<< tzip <<<\n"));
            assert_eq!(with_block(&once), once, "adding twice changes nothing");
            assert_eq!(with_block("export A=1"), once, "a missing final newline is handled");
            assert!(has_block(&once));
        }

        #[test]
        fn empty_file_gets_only_the_block() {
            assert_eq!(with_block(""), block());
        }

        #[test]
        fn removal_restores_the_original() {
            for original in ["export A=1\n", "", "a\nb\n\nc\n"] {
                assert_eq!(without_block(&with_block(original)), original, "{original:?}");
            }
            let middle = format!("before\n{}after\n", block());
            assert_eq!(without_block(&middle), "before\nafter\n");
            assert_eq!(without_block("nothing here\n"), "nothing here\n");
        }

        #[test]
        fn an_unterminated_block_is_not_treated_as_ours() {
            let broken = format!("{START}\nexport X=1\n");
            assert!(!has_block(&broken));
            assert_eq!(without_block(&broken), broken);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) struct TempDir(pub PathBuf);

    impl TempDir {
        pub fn new(tag: &str) -> Self {
            let p = std::env::temp_dir().join(format!("tzip-cli-path-{}-{tag}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn bundled_cli_is_the_sibling_program() {
        let t = TempDir::new("bundled");
        let name = if cfg!(windows) { "tzip.exe" } else { "tzip" };
        let app = t.0.join(if cfg!(windows) { "tzip-desktop.exe" } else { "tzip-desktop" });
        assert!(bundled_cli(&app).is_none());
        std::fs::write(t.0.join(name), b"x").unwrap();
        assert_eq!(bundled_cli(&app), Some(t.0.join(name)));
        assert_eq!(bundled_cli(&t.0.join(name)), Some(t.0.join(name)), "the CLI finds itself");
    }

    #[test]
    fn opt_out_marker_round_trips() {
        let t = TempDir::new("marker");
        let marker = t.0.join("cfg").join(OPT_OUT_FILE);
        assert!(!is_opted_out(Some(&marker)));
        set_opted_out(Some(&marker), true).unwrap();
        assert!(is_opted_out(Some(&marker)));
        set_opted_out(Some(&marker), false).unwrap();
        set_opted_out(Some(&marker), false).unwrap();
        assert!(!is_opted_out(Some(&marker)));
        assert!(!is_opted_out(None));
    }
}
