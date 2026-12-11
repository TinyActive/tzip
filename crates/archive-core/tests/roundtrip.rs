mod common;

use archive_core::*;
use common::*;
use std::fs;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[test]
fn roundtrip_all_multi_file_formats() {
    let tmp = tempfile::tempdir().unwrap();
    let src = make_tree(tmp.path());
    let expected = tree_map(&src);
    for format in MULTI_FORMATS {
        for include_root in [true, false] {
            let archive = tmp.path().join(format!("out-{}-{include_root}.{}", format.name(), format.extension()));
            let mut o = create_opts(format, &archive, vec![src.clone()]);
            o.include_root_dir = include_root;
            let rep = create_archive(&o, &ctl()).unwrap_or_else(|e| panic!("{format}: {e}"));
            assert_eq!(rep.format, format);
            assert!(rep.files >= 9, "{format}: {rep:?}");
            assert_eq!(detect_format(&archive).unwrap(), format);

            let listing = list_archive(&archive, None, &SafetyLimits::default(), &ctl()).unwrap();
            assert_eq!(listing.format, format);
            assert_eq!(listing.file_count, rep.files);
            assert_eq!(listing.unsafe_entry_count, 0);
            let prefix = if include_root { "src tree/" } else { "" };
            assert!(listing.entries.iter().any(|e| e.path == format!("{prefix}tiếng Việt/Tệp đẹp - ađẹp.txt").replace("ađẹp", "ảnh (1)")));

            let t = test_archive(&archive, None, &SafetyLimits::default(), &ctl()).unwrap();
            assert!(t.is_ok(), "{format}: {:?}", t.issues);
            assert_eq!(t.files, rep.files);

            let dest = tmp.path().join(format!("dest-{}-{include_root}", format.name()));
            let r = extract_archive(&archive, &extract_opts(&dest), &ctl()).unwrap();
            assert!(r.failed.is_empty() && r.skipped.is_empty(), "{format}: {r:?}");
            let got = tree_map(&dest);
            let root = if include_root { dest.join("src tree") } else { dest.clone() };
            assert_eq!(tree_map(&root), expected, "{format} include_root={include_root}");
            let _ = got;
        }
    }
}

#[test]
fn roundtrip_levels_and_store() {
    let tmp = tempfile::tempdir().unwrap();
    let src = make_tree(tmp.path());
    let expected = tree_map(&src);
    for (format, level) in [
        (ArchiveFormat::Zip, CompressionLevel::Store),
        (ArchiveFormat::Zip, CompressionLevel::High),
        (ArchiveFormat::Zip, CompressionLevel::Maximum),
        (ArchiveFormat::Tar, CompressionLevel::Store),
        (ArchiveFormat::TarGz, CompressionLevel::High),
        (ArchiveFormat::TarGz, CompressionLevel::Maximum),
        (ArchiveFormat::TarBz2, CompressionLevel::Normal),
        (ArchiveFormat::TarXz, CompressionLevel::Normal),
        (ArchiveFormat::TarZst, CompressionLevel::High),
        (ArchiveFormat::TarZst, CompressionLevel::Maximum),
    ] {
        let archive = tmp.path().join(format!("lvl-{format}-{level:?}.{}", format.extension()));
        let mut o = create_opts(format, &archive, vec![src.clone()]);
        o.level = level;
        o.include_root_dir = false;
        create_archive(&o, &ctl()).unwrap_or_else(|e| panic!("{format} {level:?}: {e}"));
        let dest = tmp.path().join(format!("lvl-dest-{format}-{level:?}"));
        extract_archive(&archive, &extract_opts(&dest), &ctl()).unwrap();
        assert_eq!(tree_map(&dest), expected, "{format} {level:?}");
    }
}

#[test]
fn store_level_rejected_for_compressed_tar() {
    let tmp = tempfile::tempdir().unwrap();
    let src = make_tree(tmp.path());
    let mut o = create_opts(ArchiveFormat::TarGz, &tmp.path().join("x.tar.gz"), vec![src]);
    o.level = CompressionLevel::Store;
    let e = create_archive(&o, &ctl()).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::Unsupported);
    assert!(!tmp.path().join("x.tar.gz").exists());
}

