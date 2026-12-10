//! Windows Explorer integration through per-user registry keys (no administrator rights needed).
//!
//! Layout below `HKCU\Software\Classes`:
//! * `*\shell\TZip` – compress entries for files that are not archives (`AppliesTo` filter);
//! * `Directory\shell\TZip` – compress entries for folders;
//! * `SystemFileAssociations\<ext>\shell\TZip` – extract entries for archive extensions
//!   (does not touch the default program of the extension).
//!
//! With `cascade` the `TZip` key is a submenu (`SubCommands`) holding one key per entry; otherwise every
//! entry is a top-level verb named `TZip_<nn>_<id>`.

use crate::{command_line, AppliesTo, ItemId, Result, ShellError, ShellSettings, ARCHIVE_EXTENSIONS};
use std::io;
use std::path::Path;
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};
use winreg::RegKey;

pub const DEFAULT_ROOT: &str = r"Software\Classes";
const PARENT: &str = "TZip";

fn non_archive_filter() -> String {
    let any_archive = ARCHIVE_EXTENSIONS.iter().map(|e| format!("System.FileExtension:=\"{e}\"")).collect::<Vec<_>>().join(" OR ");
    format!("NOT ({any_archive})")
}

fn err(context: &str, e: io::Error) -> ShellError {
    ShellError::io(context.to_string(), e)
}

fn write_menu(hkcu: &RegKey, shell_path: &str, items: &[ItemId], filter: Option<&str>, exe: &Path, settings: &ShellSettings) -> Result<()> {
    let icon = format!("\"{}\",0", exe.display());
    let ctx = format!("cannot write {shell_path}");
    let write_item = |key: &RegKey, item: ItemId, verb: String| -> Result<()> {
        key.set_value("MUIVerb", &verb).map_err(|e| err(&ctx, e))?;
        key.set_value("Icon", &icon).map_err(|e| err(&ctx, e))?;
        let (cmd, _) = key.create_subkey("command").map_err(|e| err(&ctx, e))?;
        cmd.set_value("", &command_line(exe, item, "%1")).map_err(|e| err(&ctx, e))
    };
    if settings.cascade {
        let (parent, _) = hkcu.create_subkey(format!(r"{shell_path}\{PARENT}")).map_err(|e| err(&ctx, e))?;
        parent.set_value("MUIVerb", &"TZip").map_err(|e| err(&ctx, e))?;
        parent.set_value("Icon", &icon).map_err(|e| err(&ctx, e))?;
        parent.set_value("SubCommands", &"").map_err(|e| err(&ctx, e))?;
        if let Some(f) = filter {
            parent.set_value("AppliesTo", &f).map_err(|e| err(&ctx, e))?;
        }
        for (i, item) in items.iter().enumerate() {
            let (k, _) = parent.create_subkey(format!(r"shell\{:02}_{}", i + 1, item.key())).map_err(|e| err(&ctx, e))?;
            write_item(&k, *item, item.label(settings.lang).to_string())?;
        }
    } else {
        for (i, item) in items.iter().enumerate() {
            let (k, _) = hkcu.create_subkey(format!(r"{shell_path}\{PARENT}_{:02}_{}", i + 1, item.key())).map_err(|e| err(&ctx, e))?;
            write_item(&k, *item, format!("TZip: {}", item.label(settings.lang)))?;
            if let Some(f) = filter {
                k.set_value("AppliesTo", &f).map_err(|e| err(&ctx, e))?;
            }
        }
    }
    Ok(())
}

pub fn install_at(root: &str, exe: &Path, settings: &ShellSettings) -> Result<()> {
    uninstall_at(root)?;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let sources = settings.items_for(AppliesTo::Sources);
    if !sources.is_empty() {
        write_menu(&hkcu, &format!(r"{root}\*\shell"), &sources, Some(&non_archive_filter()), exe, settings)?;
        write_menu(&hkcu, &format!(r"{root}\Directory\shell"), &sources, None, exe, settings)?;
    }
    let archives = settings.items_for(AppliesTo::Archives);
    if !archives.is_empty() {
        for ext in ARCHIVE_EXTENSIONS {
            write_menu(&hkcu, &format!(r"{root}\SystemFileAssociations\{ext}\shell"), &archives, None, exe, settings)?;
        }
    }
    Ok(())
}

fn shell_parents(root: &str) -> Vec<String> {
    let mut v = vec![format!(r"{root}\*\shell"), format!(r"{root}\Directory\shell")];
    v.extend(ARCHIVE_EXTENSIONS.iter().map(|e| format!(r"{root}\SystemFileAssociations\{e}\shell")));
    v
}

fn ours(name: &str) -> bool {
    name == PARENT || name.starts_with("TZip_")
}

pub fn uninstall_at(root: &str) -> Result<()> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    for parent in shell_parents(root) {
        let key = match hkcu.open_subkey_with_flags(&parent, KEY_READ | KEY_WRITE) {
            Ok(k) => k,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(err(&format!("cannot open {parent}"), e)),
        };
        let names: Vec<String> = key.enum_keys().filter_map(|k| k.ok()).filter(|k| ours(k)).collect();
        for name in names {
            key.delete_subkey_all(&name).map_err(|e| err(&format!("cannot remove {parent}\\{name}"), e))?;
        }
    }
    Ok(())
}

