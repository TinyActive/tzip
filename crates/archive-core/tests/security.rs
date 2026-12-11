mod common;

use archive_core::*;
use common::*;
use std::fs;
use std::io::{Cursor, Write};
use std::path::Path;

fn names_in(dir: &Path) -> Vec<String> {
    tree_map(dir).into_keys().collect()
}

fn zip_with(path: &Path, entries: &[(&str, &[u8])], symlinks: &[(&str, &str)]) {
    let mut zw = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (n, d) in entries {
        zw.start_file(*n, o).unwrap();
        zw.write_all(d).unwrap();
    }
    for (n, t) in symlinks {
        zw.add_symlink(*n, *t, o).unwrap();
    }
    fs::write(path, zw.finish().unwrap().into_inner()).unwrap();
}

const EVIL_NAMES: [&str; 9] = [
    "../evil1.txt",
    "/abs_evil2.txt",
    "C:\\win_evil3.txt",
    "..\\evil4.txt",
    "sub/../../evil5.txt",
    "a/b/../../../evil6.txt",
    "\\\\server\\share\\evil7.txt",
    "//unc/evil8.txt",
    "c:/evil9.txt",
];

fn assert_nothing_escaped(root: &Path, dest: &Path) {
    for (name, _) in tree_map(root) {
        let inside = Path::new(&root.join(&name)).starts_with(dest) || dest.starts_with(root.join(&name));
        let allowed_fixture = name == "dest"
            || name.starts_with("dest/")
            || name.ends_with(".tar")
            || name.ends_with(".zip")
            || name == "outside"
            || name.starts_with("outside/");
        assert!(inside || allowed_fixture, "unexpected file outside the destination: {name}");
        assert!(
            !name.contains("evil")
                || name.starts_with("dest/")
                || name.starts_with("outside/")
                || name.ends_with(".tar")
                || name.ends_with(".zip"),
            "evil file escaped: {name}"
        );
    }
    assert!(!root.join("evil1.txt").exists());
    assert!(!root.parent().unwrap().join("evil1.txt").exists());
    assert!(!root.join("abs_evil2.txt").exists());
}

#[test]
fn tar_path_traversal_and_absolute_paths_are_blocked() {
    for strict in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let mut t = Vec::new();
        for n in EVIL_NAMES {
            raw_tar_entry(&mut t, n, b'0', None, b"pwned");
        }
        raw_tar_entry(&mut t, "good.txt", b'0', None, b"fine");
        finish_tar(&mut t);
        let a = tmp.path().join("evil.tar");
        fs::write(&a, &t).unwrap();
        let dest = tmp.path().join("dest");
        let mut eo = extract_opts(&dest);
        eo.strict_windows_names = strict;
        let r = extract_archive(&a, &eo, &ctl()).unwrap();
        assert_eq!(r.failed.len(), EVIL_NAMES.len(), "{r:?}");
        assert!(r.failed.iter().all(|f| f.error.kind == ErrorKind::UnsafePath));
        assert_eq!(names_in(&dest), ["good.txt"]);
        assert_nothing_escaped(tmp.path(), &dest);

        let l = list_archive(&a, None, &SafetyLimits::default(), &ctl()).unwrap();
        assert_eq!(l.unsafe_entry_count as usize, EVIL_NAMES.len());
        let tr = test_archive(&a, None, &SafetyLimits::default(), &ctl()).unwrap();
        assert_eq!(tr.unsafe_entries.len(), EVIL_NAMES.len());
    }
}

#[test]
fn zip_path_traversal_and_absolute_paths_are_blocked() {
    let tmp = tempfile::tempdir().unwrap();
    let mut entries: Vec<(&str, &[u8])> = EVIL_NAMES.iter().map(|n| (*n, &b"pwned"[..])).collect();
    entries.push(("good.txt", b"fine"));
    let a = tmp.path().join("evil.zip");
    zip_with(&a, &entries, &[]);
    let dest = tmp.path().join("dest");
    let r = extract_archive(&a, &extract_opts(&dest), &ctl()).unwrap();
    assert_eq!(r.failed.len(), EVIL_NAMES.len(), "{r:?}");
    assert_eq!(names_in(&dest), ["good.txt"]);
    assert_nothing_escaped(tmp.path(), &dest);
    let l = list_archive(&a, None, &SafetyLimits::default(), &ctl()).unwrap();
    assert_eq!(l.unsafe_entry_count as usize, EVIL_NAMES.len());
}