#[test]
fn multiple_sources_files_and_dirs() {
    let tmp = tempfile::tempdir().unwrap();
    let src = make_tree(tmp.path());
    let archive = tmp.path().join("multi.zip");
    let o = create_opts(ArchiveFormat::Zip, &archive, vec![src.join("hello.txt"), src.join("a"), src.join("empty.bin")]);
    create_archive(&o, &ctl()).unwrap();
    let l = list_archive(&archive, None, &SafetyLimits::default(), &ctl()).unwrap();
    let mut names: Vec<_> = l.entries.iter().map(|e| e.path.clone()).collect();
    names.sort();
    assert_eq!(names, ["a", "a/same.txt", "empty.bin", "hello.txt"]);
}

#[test]
fn duplicate_source_names_are_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    let src = make_tree(tmp.path());
    let o =
        create_opts(ArchiveFormat::Zip, &tmp.path().join("dup.zip"), vec![src.join("a").join("same.txt"), src.join("b").join("same.txt")]);
    let e = create_archive(&o, &ctl()).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::DuplicateEntry);
    assert!(!tmp.path().join("dup.zip").exists());
}

#[test]
fn stream_formats_roundtrip() {
    let tmp = tempfile::tempdir().unwrap();
    let data = [noise(700_000, 3), vec![b'x'; 900_000], "tiếng Việt".as_bytes().to_vec()].concat();
    let input = tmp.path().join("báo cáo.log");
    fs::write(&input, &data).unwrap();
    for format in STREAM_FORMATS {
        let out = tmp.path().join(format!("báo cáo.log.{}", format.extension()));
        let rep = compress_file(&input, None, format, CompressionLevel::Fast, false, &ctl()).unwrap();
        assert_eq!(rep.output, out);
        assert_eq!(detect_format(&out).unwrap(), format);
        let back = tmp.path().join(format!("restored-{format}.log"));
        let rep = decompress_file(&out, Some(&back), false, &SafetyLimits::default(), &ctl()).unwrap();
        assert_eq!(rep.format, format);
        assert_eq!(fs::read(&back).unwrap(), data, "{format}");
        let listing = list_archive(&out, None, &SafetyLimits::default(), &ctl()).unwrap();
        assert_eq!(listing.entries.len(), 1);
        assert_eq!(listing.entries[0].size, data.len() as u64);
        assert!(test_archive(&out, None, &SafetyLimits::default(), &ctl()).unwrap().is_ok());
        let dest = tmp.path().join(format!("x-{format}"));
        extract_archive(&out, &extract_opts(&dest), &ctl()).unwrap();
        assert_eq!(fs::read(dest.join("báo cáo.log")).unwrap(), data);
        // never overwrite silently
        let e = compress_file(&input, None, format, CompressionLevel::Fast, false, &ctl()).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::OutputExists);
    }
}

#[test]
fn stream_compress_rejects_same_input_output_and_dirs() {
    let tmp = tempfile::tempdir().unwrap();
    let input = tmp.path().join("a.txt");
    fs::write(&input, b"abc").unwrap();
    let e = compress_file(&input, Some(&input), ArchiveFormat::Gz, CompressionLevel::Normal, true, &ctl()).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::InvalidInput);
    assert_eq!(fs::read(&input).unwrap(), b"abc");
    let e = compress_file(tmp.path(), None, ArchiveFormat::Gz, CompressionLevel::Normal, true, &ctl()).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::InvalidInput);
    let e = compress_file(&input, None, ArchiveFormat::Zip, CompressionLevel::Normal, true, &ctl()).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::InvalidInput);
}

#[test]
fn default_output_names() {
    use std::path::Path;
    assert_eq!(default_decompress_output(Path::new("x/report.log.gz")), Path::new("x/report.log"));
    assert_eq!(default_decompress_output(Path::new("x/a.tgz")), Path::new("x/a.tar"));
    assert_eq!(default_decompress_output(Path::new("x/noext")), Path::new("x/noext.decompressed"));
    assert_eq!(default_compress_output(Path::new("x/r.log"), ArchiveFormat::Zst), Path::new("x/r.log.zst"));
    assert_eq!(default_extract_dir(Path::new("d/backup.tar.gz")), Path::new("d/backup"));
    assert_eq!(default_extract_dir(Path::new("d/backup.zip")), Path::new("d/backup"));
}

