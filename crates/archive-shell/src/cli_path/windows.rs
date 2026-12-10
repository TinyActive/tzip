//! Windows: the folder of `tzip.exe` is appended to the user `PATH` in `HKCU\Environment`.
//!
//! The registry value keeps its type (`REG_EXPAND_SZ` is preserved), entries are compared case-insensitively and
//! ignoring a trailing backslash, and nothing is added when the folder is already on the user or machine `PATH`
//! (the MSI adds it to the machine `PATH`).

use super::{CliPathOutcome, CliPathReport};
use crate::{Result, ShellError};
use std::borrow::Cow;
use std::io;
use std::path::Path;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE, REG_EXPAND_SZ, REG_SZ};
use winreg::{RegKey, RegValue};

const USER_ENV: &str = "Environment";
const MACHINE_ENV: &str = r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment";
const VALUE: &str = "Path";

fn normalize(entry: &str) -> String {
    let e = entry.trim().trim_matches('"');
    let e = e.strip_prefix(r"\\?\").unwrap_or(e);
    e.trim_end_matches(['\\', '/']).to_lowercase()
}

fn dir_text(dir: &Path) -> String {
    let s = dir.display().to_string();
    s.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(s)
}

pub(super) fn path_contains(value: &str, dir: &str) -> bool {
    let want = normalize(dir);
    value.split(';').any(|e| !e.trim().is_empty() && normalize(e) == want)
}

pub(super) fn path_add(value: &str, dir: &str) -> String {
    let v = value.trim_end_matches(';');
    if v.trim().is_empty() {
        dir.to_string()
    } else {
        format!("{v};{dir}")
    }
}

pub(super) fn path_remove(value: &str, dir: &str) -> String {
    let want = normalize(dir);
    value.split(';').filter(|e| !e.trim().is_empty() && normalize(e) != want).collect::<Vec<_>>().join(";")
}

fn err(context: &str, e: io::Error) -> ShellError {
    ShellError::io(context.to_string(), e)
}

fn decode(v: &RegValue) -> Result<String> {
    if v.vtype != REG_SZ && v.vtype != REG_EXPAND_SZ {
        return Err(ShellError::Unsupported("the PATH value in the registry is not text".into()));
    }
    let units: Vec<u16> = v.bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    Ok(String::from_utf16_lossy(&units).trim_end_matches('\0').to_string())
}

fn encode(s: &str, vtype: winreg::enums::RegType) -> RegValue<'static> {
    let bytes = s.encode_utf16().chain(std::iter::once(0)).flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
    RegValue { bytes: Cow::Owned(bytes), vtype }
}

fn read(key: &RegKey) -> Result<Option<RegValue<'static>>> {
    match key.get_raw_value(VALUE) {
        Ok(v) => Ok(Some(v)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(err("cannot read PATH", e)),
    }
}

fn machine_path() -> Option<String> {
    let key = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(MACHINE_ENV, KEY_READ).ok()?;
    decode(&read(&key).ok()??).ok()
}

/// Appends `dir` to the user `PATH` stored below `HKCU\<user_key>`. Returns whether anything changed.
pub(super) fn add_dir(user_key: &str, machine: Option<&str>, dir: &Path) -> Result<bool> {
    let dir = dir_text(dir);
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey_with_flags(user_key, KEY_READ | KEY_WRITE)
        .map_err(|e| err("cannot open the user environment", e))?;
    let raw = read(&key)?;
    let (current, vtype) = match &raw {
        Some(v) => (decode(v)?, v.vtype.clone()),
        None => (String::new(), REG_EXPAND_SZ),
    };
    if path_contains(&current, &dir) || machine.is_some_and(|m| path_contains(m, &dir)) {
        return Ok(false);
    }
    key.set_raw_value(VALUE, &encode(&path_add(&current, &dir), vtype)).map_err(|e| err("cannot update the user PATH", e))?;
    Ok(true)
}

/// Removes `dir` from the user `PATH` below `HKCU\<user_key>`. Returns whether anything changed.
pub(super) fn remove_dir(user_key: &str, dir: &Path) -> Result<bool> {
    let dir = dir_text(dir);
    let key = match RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(user_key, KEY_READ | KEY_WRITE) {
        Ok(k) => k,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(err("cannot open the user environment", e)),
    };
    let Some(raw) = read(&key)? else { return Ok(false) };
    let current = decode(&raw)?;
    if !path_contains(&current, &dir) {
        return Ok(false);
    }
    key.set_raw_value(VALUE, &encode(&path_remove(&current, &dir), raw.vtype)).map_err(|e| err("cannot update the user PATH", e))?;
    Ok(true)
}

fn on_path(user_key: &str, machine: Option<&str>, dir: &Path) -> bool {
    let dir = dir_text(dir);
    let user = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(user_key, KEY_READ)
        .ok()
        .and_then(|k| read(&k).ok().flatten())
        .and_then(|v| decode(&v).ok())
        .is_some_and(|p| path_contains(&p, &dir));
    user || machine.is_some_and(|m| path_contains(m, &dir))
}

/// Tells running programs (Explorer, new terminals) that the environment changed.
fn broadcast_environment_change() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE};
    let wide: Vec<u16> = "Environment".encode_utf16().chain(std::iter::once(0)).collect();
    let mut result = 0usize;
    // SAFETY: `wide` is a NUL-terminated UTF-16 string that outlives the call; `result` is a valid out pointer.
    unsafe {
        SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, 0, wide.as_ptr() as isize, SMTO_ABORTIFHUNG, 3000, &mut result);
    }
}