#[test]
fn windows_reserved_names_and_streams_are_blocked_in_strict_mode() {
    let tmp = tempfile::tempdir().unwrap();
    let names = ["CON", "nul.txt", "dir/AUX", "COM1.log", "file.txt:hidden", "trailing.", "trailing space ", "bad<name>.txt", "q?.txt"];
    let mut t = Vec::new();
    for n in names {
        raw_tar_entry(&mut t, n, b'0', None, b"x");
    }
    raw_tar_entry(&mut t, "console.txt", b'0', None, b"ok");
    finish_tar(&mut t);
    let a = tmp.path().join("win.tar");
    fs::write(&a, &t).unwrap();
    let dest = tmp.path().join("dest");
    let r = extract_archive(&a, &extract_opts(&dest), &ctl()).unwrap();
    assert_eq!(r.failed.len(), names.len(), "{r:?}");
    assert_eq!(names_in(&dest), ["console.txt"]);
}

#[test]
fn links_are_never_created_and_cannot_be_used_to_escape() {
    let tmp = tempfile::tempdir().unwrap();
    let outside = tmp.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    let mut t = Vec::new();
    raw_tar_entry(&mut t, "lnk", b'2', Some(outside.to_str().unwrap()), b"");
    raw_tar_entry(&mut t, "lnk2", b'2', Some("../outside"), b"");
    raw_tar_entry(&mut t, "hard", b'1', Some("../outside/x"), b"");
    raw_tar_entry(&mut t, "lnk/pwned.txt", b'0', None, b"pwned");
    raw_tar_entry(&mut t, "lnk2/pwned2.txt", b'0', None, b"pwned");
    finish_tar(&mut t);
    let a = tmp.path().join("links.tar");
    fs::write(&a, &t).unwrap();
    let dest = tmp.path().join("dest");
    let r = extract_archive(&a, &extract_opts(&dest), &ctl()).unwrap();
    assert!(r.skipped.len() >= 3, "{r:?}");
    assert!(names_in(&outside).is_empty(), "something was written outside: {:?}", names_in(&outside));
    for (name, _) in tree_map(&dest) {
        let md = fs::symlink_metadata(dest.join(&name)).unwrap();
        assert!(!md.file_type().is_symlink(), "{name} must not be a symlink");
    }

    let a2 = tmp.path().join("links.zip");
    zip_with(&a2, &[("lnk/pwned.txt", b"pwned")], &[("lnk", outside.to_str().unwrap())]);
    let dest2 = tmp.path().join("dest2");
    let r = extract_archive(&a2, &extract_opts(&dest2), &ctl()).unwrap();
    assert!(r.skipped.iter().any(|s| s.reason.contains("symbolic link")), "{r:?}");
    assert!(names_in(&outside).is_empty());
}

#[cfg(unix)]
#[test]
fn preexisting_symlinks_in_destination_are_not_followed() {
    use std::os::unix::fs::symlink;
    let tmp = tempfile::tempdir().unwrap();
    let outside = tmp.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("victim.txt"), b"victim").unwrap();
    let dest = tmp.path().join("dest");
    fs::create_dir_all(&dest).unwrap();
    symlink(&outside, dest.join("link")).unwrap();
    symlink(outside.join("victim.txt"), dest.join("f.txt")).unwrap();

    let mut t = Vec::new();
    raw_tar_entry(&mut t, "link/new.txt", b'0', None, b"pwned");
    raw_tar_entry(&mut t, "f.txt", b'0', None, b"pwned");
    finish_tar(&mut t);
    let a = tmp.path().join("x.tar");
    fs::write(&a, &t).unwrap();

    let r = extract_archive(&a, &extract_opts(&dest), &ctl()).unwrap();
    assert!(r.failed.iter().any(|f| f.path == "link/new.txt"), "{r:?}");
    assert!(!outside.join("new.txt").exists());
    assert_eq!(fs::read(outside.join("victim.txt")).unwrap(), b"victim");

    let mut eo = extract_opts(&dest);
    eo.overwrite = OverwritePolicy::Overwrite;
    extract_archive(&a, &eo, &ctl()).unwrap();
    assert_eq!(fs::read(outside.join("victim.txt")).unwrap(), b"victim", "the symlink target must not be modified");
    assert!(!fs::symlink_metadata(dest.join("f.txt")).unwrap().file_type().is_symlink());
    assert_eq!(fs::read(dest.join("f.txt")).unwrap(), b"pwned");
}