#[test]
fn detection_uses_content_not_extension() {
    let tmp = tempfile::tempdir().unwrap();
    let src = make_tree(tmp.path());
    let a = tmp.path().join("real.tar.gz");
    create_archive(&create_opts(ArchiveFormat::TarGz, &a, vec![src.clone()]), &ctl()).unwrap();
    let misnamed = tmp.path().join("misnamed.zip");
    fs::copy(&a, &misnamed).unwrap();
    assert_eq!(detect_format(&misnamed).unwrap(), ArchiveFormat::TarGz);
    let noext = tmp.path().join("noext");
    fs::copy(&a, &noext).unwrap();
    assert_eq!(detect_format(&noext).unwrap(), ArchiveFormat::TarGz);
    let dest = tmp.path().join("d");
    extract_archive(&misnamed, &extract_opts(&dest), &ctl()).unwrap();
    assert_eq!(tree_map(&dest.join("src tree")), tree_map(&src));

    let junk = tmp.path().join("junk.zip");
    fs::write(&junk, b"this is not an archive at all").unwrap();
    assert_eq!(detect_format(&junk).unwrap_err().kind(), ErrorKind::UnknownFormat);
    let empty = tmp.path().join("empty.tar");
    fs::write(&empty, b"").unwrap();
    assert!(detect_format(&empty).is_err());
}

#[test]
fn selection_by_path_prefix_and_glob() {
    let tmp = tempfile::tempdir().unwrap();
    let src = make_tree(tmp.path());
    for format in [ArchiveFormat::Zip, ArchiveFormat::TarGz] {
        let a = tmp.path().join(format!("sel.{}", format.extension()));
        let mut o = create_opts(format, &a, vec![src.clone()]);
        o.include_root_dir = false;
        create_archive(&o, &ctl()).unwrap();

        let d1 = tmp.path().join(format!("sel1-{format}"));
        let mut eo = extract_opts(&d1);
        eo.select = vec!["a".into(), "hello.txt".into()];
        let r = extract_archive(&a, &eo, &ctl()).unwrap();
        assert_eq!(r.files, 2, "{r:?}");
        assert_eq!(tree_map(&d1).keys().cloned().collect::<Vec<_>>(), ["a", "a/same.txt", "hello.txt"]);

        let d2 = tmp.path().join(format!("sel2-{format}"));
        let mut eo = extract_opts(&d2);
        eo.select = vec!["deep/*".into()];
        extract_archive(&a, &eo, &ctl()).unwrap();
        assert!(d2.join("deep/er/and/deeper/f.txt").exists());
        assert!(!d2.join("hello.txt").exists());

        let d3 = tmp.path().join(format!("sel3-{format}"));
        let mut eo = extract_opts(&d3);
        eo.select = vec!["*.txt".into()];
        extract_archive(&a, &eo, &ctl()).unwrap();
        assert!(d3.join("a/same.txt").exists() && d3.join("hello.txt").exists());
        assert!(!d3.join("big.bin").exists());
    }
}