fn dir_of(cli: &Path) -> Result<&Path> {
    cli.parent().ok_or_else(|| ShellError::Unsupported(format!("{} has no parent folder", cli.display())))
}

pub(super) fn install(cli: &Path, _force: bool) -> Result<CliPathReport> {
    let dir = dir_of(cli)?;
    if add_dir(USER_ENV, machine_path().as_deref(), dir)? {
        broadcast_environment_change();
        Ok(CliPathReport::new(CliPathOutcome::Registered, format!("{} was added to PATH; open a new terminal to use tzip", dir.display())))
    } else {
        Ok(CliPathReport::new(CliPathOutcome::Unchanged, format!("{} is already on PATH", dir.display())))
    }
}

pub(super) fn uninstall(app_exe: &Path) -> Result<CliPathReport> {
    let dir = dir_of(app_exe)?;
    if remove_dir(USER_ENV, dir)? {
        broadcast_environment_change();
        Ok(CliPathReport::new(CliPathOutcome::Removed, format!("{} was removed from PATH", dir.display())))
    } else {
        Ok(CliPathReport::new(CliPathOutcome::Unchanged, format!("{} was not on the user PATH", dir.display())))
    }
}

pub(super) fn status(cli: &Path) -> (bool, String) {
    let Some(dir) = cli.parent() else { return (false, "no folder".into()) };
    if on_path(USER_ENV, machine_path().as_deref(), dir) {
        (true, format!("{} is on PATH", dir.display()))
    } else {
        (false, format!("{} is not on PATH", dir.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct TestKey(String);

    impl TestKey {
        fn new(tag: &str) -> Self {
            Self(format!(r"Software\TZipTest-{}-{tag}\Environment", std::process::id()))
        }

        fn value(&self) -> Option<RegValue<'static>> {
            RegKey::predef(HKEY_CURRENT_USER).open_subkey(&self.0).ok()?.get_raw_value(VALUE).ok()
        }

        fn set(&self, text: &str, vtype: winreg::enums::RegType) {
            let (k, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(&self.0).unwrap();
            k.set_raw_value(VALUE, &encode(text, vtype)).unwrap();
        }
    }

    impl Drop for TestKey {
        fn drop(&mut self) {
            let top = self.0.split('\\').take(2).collect::<Vec<_>>().join("\\");
            let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(top);
        }
    }

    fn text(k: &TestKey) -> String {
        decode(&k.value().unwrap()).unwrap()
    }

    #[test]
    fn list_helpers_ignore_case_quotes_and_trailing_slashes() {
        let list = r#"C:\Windows;"C:\Tools\";D:\Apps\TZip\;"#;
        assert!(path_contains(list, r"c:\tools"));
        assert!(path_contains(list, r"d:\apps\tzip"));
        assert!(!path_contains(list, r"C:\Too"));
        assert!(!path_contains("", r"C:\x"));
        assert_eq!(path_add("", r"C:\x"), r"C:\x");
        assert_eq!(path_add(r"C:\a;", r"C:\x"), r"C:\a;C:\x");
        assert_eq!(path_remove(r"C:\a;C:\X\;C:\b", r"c:\x"), r"C:\a;C:\b");
        assert_eq!(path_remove(r"C:\x", r"C:\x"), "");
    }

    #[test]
    fn adds_once_keeps_type_and_removes_only_our_entry() {
        let k = TestKey::new("add");
        k.set(r"%SystemRoot%\system32;C:\Other", REG_EXPAND_SZ);
        let dir = PathBuf::from(r"C:\Users\x\AppData\Local\TZip");
        assert!(add_dir(&k.0, None, &dir).unwrap());
        assert!(!add_dir(&k.0, None, &dir).unwrap(), "second add is a no-op");
        assert_eq!(text(&k), r"%SystemRoot%\system32;C:\Other;C:\Users\x\AppData\Local\TZip");
        assert_eq!(k.value().unwrap().vtype, REG_EXPAND_SZ);
        assert!(on_path(&k.0, None, &dir));
        assert!(remove_dir(&k.0, &dir).unwrap());
        assert!(!remove_dir(&k.0, &dir).unwrap());
        assert_eq!(text(&k), r"%SystemRoot%\system32;C:\Other");
        assert!(!on_path(&k.0, None, &dir));
    }

    #[test]
    fn creates_the_value_and_keeps_plain_strings_plain() {
        let k = TestKey::new("create");
        let dir = PathBuf::from(r"C:\TZip");
        assert!(add_dir(&k.0, None, &dir).unwrap());
        assert_eq!(text(&k), r"C:\TZip");
        assert_eq!(k.value().unwrap().vtype, REG_EXPAND_SZ);
        let k2 = TestKey::new("plain");
        k2.set(r"C:\a", REG_SZ);
        assert!(add_dir(&k2.0, None, &dir).unwrap());
        assert_eq!(k2.value().unwrap().vtype, REG_SZ);
    }

    #[test]
    fn nothing_is_added_when_the_machine_path_has_the_folder() {
        let k = TestKey::new("machine");
        let dir = PathBuf::from(r"C:\Program Files\TZip");
        assert!(!add_dir(&k.0, Some(r"C:\Windows;C:\Program Files\TZip\"), &dir).unwrap());
        assert!(k.value().is_none());
        assert!(on_path(&k.0, Some(r"C:\Program Files\TZip"), &dir));
    }

    #[test]
    fn removing_from_a_missing_key_is_fine() {
        let k = TestKey::new("missing");
        assert!(!remove_dir(&k.0, Path::new(r"C:\TZip")).unwrap());
    }
}