#[cfg(windows)]
#[test]
fn preexisting_junctions_in_destination_are_not_followed() {
    let tmp = tempfile::tempdir().unwrap();
    let outside = tmp.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    let dest = tmp.path().join("dest");
    fs::create_dir_all(&dest).unwrap();
    let made = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(dest.join("junc"))
        .arg(&outside)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !made {
        eprintln!("skipped: cannot create a junction here");
        return;
    }
    let mut t = Vec::new();
    raw_tar_entry(&mut t, "junc/new.txt", b'0', None, b"pwned");
    raw_tar_entry(&mut t, "junc/sub/", b'5', None, b"");
    finish_tar(&mut t);
    let a = tmp.path().join("j.tar");
    fs::write(&a, &t).unwrap();
    let r = extract_archive(&a, &extract_opts(&dest), &ctl()).unwrap();
    assert!(r.failed.iter().any(|f| f.path == "junc/new.txt"), "{r:?}");
    assert!(names_in(&outside).is_empty(), "nothing may be written through a junction: {:?}", names_in(&outside));
}

#[test]
fn windows_name_tricks_are_rejected_in_strict_mode() {
    let tmp = tempfile::tempdir().unwrap();
    let names = [
        "report.pdf /payload.cmd",
        "report.pdf./payload.cmd",
        "a/b.txt:evil.exe",
        "a/b.txt::$DATA",
        "a/$I30:$INDEX_ALLOCATION/x",
        "a/NUL.txt",
        "a/com1",
        "a/..\\..\\x",
        "\\\\?\\C:\\x",
        "\\\\.\\PhysicalDrive0",
    ];
    let mut t = Vec::new();
    for n in names {
        raw_tar_entry(&mut t, n, b'0', None, b"x");
    }
    finish_tar(&mut t);
    let a = tmp.path().join("w.tar");
    fs::write(&a, &t).unwrap();
    let dest = tmp.path().join("dest");
    fs::create_dir_all(&dest).unwrap();
    let r = extract_archive(&a, &extract_opts(&dest), &ctl()).unwrap();
    assert!(names_in(&dest).is_empty(), "{:?}", names_in(&dest));
    assert_eq!(r.failed.len(), names.len(), "{r:?}");
}

#[test]
fn duplicate_entries_in_one_archive_never_overwrite_without_permission() {
    let tmp = tempfile::tempdir().unwrap();
    let mut t = Vec::new();
    raw_tar_entry(&mut t, "dup.txt", b'0', None, b"first");
    raw_tar_entry(&mut t, "dup.txt", b'0', None, b"second");
    raw_tar_entry(&mut t, "dup.txt", b'0', None, b"third");
    finish_tar(&mut t);
    let a = tmp.path().join("dup.tar");
    fs::write(&a, &t).unwrap();

    let d1 = tmp.path().join("skip");
    let r = extract_archive(&a, &extract_opts(&d1), &ctl()).unwrap();
    assert_eq!(fs::read(d1.join("dup.txt")).unwrap(), b"first");
    assert_eq!(r.skipped.len(), 2);

    let d2 = tmp.path().join("rename");
    let mut eo = extract_opts(&d2);
    eo.overwrite = OverwritePolicy::Rename;
    extract_archive(&a, &eo, &ctl()).unwrap();
    assert_eq!(fs::read(d2.join("dup.txt")).unwrap(), b"first");
    assert_eq!(fs::read(d2.join("dup (1).txt")).unwrap(), b"second");
    assert_eq!(fs::read(d2.join("dup (2).txt")).unwrap(), b"third");
}

#[test]
fn file_directory_collisions_are_reported_not_clobbered() {
    let tmp = tempfile::tempdir().unwrap();
    let mut t = Vec::new();
    raw_tar_entry(&mut t, "x", b'0', None, b"i am a file");
    raw_tar_entry(&mut t, "x/y.txt", b'0', None, b"under a file");
    raw_tar_entry(&mut t, "d/", b'5', None, b"");
    raw_tar_entry(&mut t, "d", b'0', None, b"file over dir");
    finish_tar(&mut t);
    let a = tmp.path().join("c.tar");
    fs::write(&a, &t).unwrap();
    let dest = tmp.path().join("dest");
    let mut eo = extract_opts(&dest);
    eo.overwrite = OverwritePolicy::Overwrite;
    let r = extract_archive(&a, &eo, &ctl()).unwrap();
    assert_eq!(r.failed.len(), 2, "{r:?}");
    assert_eq!(fs::read(dest.join("x")).unwrap(), b"i am a file");
    assert!(dest.join("d").is_dir());
}