#[test]
fn overwrite_policies() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("s");
    write(&src.join("f.txt"), b"new");
    for format in [ArchiveFormat::Zip, ArchiveFormat::Tar] {
        let a = tmp.path().join(format!("o.{}", format.extension()));
        let mut o = create_opts(format, &a, vec![src.clone()]);
        o.include_root_dir = false;
        create_archive(&o, &ctl()).unwrap();

        let dest = tmp.path().join(format!("dest-{format}"));
        write(&dest.join("f.txt"), b"old");

        let r = extract_archive(&a, &extract_opts(&dest), &ctl()).unwrap();
        assert_eq!(r.skipped.len(), 1);
        assert_eq!(fs::read(dest.join("f.txt")).unwrap(), b"old");

        let mut eo = extract_opts(&dest);
        eo.overwrite = OverwritePolicy::Rename;
        extract_archive(&a, &eo, &ctl()).unwrap();
        assert_eq!(fs::read(dest.join("f.txt")).unwrap(), b"old");
        assert_eq!(fs::read(dest.join("f (1).txt")).unwrap(), b"new");

        let mut eo = extract_opts(&dest);
        eo.overwrite = OverwritePolicy::Overwrite;
        let r = extract_archive(&a, &eo, &ctl()).unwrap();
        assert_eq!(r.files, 1);
        assert_eq!(fs::read(dest.join("f.txt")).unwrap(), b"new");

        write(&dest.join("f.txt"), b"old");
        let mut eo = extract_opts(&dest);
        eo.overwrite = OverwritePolicy::Ask;
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen2 = seen.clone();
        let c = ctl().with_conflict_handler(move |info| {
            seen2.lock().unwrap().push(info.entry.clone());
            Resolution::Overwrite
        });
        extract_archive(&a, &eo, &c).unwrap();
        assert_eq!(seen.lock().unwrap().as_slice(), ["f.txt"]);
        assert_eq!(fs::read(dest.join("f.txt")).unwrap(), b"new");

        write(&dest.join("f.txt"), b"old");
        let c = ctl().with_conflict_handler(|_| Resolution::Cancel);
        let e = extract_archive(&a, &eo, &c).unwrap_err();
        assert!(e.is_cancelled());
        assert_eq!(fs::read(dest.join("f.txt")).unwrap(), b"old");
    }
}

#[test]
fn create_never_replaces_existing_output_silently() {
    let tmp = tempfile::tempdir().unwrap();
    let src = make_tree(tmp.path());
    let out = tmp.path().join("keep.zip");
    fs::write(&out, b"precious").unwrap();
    let mut o = create_opts(ArchiveFormat::Zip, &out, vec![src.clone()]);
    let e = create_archive(&o, &ctl()).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::OutputExists);
    assert_eq!(fs::read(&out).unwrap(), b"precious");
    o.overwrite = true;
    create_archive(&o, &ctl()).unwrap();
    assert_eq!(detect_format(&out).unwrap(), ArchiveFormat::Zip);
}

#[test]
fn output_inside_source_dir_is_not_archived_into_itself() {
    let tmp = tempfile::tempdir().unwrap();
    let src = make_tree(tmp.path());
    let out = src.join("self.tar.gz");
    create_archive(&create_opts(ArchiveFormat::TarGz, &out, vec![src.clone()]), &ctl()).unwrap();
    let l = list_archive(&out, None, &SafetyLimits::default(), &ctl()).unwrap();
    assert!(!l.entries.iter().any(|e| e.path.ends_with("self.tar.gz")));
    assert!(fs::read_dir(&src).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().ends_with(".tmp")));
}

#[test]
fn progress_is_reported_and_finishes() {
    let tmp = tempfile::tempdir().unwrap();
    let src = make_tree(tmp.path());
    let events = Arc::new(Mutex::new(Vec::<Progress>::new()));
    let e2 = events.clone();
    let c = ctl().with_progress(move |p| e2.lock().unwrap().push(p.clone()));
    let a = tmp.path().join("p.tar.gz");
    create_archive(&create_opts(ArchiveFormat::TarGz, &a, vec![src]), &c).unwrap();
    {
        let ev = events.lock().unwrap();
        let last = ev.last().unwrap();
        assert_eq!(last.phase, Phase::Finished);
        assert_eq!(last.fraction, Some(1.0));
        assert_eq!(Some(last.bytes_done), last.bytes_total);
        assert!(ev.windows(2).all(|w| w[0].bytes_done <= w[1].bytes_done));
        assert!(ev.iter().any(|p| p.current.is_some()));
    }
    events.lock().unwrap().clear();
    extract_archive(&a, &extract_opts(&tmp.path().join("x")), &c).unwrap();
    let ev = events.lock().unwrap();
    let last = ev.last().unwrap();
    assert_eq!(last.phase, Phase::Finished);
    assert!(ev.iter().all(|p| p.fraction.is_none_or(|f| (0.0..=1.0).contains(&f))));
}