pub fn is_installed_at(root: &str) -> bool {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    shell_parents(root).iter().any(|p| hkcu.open_subkey(p).map(|k| k.enum_keys().filter_map(|k| k.ok()).any(|n| ours(&n))).unwrap_or(false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Lang;
    use std::path::PathBuf;

    struct TestRoot(String);
    impl TestRoot {
        fn new(tag: &str) -> Self {
            Self(format!(r"Software\TZipTest-{}-{tag}\Classes", std::process::id()))
        }
    }
    impl Drop for TestRoot {
        fn drop(&mut self) {
            let top = self.0.split('\\').take(2).collect::<Vec<_>>().join("\\");
            let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(top);
        }
    }

    fn read(root: &str, path: &str, name: &str) -> Option<String> {
        RegKey::predef(HKEY_CURRENT_USER).open_subkey(format!(r"{root}\{path}")).ok()?.get_value::<String, _>(name).ok()
    }

    #[test]
    fn cascaded_menu_layout() {
        let t = TestRoot::new("cascade");
        let exe = PathBuf::from(r"C:\Program Files\TZip\tzip-desktop.exe");
        install_at(&t.0, &exe, &ShellSettings::default()).unwrap();
        assert!(is_installed_at(&t.0));
        assert_eq!(read(&t.0, r"*\shell\TZip", "MUIVerb").as_deref(), Some("TZip"));
        assert_eq!(read(&t.0, r"*\shell\TZip", "SubCommands").as_deref(), Some(""));
        let filter = read(&t.0, r"*\shell\TZip", "AppliesTo").unwrap();
        assert!(
            filter.starts_with("NOT (")
                && filter.contains("System.FileExtension:=\".zip\"")
                && filter.contains("\".tzst\"")
                && filter.contains("\".tzip\""),
            "{filter}"
        );
        assert_eq!(read(&t.0, r"*\shell\TZip\shell\02_compress_zip", "MUIVerb").as_deref(), Some("Nén thành .zip"));
        assert_eq!(
            read(&t.0, r"*\shell\TZip\shell\02_compress_zip\command", "").as_deref(),
            Some("\"C:\\Program Files\\TZip\\tzip-desktop.exe\" compress --format zip -- \"%1\"")
        );
        assert!(read(&t.0, r"Directory\shell\TZip", "AppliesTo").is_none(), "folders are not filtered");
        assert!(read(&t.0, r"Directory\shell\TZip\shell\04_compress_dialog\command", "").unwrap().contains("compress-dialog"));
        for ext in ARCHIVE_EXTENSIONS {
            let p = format!(r"SystemFileAssociations\{ext}\shell\TZip\shell\01_extract_here\command");
            assert!(read(&t.0, &p, "").unwrap().contains("extract-here"), "{ext}");
        }
        assert!(
            read(&t.0, r"SystemFileAssociations\.zip\shell\TZip\shell\02_compress_zip", "MUIVerb").is_none(),
            "archives only get extract entries"
        );
    }

    #[test]
    fn flat_menu_layout_and_english_labels() {
        let t = TestRoot::new("flat");
        let settings = ShellSettings { cascade: false, lang: Lang::En, ..Default::default() };
        install_at(&t.0, Path::new(r"C:\t\tzip-desktop.exe"), &settings).unwrap();
        assert_eq!(read(&t.0, r"*\shell\TZip_02_compress_zip", "MUIVerb").as_deref(), Some("TZip: Compress to .zip"));
        assert!(read(&t.0, r"*\shell\TZip_02_compress_zip", "AppliesTo").is_some());
        assert_eq!(read(&t.0, r"SystemFileAssociations\.gz\shell\TZip_01_extract_here", "MUIVerb").as_deref(), Some("TZip: Extract here"));
        assert!(read(&t.0, r"*\shell\TZip", "MUIVerb").is_none());
    }

    #[test]
    fn user_selected_items_only_and_reinstall_replaces() {
        let t = TestRoot::new("items");
        let exe = Path::new(r"C:\t\tzip-desktop.exe");
        let mut s = ShellSettings { items: [ItemId::ExtractHere, ItemId::Test].into_iter().collect(), ..Default::default() };
        install_at(&t.0, exe, &s).unwrap();
        assert!(read(&t.0, r"*\shell\TZip", "MUIVerb").is_none(), "no compress items selected, so no compress menu");
        assert!(read(&t.0, r"SystemFileAssociations\.zip\shell\TZip\shell\02_test\command", "").unwrap().contains(" test -- "));
        assert!(read(&t.0, r"SystemFileAssociations\.zip\shell\TZip\shell\01_extract_folder", "MUIVerb").is_none());
        s.items = [ItemId::CompressZip].into_iter().collect();
        install_at(&t.0, exe, &s).unwrap();
        assert!(read(&t.0, r"SystemFileAssociations\.zip\shell\TZip", "MUIVerb").is_none(), "old entries are replaced");
        assert!(read(&t.0, r"*\shell\TZip", "MUIVerb").is_some());
    }

    #[test]
    fn uninstall_removes_only_our_keys() {
        let t = TestRoot::new("uninstall");
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (other, _) = hkcu.create_subkey(format!(r"{}\*\shell\SomeOtherApp\command", t.0)).unwrap();
        other.set_value("", &"other.exe").unwrap();
        install_at(&t.0, Path::new(r"C:\t\tzip-desktop.exe"), &ShellSettings::default()).unwrap();
        assert!(is_installed_at(&t.0));
        uninstall_at(&t.0).unwrap();
        assert!(!is_installed_at(&t.0));
        assert_eq!(read(&t.0, r"*\shell\SomeOtherApp\command", "").as_deref(), Some("other.exe"));
        uninstall_at(&t.0).unwrap();
    }
}