#[test]
fn leading_dot_slash_entries_are_fine() {
    let tmp = tempfile::tempdir().unwrap();
    let mut t = Vec::new();
    raw_tar_entry(&mut t, "./", b'5', None, b"");
    raw_tar_entry(&mut t, "./sub/", b'5', None, b"");
    raw_tar_entry(&mut t, "./sub/a.txt", b'0', None, b"a");
    finish_tar(&mut t);
    let a = tmp.path().join("dot.tar");
    fs::write(&a, &t).unwrap();
    let dest = tmp.path().join("dest");
    let r = extract_archive(&a, &extract_opts(&dest), &ctl()).unwrap();
    assert!(r.failed.is_empty() && r.skipped.is_empty(), "{r:?}");
    assert_eq!(fs::read(dest.join("sub/a.txt")).unwrap(), b"a");
    assert_eq!(list_archive(&a, None, &SafetyLimits::default(), &ctl()).unwrap().unsafe_entry_count, 0);
}

#[test]
fn entry_count_limit() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("s");
    for i in 0..50 {
        write(&src.join(format!("f{i}.txt")), b"x");
    }
    for format in [ArchiveFormat::Zip, ArchiveFormat::TarGz] {
        let a = tmp.path().join(format!("many.{}", format.extension()));
        let mut o = create_opts(format, &a, vec![src.clone()]);
        o.include_root_dir = false;
        create_archive(&o, &ctl()).unwrap();
        let limits = SafetyLimits { max_entries: 10, ..Default::default() };
        let dest = tmp.path().join(format!("d-{format}"));
        let mut eo = extract_opts(&dest);
        eo.limits = limits.clone();
        let e = extract_archive(&a, &eo, &ctl()).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::LimitExceeded, "{format}");
        assert!(list_archive(&a, None, &limits, &ctl()).is_err());
        assert!(test_archive(&a, None, &limits, &ctl()).is_err());
        if format == ArchiveFormat::Zip {
            assert!(!dest.exists() || names_in(&dest).is_empty());
        }
    }
}

#[test]
fn size_limits() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("s");
    write(&src.join("a.bin"), &noise(400_000, 1));
    write(&src.join("b.bin"), &noise(400_000, 2));
    for format in MULTI_FORMATS {
        let a = tmp.path().join(format!("sz.{}", format.extension()));
        let mut o = create_opts(format, &a, vec![src.clone()]);
        o.include_root_dir = false;
        create_archive(&o, &ctl()).unwrap();

        let mut eo = extract_opts(&tmp.path().join(format!("e1-{format}")));
        eo.limits = SafetyLimits { max_entry_size: 100_000, ..Default::default() };
        assert_eq!(extract_archive(&a, &eo, &ctl()).unwrap_err().kind(), ErrorKind::LimitExceeded, "{format}");

        let mut eo = extract_opts(&tmp.path().join(format!("e2-{format}")));
        eo.limits = SafetyLimits { max_total_size: 500_000, ..Default::default() };
        assert_eq!(extract_archive(&a, &eo, &ctl()).unwrap_err().kind(), ErrorKind::LimitExceeded, "{format}");
        let names = names_in(&tmp.path().join(format!("e2-{format}")));
        assert!(names.iter().all(|n| !n.contains(".tmp")), "{names:?}");

        let mut eo = extract_opts(&tmp.path().join(format!("e3-{format}")));
        eo.limits = SafetyLimits { max_total_size: 800_000, max_entry_size: 400_000, ..Default::default() };
        extract_archive(&a, &eo, &ctl()).unwrap();
    }
}

#[test]
fn lying_headers_cannot_bypass_size_limits() {
    // TAR header claims 10 bytes, but a compressed stream expands far beyond the limits once read.
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("s");
    write(&src.join("zeros.bin"), &vec![0u8; 8 * 1024 * 1024]);
    let a = tmp.path().join("bomb.tar.bz2");
    let mut o = create_opts(ArchiveFormat::TarBz2, &a, vec![src]);
    o.include_root_dir = false;
    create_archive(&o, &ctl()).unwrap();
    assert!(fs::metadata(&a).unwrap().len() < 10_000);
    let mut eo = extract_opts(&tmp.path().join("d"));
    eo.limits = SafetyLimits { max_ratio: 100, ratio_min_bytes: 1024 * 1024, ..Default::default() };
    let e = extract_archive(&a, &eo, &ctl()).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::LimitExceeded);
    assert!(e.to_string().contains("ratio"));
    assert!(names_in(&tmp.path().join("d")).iter().all(|n| !n.contains("zeros.bin")), "bomb output must not be committed");

    let t = test_archive(&a, None, &eo.limits, &ctl());
    assert_eq!(t.unwrap_err().kind(), ErrorKind::LimitExceeded);
}