#[test]
fn cancel_during_create_keeps_existing_output_and_leaves_no_temp_files() {
    let tmp = tempfile::tempdir().unwrap();
    let src = make_tree(tmp.path());
    let out_dir = tmp.path().join("out");
    fs::create_dir_all(&out_dir).unwrap();
    let out = out_dir.join("keep.zip");
    fs::write(&out, b"previous archive").unwrap();
    for format in [ArchiveFormat::Zip, ArchiveFormat::TarXz] {
        let target = if format == ArchiveFormat::Zip { out.clone() } else { out_dir.join("keep.tar.xz") };
        if target != out {
            fs::write(&target, b"previous archive").unwrap();
        }
        let token = CancellationToken::new();
        let t2 = token.clone();
        let c = ctl().with_cancel(token).with_progress_interval(Duration::ZERO).with_progress(move |p| {
            if p.bytes_done > 100_000 {
                t2.cancel();
            }
        });
        let mut o = create_opts(format, &target, vec![src.clone()]);
        o.overwrite = true;
        let e = create_archive(&o, &c).unwrap_err();
        assert!(e.is_cancelled(), "{format}: {e}");
        assert_eq!(fs::read(&target).unwrap(), b"previous archive");
    }
    let leftovers: Vec<_> = fs::read_dir(&out_dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(leftovers.len(), 2, "{leftovers:?}");
}

#[test]
fn cancel_during_extract_removes_partial_file() {
    let tmp = tempfile::tempdir().unwrap();
    let src = make_tree(tmp.path());
    let a = tmp.path().join("c.zip");
    let mut o = create_opts(ArchiveFormat::Zip, &a, vec![src]);
    o.include_root_dir = false;
    create_archive(&o, &ctl()).unwrap();
    let token = CancellationToken::new();
    let t2 = token.clone();
    let c = ctl().with_cancel(token).with_progress_interval(Duration::ZERO).with_progress(move |p| {
        if p.bytes_done > 1_000_000 {
            t2.cancel();
        }
    });
    let dest = tmp.path().join("dest");
    let e = extract_archive(&a, &extract_opts(&dest), &c).unwrap_err();
    assert!(e.is_cancelled());
    for (name, _) in tree_map(&dest) {
        assert!(!name.ends_with(".tmp") && !name.contains(".tmp"), "temp file left behind: {name}");
    }
}

#[test]
fn zip_aes_password_roundtrip() {
    let tmp = tempfile::tempdir().unwrap();
    let src = make_tree(tmp.path());
    let a = tmp.path().join("secret.zip");
    let mut o = create_opts(ArchiveFormat::Zip, &a, vec![src.clone()]);
    o.password = Some(Secret::new("pässwörd-Đ"));
    o.include_root_dir = false;
    create_archive(&o, &ctl()).unwrap();

    let l = list_archive(&a, None, &SafetyLimits::default(), &ctl()).unwrap();
    assert!(l.encrypted);

    let dest = tmp.path().join("nopw");
    let e = extract_archive(&a, &extract_opts(&dest), &ctl()).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::PasswordRequired);
    assert!(!dest.join("big.bin").exists());

    let mut eo = extract_opts(&tmp.path().join("badpw"));
    eo.password = Some(Secret::new("wrong"));
    assert_eq!(extract_archive(&a, &eo, &ctl()).unwrap_err().kind(), ErrorKind::InvalidPassword);

    let e = test_archive(&a, Some(&Secret::new("wrong")), &SafetyLimits::default(), &ctl()).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::InvalidPassword);
    assert!(test_archive(&a, Some(&Secret::new("pässwörd-Đ")), &SafetyLimits::default(), &ctl()).unwrap().is_ok());

    let mut eo = extract_opts(&tmp.path().join("goodpw"));
    eo.password = Some(Secret::new("pässwörd-Đ"));
    extract_archive(&a, &eo, &ctl()).unwrap();
    assert_eq!(tree_map(&tmp.path().join("goodpw")), tree_map(&src));

    // the plain bytes must not be visible in the archive
    let raw = fs::read(&a).unwrap();
    assert!(!raw.windows(11).any(|w| w == b"hello world"));
}

#[test]
fn password_not_supported_for_tar_and_debug_does_not_leak() {
    let tmp = tempfile::tempdir().unwrap();
    let src = make_tree(tmp.path());
    let mut o = create_opts(ArchiveFormat::TarGz, &tmp.path().join("x.tar.gz"), vec![src]);
    o.password = Some(Secret::new("hunter2"));
    assert_eq!(create_archive(&o, &ctl()).unwrap_err().kind(), ErrorKind::Unsupported);
    assert!(!format!("{o:?}").contains("hunter2"));
    assert!(!serde_json::to_string(&o).unwrap().contains("hunter2"));
}

