//! Validation of entry names coming from untrusted archives.

const RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4",
    "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

fn is_reserved_windows_name(component: &str) -> bool {
    let stem = component.split('.').next().unwrap_or("").trim_end_matches(' ').to_ascii_uppercase();
    stem == "CONIN$" || stem == "CONOUT$" || stem == "COM0" || stem == "LPT0" || RESERVED.contains(&stem.as_str())
}

/// Normalises the separators of an entry name and strips a trailing slash. Does not validate.
pub fn normalize_name(name: &str) -> String {
    let s = name.replace('\\', "/");
    let trimmed = s.trim_end_matches('/');
    if trimmed.is_empty() && !s.is_empty() {
        "/".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Validates an entry name and returns its safe path components.
///
/// Rejected on every platform: empty names, NUL bytes, absolute and UNC paths, drive
/// prefixes and `..` components. With `strict_windows`, names that are not valid on
/// Windows are rejected as well (reserved device names, `:` and so on).
pub fn sanitize_entry_path(name: &str, strict_windows: bool, max_depth: usize) -> Result<Vec<String>, String> {
    if name.is_empty() {
        return Err("empty path".into());
    }
    if name.contains('\0') {
        return Err("path contains a NUL byte".into());
    }
    let s = name.replace('\\', "/");
    if s.starts_with('/') {
        return Err("absolute or UNC path".into());
    }
    let b = s.as_bytes();
    if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        return Err("path starts with a drive letter".into());
    }
    let mut out = Vec::new();
    for comp in s.split('/') {
        match comp {
            "" | "." => continue,
            ".." => return Err("path traversal ('..')".into()),
            _ => {}
        }
        if strict_windows {
            if comp.contains(':') {
                return Err(format!("component {comp:?} contains ':' (drive or alternate data stream)"));
            }
            if comp.chars().any(|c| (c as u32) < 0x20 || "<>\"|?*".contains(c)) {
                return Err(format!("component {comp:?} contains characters that are invalid on Windows"));
            }
            if comp.ends_with('.') || comp.ends_with(' ') {
                return Err(format!("component {comp:?} ends with a dot or space"));
            }
            if is_reserved_windows_name(comp) {
                return Err(format!("component {comp:?} is a reserved Windows device name"));
            }
        }
        out.push(comp.to_string());
    }
    if out.is_empty() {
        return Err("path has no components".into());
    }
    if out.len() > max_depth {
        return Err(format!("path is nested deeper than {max_depth} levels"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(n: &str, strict: bool) -> Vec<String> {
        sanitize_entry_path(n, strict, 128).unwrap()
    }
    fn bad(n: &str, strict: bool) {
        assert!(sanitize_entry_path(n, strict, 128).is_err(), "{n:?} should be rejected");
    }

    #[test]
    fn accepts_normal_paths() {
        assert_eq!(ok("a/b/c.txt", false), ["a", "b", "c.txt"]);
        assert_eq!(ok("./a//b/", false), ["a", "b"]);
        assert_eq!(ok("tệp tin/Ảnh đẹp.png", true), ["tệp tin", "Ảnh đẹp.png"]);
        assert_eq!(ok("dir\\file.txt", false), ["dir", "file.txt"]);
        assert_eq!(ok("a b/c d.txt", true), ["a b", "c d.txt"]);
    }

    #[test]
    fn rejects_traversal_and_absolute() {
        for strict in [false, true] {
            bad("../evil", strict);
            bad("a/../../evil", strict);
            bad("a/..", strict);
            bad("..\\evil", strict);
            bad("/etc/passwd", strict);
            bad("\\\\server\\share\\f", strict);
            bad("//server/share/f", strict);
            bad("C:\\Windows\\x", strict);
            bad("c:/x", strict);
            bad("C:x", strict);
            bad("", strict);
            bad("./", strict);
            bad("a\0b", strict);
            bad("\\\\?\\C:\\x", strict);
        }
    }

    #[test]
    fn strict_windows_rules() {
        for n in [
            "CON",
            "con.txt",
            "a/NUL",
            "a/aux.tar.gz",
            "COM1",
            "lpt9.log",
            "file.txt:stream",
            "a/b:c",
            "x/y.",
            "x/y ",
            "a<b",
            "a?b",
            "a*b",
            "a|b",
            "a\"b",
            "a\u{1}b",
            "CONIN$",
        ] {
            bad(n, true);
        }
        for n in ["CON", "file.txt:stream", "a<b", "x/y."] {
            assert!(sanitize_entry_path(n, false, 128).is_ok(), "{n:?} is allowed on non-Windows");
        }
        ok("console.txt", true);
        ok("COM10", true);
    }

    #[test]
    fn depth_limit() {
        let deep = ["d"; 10].join("/");
        assert!(sanitize_entry_path(&deep, false, 10).is_ok());
        assert!(sanitize_entry_path(&deep, false, 9).is_err());
    }
}
