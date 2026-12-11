//! "Open with TZip on double-click": default-program (file association) integration.
//!
//! * Windows: per-user registry keys only (no administrator rights). A ProgID `TZip.Archive` is written under
//!   `HKCU\Software\Classes`, the chosen extensions point to it, and TZip is registered as a capable application
//!   so it also shows up in *Settings > Apps > Default apps*. Windows protects an extension the user has already
//!   assigned to another program (`UserChoice`); such extensions cannot be taken over silently, so they are
//!   reported as `blocked` and the Default apps page can be opened for the one remaining click.
//!   The previous per-user default is saved and restored by [`assoc_remove`].
//! * Other platforms: not supported.

use crate::{Result, ShellError, ARCHIVE_EXTENSIONS};
use serde::Serialize;
use std::path::Path;

#[cfg_attr(not(windows), allow(dead_code))]
pub const PROG_ID: &str = "TZip.Archive";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AssocState {
    /// Opening files with this extension starts TZip.
    Ours,
    /// Another program opens them (`other` holds its name).
    Other,
    /// No program is registered.
    None,
}

#[derive(Debug, Clone, Serialize)]
pub struct AssocEntry {
    pub ext: &'static str,
    pub state: AssocState,
    pub other: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AssocInfo {
    pub supported: bool,
    pub entries: Vec<AssocEntry>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AssocOutcome {
    pub info: AssocInfo,
    /// Extensions that Windows will only hand over through the Default apps page.
    pub blocked: Vec<String>,
}

pub(crate) fn validate(exts: &[String]) -> Result<Vec<&'static str>> {
    exts.iter()
        .map(|e| {
            ARCHIVE_EXTENSIONS
                .iter()
                .copied()
                .find(|k| k.eq_ignore_ascii_case(e))
                .ok_or_else(|| ShellError::Unsupported(format!("unknown file type {e}")))
        })
        .collect()
}

pub fn assoc_status() -> AssocInfo {
    #[cfg(windows)]
    {
        AssocInfo { supported: true, entries: imp::status(&imp::REAL) }
    }
    #[cfg(not(windows))]
    {
        AssocInfo { supported: false, entries: Vec::new() }
    }
}

/// Makes TZip the program that opens the given extensions (for example `".tzip"`).
pub fn assoc_apply(exe: &Path, exts: &[String]) -> Result<AssocOutcome> {
    let exts = validate(exts)?;
    #[cfg(windows)]
    {
        let blocked = imp::apply(&imp::REAL, exe, &exts)?;
        Ok(AssocOutcome { info: assoc_status(), blocked })
    }
    #[cfg(not(windows))]
    {
        let _ = (exe, exts);
        Err(ShellError::Unsupported("file associations are only supported on Windows".into()))
    }
}

/// Gives the given extensions back to the program that handled them before TZip.
pub fn assoc_remove(exts: &[String]) -> Result<AssocInfo> {
    let exts = validate(exts)?;
    #[cfg(windows)]
    {
        imp::remove(&imp::REAL, &exts)?;
        Ok(assoc_status())
    }
    #[cfg(not(windows))]
    {
        let _ = exts;
        Err(ShellError::Unsupported("file associations are only supported on Windows".into()))
    }
}

/// Removes every association and registration made by TZip (used by the uninstaller).
pub fn assoc_remove_all() -> Result<()> {
    #[cfg(windows)]
    {
        imp::remove(&imp::REAL, ARCHIVE_EXTENSIONS.as_slice())
    }
    #[cfg(not(windows))]
    {
        Ok(())
    }
}

/// Opens the Windows "Default apps" page of TZip, where the user can confirm types that Windows protects.
pub fn open_default_apps_settings() -> Result<()> {
    #[cfg(windows)]
    {
        let explorer = std::env::var_os("SystemRoot")
            .map(|root| std::path::PathBuf::from(root).join("explorer.exe"))
            .filter(|p| p.is_file())
            .unwrap_or_else(|| "explorer.exe".into());
        std::process::Command::new(explorer)
            .arg("ms-settings:defaultapps?registeredAppUser=TZip")
            .spawn()
            .map(|_| ())
            .map_err(|e| ShellError::io("cannot open the Windows settings", e))
    }
    #[cfg(not(windows))]
    {
        Err(ShellError::Unsupported("file associations are only supported on Windows".into()))
    }
}

#[cfg(windows)]
pub(crate) mod imp {
    use super::{AssocEntry, AssocState, PROG_ID};
    use crate::{command_line, ItemId, Result, ShellError, ARCHIVE_EXTENSIONS};
    use std::io;
    use std::path::Path;
    use winreg::enums::{HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};
    use winreg::RegKey;