#[test]
fn truncated_and_corrupt_archives_are_reported() {
    let tmp = tempfile::tempdir().unwrap();
    let src = make_tree(tmp.path());
    for format in MULTI_FORMATS {
        let a = tmp.path().join(format!("t.{}", format.extension()));
        let mut o = create_opts(format, &a, vec![src.clone()]);
        o.level = CompressionLevel::Store;
        if !format.capabilities().store_level {
            o.level = CompressionLevel::Fast;
        }
        create_archive(&o, &ctl()).unwrap();
        let bytes = fs::read(&a).unwrap();
        let cut = tmp.path().join(format!("cut.{}", format.extension()));
        fs::write(&cut, &bytes[..bytes.len() / 2]).unwrap();
        let res = test_archive(&cut, None, &SafetyLimits::default(), &ctl());
        match res {
            Err(e) => assert!(matches!(e.kind(), ErrorKind::Corrupt | ErrorKind::UnknownFormat), "{format}: {e}"),
            Ok(r) => assert!(!r.is_ok(), "{format}: truncated archive passed the test"),
        }
        let dest = tmp.path().join(format!("cutdest-{format}"));
        let res = extract_archive(&cut, &extract_opts(&dest), &ctl());
        match res {
            Err(_) => {}
            Ok(r) => assert!(!r.failed.is_empty(), "{format}: truncated archive extracted without errors"),
        }
    }
}

#[test]
fn zip_crc_mismatch_is_detected_per_entry() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("s");
    write(&src.join("good.txt"), b"good file content");
    write(&src.join("bad.txt"), b"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA");
    let a = tmp.path().join("crc.zip");
    let mut o = create_opts(ArchiveFormat::Zip, &a, vec![src.clone()]);
    o.level = CompressionLevel::Store;
    o.include_root_dir = false;
    create_archive(&o, &ctl()).unwrap();
    let mut bytes = fs::read(&a).unwrap();
    let pos = bytes.windows(8).position(|w| w == b"AAAAAAAA").unwrap();
    bytes[pos + 3] = b'B';
    fs::write(&a, &bytes).unwrap();

    let t = test_archive(&a, None, &SafetyLimits::default(), &ctl()).unwrap();
    assert!(!t.is_ok());
    assert_eq!(t.issues.len(), 1);
    assert_eq!(t.issues[0].path, "bad.txt");
    assert_eq!(t.issues[0].error.kind, ErrorKind::Corrupt);

    let dest = tmp.path().join("d");
    let r = extract_archive(&a, &extract_opts(&dest), &ctl()).unwrap();
    assert_eq!(r.failed.len(), 1);
    assert_eq!(fs::read(dest.join("good.txt")).unwrap(), b"good file content");
    assert!(!dest.join("bad.txt").exists(), "a file with a bad checksum must not be left behind");
}

#[test]
fn gz_corruption_is_detected() {
    let tmp = tempfile::tempdir().unwrap();
    let input = tmp.path().join("d.bin");
    fs::write(&input, noise(200_000, 5)).unwrap();
    let rep = compress_file(&input, None, ArchiveFormat::Gz, CompressionLevel::Normal, false, &ctl()).unwrap();
    let mut bytes = fs::read(&rep.output).unwrap();
    let mid = bytes.len() / 2;
    bytes[mid] ^= 0xff;
    fs::write(&rep.output, &bytes).unwrap();
    let e = decompress_file(&rep.output, Some(&tmp.path().join("o.bin")), false, &SafetyLimits::default(), &ctl()).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::Corrupt);
    assert!(!tmp.path().join("o.bin").exists());
}

