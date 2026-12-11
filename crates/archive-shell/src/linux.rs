//! Linux file-manager integration: KDE Dolphin service menus, Nemo actions and Nautilus scripts,
//! all stored per user under `$XDG_DATA_HOME` (default `~/.local/share`).
//!
//! These file managers cannot hide the compress entries for archives, so on Linux archives show both kinds.

use crate::{AppliesTo, ItemId, Result, ShellError, ShellSettings, ARCHIVE_EXTENSIONS};
use std::fs;
use std::path::{Path, PathBuf};

const ARCHIVE_MIME_TYPES: &str = "application/zip;application/x-tar;application/gzip;application/x-gzip;application/x-bzip2;\
application/x-bzip-compressed-tar;application/x-compressed-tar;application/x-xz;application/x-xz-compressed-tar;\
application/zstd;application/x-zstd;application/x-zstd-compressed-tar;application/x-tzip;";

pub(crate) fn data_home() -> Result<PathBuf> {
    if let Some(d) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(d));
    }
    std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(|h| PathBuf::from(h).join(".local/share"))
        .ok_or_else(|| ShellError::Unsupported("neither XDG_DATA_HOME nor HOME is set".into()))
}

/// POSIX shell single-quoting: nothing inside is interpreted (`$`, backticks, `\`, `"`).
pub(crate) fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Desktop Entry `Exec` argument: double-quoted with `"`, `` ` ``, `$` and `\` escaped (Exec quoting), then the
/// string-value escaping of the key file (`\` -> `\\`) and `%` -> `%%` so the path can never form a field code.
pub(crate) fn desktop_quote(s: &str) -> String {
    let mut quoted = String::with_capacity(s.len() + 2);
    quoted.push('"');
    for c in s.chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            quoted.push('\\');
        }
        quoted.push(c);
    }
    quoted.push('"');
    quoted.replace('\\', "\\\\").replace('%', "%%")
}

fn check_exe(exe: &Path) -> Result<()> {
    if exe.to_string_lossy().chars().any(char::is_control) {
        return Err(ShellError::Unsupported("the application path contains control characters".into()));
    }
    Ok(())
}

fn exec_line(exe: &Path, item: ItemId, files: &str, quote: fn(&str) -> String) -> String {
    let mut s = quote(&exe.to_string_lossy());
    for a in item.action_args() {
        s.push(' ');
        s.push_str(a);
    }
    s.push_str(&format!(" -- {files}"));
    s
}

/// Writes through a fresh temporary file and renames it over `path`, so an existing symlink at `path` is replaced
/// instead of being written through.
#[cfg_attr(not(unix), allow(unused_variables))]
fn write(path: &Path, content: &str, mode: Option<u32>) -> Result<()> {
    use std::io::Write;
    let io = |what: &str, e| ShellError::io(format!("{what} {}", path.display()), e);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| ShellError::io(format!("cannot create {}", dir.display()), e))?;
    }
    let tmp = path.with_file_name(format!(".{}.tzip-tmp", path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()));
    let _ = fs::remove_file(&tmp);
    let result = (|| -> std::io::Result<()> {
        let mut f = fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        f.write_all(content.as_bytes())?;
        #[cfg(unix)]
        if let Some(m) = mode {
            use std::os::unix::fs::PermissionsExt;
            f.set_permissions(fs::Permissions::from_mode(m))?;
        }
        drop(f);
        fs::rename(&tmp, path)
    })();
    result.map_err(|e| {
        let _ = fs::remove_file(&tmp);
        io("cannot write", e)
    })
}

fn dolphin(dir: &Path, name: &str, mime: &str, items: &[ItemId], exe: &Path, s: &ShellSettings) -> Result<()> {
    if items.is_empty() {
        return Ok(());
    }
    let actions: String = items.iter().map(|i| format!("{};", i.key())).collect();
    let mut out = format!("[Desktop Entry]\nType=Service\nServiceTypes=KonqPopupMenu/Plugin\nMimeType={mime}\nActions={actions}\n");
    if s.cascade {
        out.push_str("X-KDE-Submenu=TZip\n");
    }
    for i in items {
        let label = if s.cascade { i.label(s.lang).to_string() } else { format!("TZip: {}", i.label(s.lang)) };
        out.push_str(&format!("\n[Desktop Action {}]\nName={label}\nExec={}\n", i.key(), exec_line(exe, *i, "%F", desktop_quote)));
    }
    write(&dir.join(format!("{name}.desktop")), &out, None)
}

fn nemo(dir: &Path, items: &[ItemId], exe: &Path, s: &ShellSettings) -> Result<()> {
    let extensions = ARCHIVE_EXTENSIONS.iter().map(|e| e.trim_start_matches('.')).collect::<Vec<_>>().join(";");
    for i in items {
        let label = format!("TZip: {}", i.label(s.lang));
        let mut out = format!(
            "[Nemo Action]\nName={label}\nComment={label}\nExec={}\nSelection=notnone\nQuote=double\n",
            exec_line(exe, *i, "%F", desktop_quote)
        );
        if i.applies_to() == AppliesTo::Archives {
            out.push_str(&format!("Extensions={extensions};\n"));
        }
        write(&dir.join(format!("tzip-{}.nemo_action", i.key())), &out, None)?;
    }
    Ok(())
}

fn nautilus(dir: &Path, items: &[ItemId], exe: &Path, s: &ShellSettings) -> Result<()> {
    for i in items {
        let path = if s.cascade { dir.join("TZip").join(i.label(s.lang)) } else { dir.join(format!("TZip - {}", i.label(s.lang))) };
        let script =
            format!("#!/bin/sh\nIFS='\n'\nset -f\nexec {}\n", exec_line(exe, *i, "$NAUTILUS_SCRIPT_SELECTED_FILE_PATHS", sh_quote));
        write(&path, &script, Some(0o755))?;
    }
    Ok(())
}

pub(crate) fn install_at(data_home: &Path, exe: &Path, s: &ShellSettings) -> Result<()> {
    check_exe(exe)?;
    uninstall_at(data_home)?;
    let sources = s.items_for(AppliesTo::Sources);
    let archives = s.items_for(AppliesTo::Archives);
    let kio = data_home.join("kio/servicemenus");
    dolphin(&kio, "tzip-compress", "all/allfiles;inode/directory;", &sources, exe, s)?;
    dolphin(&kio, "tzip-extract", ARCHIVE_MIME_TYPES, &archives, exe, s)?;
    let all: Vec<ItemId> = sources.iter().chain(archives.iter()).copied().collect();
    nemo(&data_home.join("nemo/actions"), &all, exe, s)?;
    nautilus(&data_home.join("nautilus/scripts"), &all, exe, s)
}

fn remove_matching(dir: &Path, pred: impl Fn(&str) -> bool) -> Result<()> {
    let Ok(rd) = fs::read_dir(dir) else { return Ok(()) };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if pred(&name) {
            let p = e.path();
            let r = if fs::symlink_metadata(&p).is_ok_and(|m| m.is_dir()) { fs::remove_dir_all(&p) } else { fs::remove_file(&p) };
            r.map_err(|err| ShellError::io(format!("cannot remove {}", p.display()), err))?;
        }
    }
    Ok(())
}

pub(crate) fn uninstall_at(data_home: &Path) -> Result<()> {
    remove_matching(&data_home.join("kio/servicemenus"), |n| n == "tzip-compress.desktop" || n == "tzip-extract.desktop")?;
    remove_matching(&data_home.join("nemo/actions"), |n| n.starts_with("tzip-") && n.ends_with(".nemo_action"))?;
    remove_matching(&data_home.join("nautilus/scripts"), |n| n == "TZip" || n.starts_with("TZip - "))
}

pub(crate) fn is_installed_at(data_home: &Path) -> bool {
    data_home.join("kio/servicemenus/tzip-compress.desktop").exists()
        || data_home.join("kio/servicemenus/tzip-extract.desktop").exists()
        || data_home.join("nautilus/scripts/TZip").exists()
        || fs::read_dir(data_home.join("nemo/actions"))
            .map(|rd| rd.flatten().any(|e| e.file_name().to_string_lossy().starts_with("tzip-")))
            .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Lang;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tzip-shell-test-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn generates_dolphin_nemo_and_nautilus_entries() {
        let d = tmp("gen");
        let exe = Path::new("/opt/TZip/tzip-desktop");
        install_at(&d, exe, &ShellSettings::default()).unwrap();
        assert!(is_installed_at(&d));
        let c = fs::read_to_string(d.join("kio/servicemenus/tzip-compress.desktop")).unwrap();
        assert!(
            c.contains("X-KDE-Submenu=TZip") && c.contains("Actions=compress_tzip;compress_zip;compress_tar_gz;compress_dialog;"),
            "{c}"
        );
        assert!(c.contains("Exec=\"/opt/TZip/tzip-desktop\" compress --format zip -- %F"));
        let x = fs::read_to_string(d.join("kio/servicemenus/tzip-extract.desktop")).unwrap();
        assert!(x.contains("MimeType=application/zip;") && x.contains("Exec=\"/opt/TZip/tzip-desktop\" extract-here -- %F"));
        let n = fs::read_to_string(d.join("nemo/actions/tzip-extract_here.nemo_action")).unwrap();
        assert!(n.contains("Extensions=zip;tzip;tar;gz;") && n.contains("Name=TZip: Giải nén tại đây"));
        assert!(!fs::read_to_string(d.join("nemo/actions/tzip-compress_zip.nemo_action")).unwrap().contains("Extensions="));
        let script = fs::read_to_string(d.join("nautilus/scripts/TZip/Giải nén tại đây")).unwrap();
        assert!(script.starts_with("#!/bin/sh") && script.contains("extract-here -- $NAUTILUS_SCRIPT_SELECTED_FILE_PATHS"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(d.join("nautilus/scripts/TZip/Giải nén tại đây")).unwrap().permissions().mode() & 0o111, 0o111);
        }
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn hostile_application_paths_cannot_inject_commands() {
        assert_eq!(sh_quote("/opt/TZip/tzip-desktop"), "'/opt/TZip/tzip-desktop'");
        assert_eq!(sh_quote("/tmp/a'$(id)`id`\"b"), "'/tmp/a'\\''$(id)`id`\"b'");
        assert_eq!(desktop_quote("/opt/TZip/tzip-desktop"), "\"/opt/TZip/tzip-desktop\"");
        assert_eq!(desktop_quote("/tmp/a\"$(id)`x`\\%f"), "\"/tmp/a\\\\\"\\\\$(id)\\\\`x\\\\`\\\\\\\\%%f\"");
        let d = tmp("hostile");
        let exe = Path::new("/tmp/we ird/$(touch pwned)`x`'\"%F/tzip-desktop");
        install_at(&d, exe, &ShellSettings::default()).unwrap();
        let script = fs::read_to_string(d.join("nautilus/scripts/TZip/Giải nén tại đây")).unwrap();
        assert!(script.contains("exec '/tmp/we ird/$(touch pwned)`x`'\\''\"%F/tzip-desktop' extract-here -- "), "{script}");
        let x = fs::read_to_string(d.join("kio/servicemenus/tzip-extract.desktop")).unwrap();
        assert!(x.contains("%%F/tzip-desktop") && !x.contains("pwned)`x`'\"%F"), "{x}");
        assert!(install_at(&d, Path::new("/tmp/a\nExec=evil"), &ShellSettings::default()).is_err());
        let _ = fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn installing_replaces_symlinks_instead_of_writing_through_them() {
        let d = tmp("symlink");
        let victim = d.join("victim.txt");
        fs::write(&victim, "keep").unwrap();
        fs::create_dir_all(d.join("kio/servicemenus")).unwrap();
        std::os::unix::fs::symlink(&victim, d.join("kio/servicemenus/tzip-extract.desktop")).unwrap();
        write(&d.join("kio/servicemenus/tzip-extract.desktop"), "new", None).unwrap();
        assert_eq!(fs::read_to_string(&victim).unwrap(), "keep");
        assert_eq!(fs::read_to_string(d.join("kio/servicemenus/tzip-extract.desktop")).unwrap(), "new");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn flat_mode_english_and_user_selected_items() {
        let d = tmp("flat");
        let s = ShellSettings { items: [ItemId::ExtractHere].into_iter().collect(), cascade: false, lang: Lang::En };
        install_at(&d, Path::new("/usr/bin/tzip-desktop"), &s).unwrap();
        assert!(!d.join("kio/servicemenus/tzip-compress.desktop").exists());
        let x = fs::read_to_string(d.join("kio/servicemenus/tzip-extract.desktop")).unwrap();
        assert!(!x.contains("X-KDE-Submenu") && x.contains("Name=TZip: Extract here"));
        assert!(d.join("nautilus/scripts/TZip - Extract here").exists());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn uninstall_removes_only_our_files() {
        let d = tmp("un");
        write(&d.join("kio/servicemenus/other.desktop"), "x", None).unwrap();
        write(&d.join("nautilus/scripts/My script"), "x", None).unwrap();
        install_at(&d, Path::new("/usr/bin/tzip-desktop"), &ShellSettings::default()).unwrap();
        uninstall_at(&d).unwrap();
        assert!(!is_installed_at(&d));
        assert!(d.join("kio/servicemenus/other.desktop").exists() && d.join("nautilus/scripts/My script").exists());
        uninstall_at(&d).unwrap();
        let _ = fs::remove_dir_all(&d);
    }
}