    /// Registry locations, all below `HKCU` so tests can use a scratch tree.
    pub struct Env {
        pub classes: &'static str,
        pub software: &'static str,
        pub user_choice: &'static str,
        /// Read the effective (HKCU + HKLM merged) view through `HKEY_CLASSES_ROOT`.
        pub merged: bool,
    }

    pub const REAL: Env = Env {
        classes: r"Software\Classes",
        software: "Software",
        user_choice: r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts",
        merged: true,
    };

    fn err(context: &str, e: io::Error) -> ShellError {
        ShellError::io(context.to_string(), e)
    }

    fn hkcu() -> RegKey {
        RegKey::predef(HKEY_CURRENT_USER)
    }

    fn class_key(env: &Env, name: &str) -> Option<RegKey> {
        if env.merged {
            RegKey::predef(HKEY_CLASSES_ROOT).open_subkey(name).ok()
        } else {
            hkcu().open_subkey(format!(r"{}\{name}", env.classes)).ok()
        }
    }

    fn read_default(env: &Env, name: &str) -> Option<String> {
        class_key(env, name)?.get_value::<String, _>("").ok().filter(|v| !v.is_empty())
    }

    /// The program id that opens `ext` for the current user: the user's explicit choice, else the registered default.
    fn effective_prog_id(env: &Env, ext: &str) -> Option<String> {
        let choice = hkcu()
            .open_subkey(format!(r"{}\{ext}\UserChoice", env.user_choice))
            .ok()
            .and_then(|k| k.get_value::<String, _>("ProgId").ok())
            .filter(|v| !v.is_empty());
        choice.or_else(|| read_default(env, ext))
    }

    fn is_ours(env: &Env, prog_id: &str) -> bool {
        prog_id.eq_ignore_ascii_case(PROG_ID)
            || read_default(env, &format!(r"{prog_id}\shell\open\command")).is_some_and(|c| c.to_lowercase().contains("tzip-desktop"))
    }

    pub fn status(env: &Env) -> Vec<AssocEntry> {
        ARCHIVE_EXTENSIONS
            .iter()
            .map(|ext| match effective_prog_id(env, ext) {
                None => AssocEntry { ext, state: AssocState::None, other: None },
                Some(p) if is_ours(env, &p) => AssocEntry { ext, state: AssocState::Ours, other: None },
                Some(p) => {
                    let name = read_default(env, &p).unwrap_or(p);
                    AssocEntry { ext, state: AssocState::Other, other: Some(name) }
                }
            })
            .collect()
    }

    fn write_class(env: &Env, exe: &Path) -> Result<()> {
        let ctx = "cannot register the TZip file type";
        let root = hkcu();
        let (k, _) = root.create_subkey(format!(r"{}\{PROG_ID}", env.classes)).map_err(|e| err(ctx, e))?;
        k.set_value("", &"TZip archive").map_err(|e| err(ctx, e))?;
        let (icon, _) = k.create_subkey("DefaultIcon").map_err(|e| err(ctx, e))?;
        icon.set_value("", &format!("\"{}\",0", exe.display())).map_err(|e| err(ctx, e))?;
        let (cmd, _) = k.create_subkey(r"shell\open\command").map_err(|e| err(ctx, e))?;
        cmd.set_value("", &command_line(exe, ItemId::Open, "%1")).map_err(|e| err(ctx, e))?;
        // Makes TZip appear under Settings > Apps > Default apps.
        let cap = format!(r"{}\TZip\Capabilities", env.software);
        let (c, _) = root.create_subkey(&cap).map_err(|e| err(ctx, e))?;
        c.set_value("ApplicationName", &"TZip").map_err(|e| err(ctx, e))?;
        c.set_value("ApplicationDescription", &"Create, browse, test and extract archives").map_err(|e| err(ctx, e))?;
        let (fa, _) = c.create_subkey("FileAssociations").map_err(|e| err(ctx, e))?;
        for ext in ARCHIVE_EXTENSIONS {
            fa.set_value(ext, &PROG_ID).map_err(|e| err(ctx, e))?;
        }
        let (reg, _) = root.create_subkey(format!(r"{}\RegisteredApplications", env.software)).map_err(|e| err(ctx, e))?;
        reg.set_value("TZip", &cap).map_err(|e| err(ctx, e))
    }