#[test]
fn level_mapping() {
    use CompressionLevel::*;
    assert_eq!(Fast.for_codec(Codec::Gzip).unwrap(), 1);
    assert_eq!(Normal.for_codec(Codec::Gzip).unwrap(), 6);
    assert_eq!(Maximum.for_codec(Codec::Xz).unwrap(), 9);
    assert_eq!(Normal.for_codec(Codec::Zstd).unwrap(), 3);
    assert_eq!(Maximum.for_codec(Codec::Zstd).unwrap(), 19);
    assert_eq!(High.for_codec(Codec::Zstd).unwrap(), 12);
    assert_eq!(High.for_codec(Codec::Gzip).unwrap(), 8);
    assert_eq!(High.zip_level(), Some(8));
    assert_eq!("high".parse::<CompressionLevel>().unwrap(), High);
    assert!(Store.for_codec(Codec::Gzip).is_err());
    assert!(Store.for_codec(Codec::Zstd).is_err());
    assert_eq!(Store.zip_level(), None);
    assert_eq!("max".parse::<CompressionLevel>().unwrap(), Maximum);
    assert!("bogus".parse::<CompressionLevel>().is_err());
}

#[test]
fn format_names_and_extensions() {
    use std::path::Path;
    for f in ArchiveFormat::ALL {
        assert_eq!(f.name().parse::<ArchiveFormat>().unwrap(), f);
    }
    assert_eq!(ArchiveFormat::from_path_extension(Path::new("A.TGZ")), Some(ArchiveFormat::TarGz));
    assert_eq!(ArchiveFormat::from_path_extension(Path::new("x.tar.zst")), Some(ArchiveFormat::TarZst));
    assert_eq!(ArchiveFormat::from_path_extension(Path::new("x.txt")), None);
    assert_eq!(ArchiveFormat::TarBz2.strip_extension("a.b.tar.bz2").as_deref(), Some("a.b"));
    assert!(ArchiveFormat::Gz.is_single_stream() && !ArchiveFormat::Zip.is_single_stream());
    assert!(ArchiveFormat::Zip.capabilities().password && !ArchiveFormat::TarGz.capabilities().password);
}

#[test]
fn exact_selection_does_not_treat_names_as_patterns() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("s");
    write(&src.join("data[1].txt"), b"star");
    write(&src.join("data1.txt"), b"abc");
    write(&src.join("dir[1]").join("in.txt"), b"in");
    write(&src.join("dir[1]x").join("other.txt"), b"other");
    for format in [ArchiveFormat::Zip, ArchiveFormat::TarZst] {
        let a = tmp.path().join(format!("ex.{}", format.extension()));
        let mut o = create_opts(format, &a, vec![src.clone()]);
        o.include_root_dir = false;
        create_archive(&o, &ctl()).unwrap();
        let dest = tmp.path().join(format!("exd-{format}"));
        let mut eo = extract_opts(&dest);
        eo.select_exact = vec!["data[1].txt".into(), "dir[1]".into()];
        extract_archive(&a, &eo, &ctl()).unwrap();
        assert_eq!(fs::read(dest.join("data[1].txt")).unwrap(), b"star");
        assert!(!dest.join("data1.txt").exists());
        assert!(dest.join("dir[1]").join("in.txt").exists());
        assert!(!dest.join("dir[1]x").exists());
    }
}

#[test]
fn concatenated_members_are_decoded_completely() {
    let tmp = tempfile::tempdir().unwrap();
    for format in [ArchiveFormat::Gz, ArchiveFormat::Bz2, ArchiveFormat::Xz, ArchiveFormat::Zst] {
        let (a, b) = (tmp.path().join("a.txt"), tmp.path().join("b.txt"));
        fs::write(&a, b"first part;").unwrap();
        fs::write(&b, b"second part").unwrap();
        let ca = compress_file(&a, Some(&tmp.path().join(format!("a.{format}"))), format, CompressionLevel::Fast, true, &ctl()).unwrap();
        let cb = compress_file(&b, Some(&tmp.path().join(format!("b.{format}"))), format, CompressionLevel::Fast, true, &ctl()).unwrap();
        let joined = tmp.path().join(format!("joined.{format}"));
        let mut bytes = fs::read(&ca.output).unwrap();
        bytes.extend(fs::read(&cb.output).unwrap());
        fs::write(&joined, bytes).unwrap();
        let out = tmp.path().join(format!("joined-{format}.txt"));
        decompress_file(&joined, Some(&out), false, &SafetyLimits::default(), &ctl()).unwrap();
        assert_eq!(fs::read(&out).unwrap(), b"first part;second part", "{format}");
    }
}