#[test]
fn zip_ratio_limit_per_entry() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("s");
    write(&src.join("zeros.bin"), &vec![0u8; 8 * 1024 * 1024]);
    let a = tmp.path().join("bomb.zip");
    let mut o = create_opts(ArchiveFormat::Zip, &a, vec![src]);
    o.include_root_dir = false;
    o.level = CompressionLevel::Maximum;
    create_archive(&o, &ctl()).unwrap();
    let mut eo = extract_opts(&tmp.path().join("d"));
    eo.limits = SafetyLimits { max_ratio: 100, ratio_min_bytes: 1024 * 1024, ..Default::default() };
    let e = extract_archive(&a, &eo, &ctl()).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::LimitExceeded);
    // default limits accept it (ratio ~1000 is only checked after 256 MiB)
    extract_archive(&a, &extract_opts(&tmp.path().join("ok")), &ctl()).unwrap();
}

#[test]
fn depth_limit() {
    let tmp = tempfile::tempdir().unwrap();
    let deep = vec!["d"; 40].join("/") + "/f.txt";
    let mut t = Vec::new();
    raw_tar_entry(&mut t, &deep, b'0', None, b"x");
    finish_tar(&mut t);
    let a = tmp.path().join("deep.tar");
    fs::write(&a, &t).unwrap();
    let mut eo = extract_opts(&tmp.path().join("d"));
    eo.limits = SafetyLimits { max_depth: 10, ..Default::default() };
    let r = extract_archive(&a, &eo, &ctl()).unwrap();
    assert_eq!(r.failed.len(), 1);
    assert_eq!(r.files, 0);
}

#[test]
fn unicode_names_roundtrip_in_zip_and_tar() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("ü");
    let names = ["Tiếng Việt/Chào bạn.txt", "日本語/ファイル.txt", "emoji 🎉/🙂.txt", "mixed Ünïcödé/ñ.txt"];
    for n in names {
        write(&src.join(n), n.as_bytes());
    }
    for format in [ArchiveFormat::Zip, ArchiveFormat::TarGz] {
        let a = tmp.path().join(format!("u.{}", format.extension()));
        let mut o = create_opts(format, &a, vec![src.clone()]);
        o.include_root_dir = false;
        create_archive(&o, &ctl()).unwrap();
        let l = list_archive(&a, None, &SafetyLimits::default(), &ctl()).unwrap();
        for n in names {
            assert!(l.entries.iter().any(|e| e.path == n), "{format}: missing {n}");
        }
        let dest = tmp.path().join(format!("ud-{format}"));
        extract_archive(&a, &extract_opts(&dest), &ctl()).unwrap();
        for n in names {
            assert_eq!(fs::read(dest.join(n)).unwrap(), n.as_bytes());
        }
    }
}

#[test]
fn symlinks_in_sources_are_skipped_not_followed() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("s");
    write(&src.join("real.txt"), b"real");
    let secret = tmp.path().join("secret");
    write(&secret.join("private.txt"), b"private");
    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(&secret, src.join("link")).is_ok();
    #[cfg(windows)]
    let linked = std::os::windows::fs::symlink_dir(&secret, src.join("link")).is_ok();
    let a = tmp.path().join("l.zip");
    let rep = create_archive(&create_opts(ArchiveFormat::Zip, &a, vec![src]), &ctl()).unwrap();
    let l = list_archive(&a, None, &SafetyLimits::default(), &ctl()).unwrap();
    assert!(!l.entries.iter().any(|e| e.path.contains("private")));
    if linked {
        assert!(rep.skipped.iter().any(|s| s.reason.contains("symbolic link")), "{rep:?}");
    }
}

#[test]
fn zip_entries_using_bzip2_and_zstd_methods_can_be_read() {
    let tmp = tempfile::tempdir().unwrap();
    let a = tmp.path().join("methods.zip");
    let mut zw = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let data = "Xin chào ".repeat(5000);
    for (name, method) in [
        ("deflate.txt", zip::CompressionMethod::Deflated),
        ("bzip2.txt", zip::CompressionMethod::Bzip2),
        ("zstd.txt", zip::CompressionMethod::Zstd),
    ] {
        zw.start_file(name, zip::write::SimpleFileOptions::default().compression_method(method)).unwrap();
        zw.write_all(data.as_bytes()).unwrap();
    }
    fs::write(&a, zw.finish().unwrap().into_inner()).unwrap();
    let dest = tmp.path().join("d");
    let r = extract_archive(&a, &extract_opts(&dest), &ctl()).unwrap();
    assert!(r.failed.is_empty(), "{r:?}");
    for name in ["deflate.txt", "bzip2.txt", "zstd.txt"] {
        assert_eq!(fs::read(dest.join(name)).unwrap(), data.as_bytes(), "{name}");
    }
    assert!(test_archive(&a, None, &SafetyLimits::default(), &ctl()).unwrap().is_ok());
}