    /// Returns the extensions that stay with another program because the user chose it explicitly.
    pub fn apply(env: &Env, exe: &Path, exts: &[&str]) -> Result<Vec<String>> {
        write_class(env, exe)?;
        let root = hkcu();
        for ext in exts {
            let ctx = format!("cannot associate {ext}");
            let (k, _) = root.create_subkey(format!(r"{}\{ext}", env.classes)).map_err(|e| err(&ctx, e))?;
            let current = k.get_value::<String, _>("").ok();
            if current.as_deref() != Some(PROG_ID) {
                let backup = format!(r"{}\TZip\AssocBackup\{ext}", env.software);
                if root.open_subkey(&backup).is_err() {
                    let (b, _) = root.create_subkey(&backup).map_err(|e| err(&ctx, e))?;
                    if let Some(prev) = &current {
                        b.set_value("prev", prev).map_err(|e| err(&ctx, e))?;
                    }
                }
                k.set_value("", &PROG_ID).map_err(|e| err(&ctx, e))?;
            }
            let (owp, _) = k.create_subkey("OpenWithProgids").map_err(|e| err(&ctx, e))?;
            owp.set_value(PROG_ID, &"").map_err(|e| err(&ctx, e))?;
        }
        notify(env);
        Ok(exts.iter().filter(|ext| effective_prog_id(env, ext).is_none_or(|p| !is_ours(env, &p))).map(|e| e.to_string()).collect())
    }

    pub fn remove(env: &Env, exts: &[&str]) -> Result<()> {
        let root = hkcu();
        for ext in exts {
            let ctx = format!("cannot restore {ext}");
            if let Ok(k) = root.open_subkey_with_flags(format!(r"{}\{ext}", env.classes), KEY_READ | KEY_WRITE) {
                if k.get_value::<String, _>("").ok().as_deref() == Some(PROG_ID) {
                    let backup = format!(r"{}\TZip\AssocBackup\{ext}", env.software);
                    let prev = root.open_subkey(&backup).ok().and_then(|b| b.get_value::<String, _>("prev").ok());
                    match prev {
                        Some(p) => k.set_value("", &p).map_err(|e| err(&ctx, e))?,
                        None => match k.delete_value("") {
                            Ok(()) => {}
                            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                            Err(e) => return Err(err(&ctx, e)),
                        },
                    }
                }
                if let Ok(owp) = k.open_subkey_with_flags("OpenWithProgids", KEY_READ | KEY_WRITE) {
                    let _ = owp.delete_value(PROG_ID);
                }
            }
            let _ = root.delete_subkey_all(format!(r"{}\TZip\AssocBackup\{ext}", env.software));
        }
        let any_left = ARCHIVE_EXTENSIONS.iter().any(|e| {
            root.open_subkey(format!(r"{}\{e}", env.classes)).ok().and_then(|k| k.get_value::<String, _>("").ok()).as_deref()
                == Some(PROG_ID)
        });
        if !any_left {
            let _ = root.delete_subkey_all(format!(r"{}\{PROG_ID}", env.classes));
            let _ = root.delete_subkey_all(format!(r"{}\TZip\Capabilities", env.software));
            let _ = root.delete_subkey(format!(r"{}\TZip\AssocBackup", env.software));
            if let Ok(reg) = root.open_subkey_with_flags(format!(r"{}\RegisteredApplications", env.software), KEY_READ | KEY_WRITE) {
                let _ = reg.delete_value("TZip");
            }
        }
        notify(env);
        Ok(())
    }

    #[link(name = "shell32")]
    extern "system" {
        fn SHChangeNotify(event: i32, flags: u32, item1: *const core::ffi::c_void, item2: *const core::ffi::c_void);
    }

    /// Tells Explorer that associations changed so icons and defaults refresh without a restart.
    fn notify(env: &Env) {
        if env.merged {
            const SHCNE_ASSOCCHANGED: i32 = 0x0800_0000;
            // SAFETY: documented to accept null item pointers together with flags 0 for SHCNE_ASSOCCHANGED.
            unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, 0, std::ptr::null(), std::ptr::null()) };
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::path::PathBuf;

        struct Scratch(&'static str);
        impl Scratch {
            fn env(tag: &'static str) -> (Self, Env) {
                let base: &'static str = Box::leak(format!(r"Software\TZipTest-{}-assoc-{tag}", std::process::id()).into_boxed_str());
                let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
                let env = Env {
                    classes: leak(format!(r"{base}\Classes")),
                    software: leak(format!(r"{base}\Software")),
                    user_choice: leak(format!(r"{base}\FileExts")),
                    merged: false,
                };
                (Self(base), env)
            }
        }
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = hkcu().delete_subkey_all(self.0);
            }
        }

        fn exe() -> PathBuf {
            PathBuf::from(r"C:\Program Files\TZip\tzip-desktop.exe")
        }

        fn state(env: &Env, ext: &str) -> AssocState {
            status(env).into_iter().find(|e| e.ext == ext).unwrap().state
        }

        #[test]
        fn applying_makes_the_extension_ours_and_writes_the_open_command() {
            let (_g, env) = Scratch::env("apply");
            assert_eq!(state(&env, ".tzip"), AssocState::None);
            let blocked = apply(&env, &exe(), &[".tzip", ".zip"]).unwrap();
            assert!(blocked.is_empty(), "{blocked:?}");
            assert_eq!(state(&env, ".tzip"), AssocState::Ours);
            assert_eq!(state(&env, ".zip"), AssocState::Ours);
            assert_eq!(state(&env, ".tar"), AssocState::None);
            let cmd = read_default(&env, &format!(r"{PROG_ID}\shell\open\command")).unwrap();
            assert_eq!(cmd, "\"C:\\Program Files\\TZip\\tzip-desktop.exe\" open -- \"%1\"");
            let reg: String = hkcu().open_subkey(format!(r"{}\RegisteredApplications", env.software)).unwrap().get_value("TZip").unwrap();
            assert!(reg.ends_with(r"TZip\Capabilities"));
        }

        #[test]
        fn removing_restores_the_previous_default() {
            let (_g, env) = Scratch::env("restore");
            let root = hkcu();
            let (k, _) = root.create_subkey(format!(r"{}\.zip", env.classes)).unwrap();
            k.set_value("", &"OtherZip").unwrap();
            apply(&env, &exe(), &[".zip", ".tzip"]).unwrap();
            assert_eq!(state(&env, ".zip"), AssocState::Ours);
            apply(&env, &exe(), &[".zip"]).unwrap();
            remove(&env, &[".zip"]).unwrap();
            assert_eq!(read_default(&env, ".zip").as_deref(), Some("OtherZip"), "the backup is taken only once");
            assert_eq!(state(&env, ".tzip"), AssocState::Ours, "other extensions stay associated");
            assert!(class_key(&env, PROG_ID).is_some(), "the program id stays while an extension uses it");
            remove(&env, &[".tzip"]).unwrap();
            assert_eq!(state(&env, ".tzip"), AssocState::None);
            assert!(class_key(&env, PROG_ID).is_none(), "everything is cleaned up with the last extension");
            assert!(root.open_subkey(format!(r"{}\TZip\Capabilities", env.software)).is_err());
        }

        #[test]
        fn a_users_explicit_choice_is_reported_as_blocked_not_overwritten() {
            let (_g, env) = Scratch::env("blocked");
            let root = hkcu();
            let (uc, _) = root.create_subkey(format!(r"{}\.gz\UserChoice", env.user_choice)).unwrap();
            uc.set_value("ProgId", &"7-Zip.gz").unwrap();
            let blocked = apply(&env, &exe(), &[".gz", ".tzip"]).unwrap();
            assert_eq!(blocked, vec![".gz".to_string()]);
            let gz = status(&env).into_iter().find(|e| e.ext == ".gz").unwrap();
            assert_eq!((gz.state, gz.other.as_deref()), (AssocState::Other, Some("7-Zip.gz")));
            assert_eq!(state(&env, ".tzip"), AssocState::Ours);
        }

        #[test]
        fn a_program_id_whose_command_starts_tzip_counts_as_ours() {
            let (_g, env) = Scratch::env("foreign-id");
            let root = hkcu();
            let (k, _) = root.create_subkey(format!(r"{}\.tzip", env.classes)).unwrap();
            k.set_value("", &"TZip Archive").unwrap();
            let (c, _) = root.create_subkey(format!(r"{}\TZip Archive\shell\open\command", env.classes)).unwrap();
            c.set_value("", &"\"C:\\x\\tzip-desktop.exe\" \"%1\"").unwrap();
            assert_eq!(state(&env, ".tzip"), AssocState::Ours);
        }
    }
}
