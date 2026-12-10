mod common;

use archive_core::*;
use common::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

const VOL: u64 = 256 * 1024;

fn vol_opts(format: ArchiveFormat, output: &Path, src: &Path, size: u64, style: VolumeStyle) -> CreateOptions {
    let mut o = create_opts(format, output, vec![src.to_path_buf()]);
    o.include_root_dir = false;
    o.volume_size = Some(size);
    o.volume_style = style;
    o
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}

fn check_all_ways(volumes: &[PathBuf], password: Option<&Secret>, src: &Path, tmp: &Path, tag: &str) {
    let expected = tree_map(src);
    let picks = [volumes[0].clone(), volumes[volumes.len() / 2].clone(), volumes[volumes.len() - 1].clone()];
    for (i, open) in picks.iter().enumerate() {
        let l =
            list_archive(open, password, &SafetyLimits::default(), &ctl()).unwrap_or_else(|e| panic!("{tag} list {}: {e}", open.display()));
        assert_eq!(l.volume_count as usize, volumes.len(), "{tag}");
        let on_disk: u64 = volumes.iter().map(|v| fs::metadata(v).unwrap().len()).sum();
        assert_eq!(l.archive_size, on_disk, "{tag}");
        let t = test_archive(open, password, &SafetyLimits::default(), &ctl()).unwrap();
        assert!(t.is_ok(), "{tag}: {:?}", t.issues);
        let dest = tmp.join(format!("dest-{tag}-{i}"));
        let mut eo = extract_opts(&dest);
        eo.password = password.cloned();
        let r = extract_archive(open, &eo, &ctl()).unwrap_or_else(|e| panic!("{tag} extract {}: {e}", open.display()));
        assert!(r.failed.is_empty() && r.skipped.is_empty(), "{tag}: {r:?}");
        assert_eq!(tree_map(&dest), expected, "{tag}");
    }
}

#[test]
fn numbered_volumes_roundtrip_for_every_format() {
    let tmp = tempfile::tempdir().unwrap();
    let src = make_tree(tmp.path());
    for format in MULTI_FORMATS {
        let out = tmp.path().join(format!("out-{}", format.name())).join(format!("a.{}", format.extension()));
        let rep =
            create_archive(&vol_opts(format, &out, &src, VOL, VolumeStyle::Numbered), &ctl()).unwrap_or_else(|e| panic!("{format}: {e}"));
        assert!(rep.volumes.len() > 1, "{format}: {:?}", rep.volumes);
        assert_eq!(rep.output, rep.volumes[0]);
        for (i, v) in rep.volumes.iter().enumerate() {
            assert_eq!(v.file_name().unwrap().to_string_lossy(), format!("a.{}.{:03}", format.extension(), i + 1));
            let len = fs::metadata(v).unwrap().len();
            if i + 1 < rep.volumes.len() {
                assert_eq!(len, VOL, "{format}");
            } else {
                assert!(len > 0 && len <= VOL, "{format}");
            }
        }
        assert!(!out.exists(), "{format}: the logical name must not be created");
        assert_eq!(names(out.parent().unwrap()).len(), rep.volumes.len(), "{format}: stray files");
        assert_eq!(rep.bytes_out, rep.volumes.iter().map(|v| fs::metadata(v).unwrap().len()).sum::<u64>());
        assert_eq!(detect_format(&rep.volumes[1]).unwrap(), format);
        check_all_ways(&rep.volumes, None, &src, tmp.path(), &format!("n-{}", format.name()));

        // The pieces are a plain split: joined, they are the ordinary archive.
        let joined = tmp.path().join(format!("joined.{}", format.extension()));
        let mut bytes = Vec::new();
        for v in &rep.volumes {
            bytes.extend(fs::read(v).unwrap());
        }
        fs::write(&joined, &bytes).unwrap();
        let t = test_archive(&joined, None, &SafetyLimits::default(), &ctl()).unwrap();
        assert!(t.is_ok(), "{format}: {:?}", t.issues);
    }
}

#[test]
fn encrypted_volumes_roundtrip() {
    let tmp = tempfile::tempdir().unwrap();
    let src = make_tree(tmp.path());
    let pw = Secret::new("mật-khẩu-1");
    for (format, style, name) in [
        (ArchiveFormat::Zip, VolumeStyle::Numbered, "z-n.zip"),
        (ArchiveFormat::Zip, VolumeStyle::ZipSpan, "z-s.zip"),
        (ArchiveFormat::Tzip, VolumeStyle::Numbered, "t.tzip"),
    ] {
        let out = tmp.path().join(format!("o-{name}")).join(name);
        let mut o = vol_opts(format, &out, &src, VOL, style);
        o.password = Some(pw.clone());
        let rep = create_archive(&o, &ctl()).unwrap();
        assert!(rep.volumes.len() > 1);
        let e = extract_archive(&rep.volumes[0], &extract_opts(&tmp.path().join("nopw")), &ctl()).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::PasswordRequired, "{name}");
        check_all_ways(&rep.volumes, Some(&pw), &src, tmp.path(), name);
    }
}

#[test]
fn zip_span_layout_follows_appnote() {
    let tmp = tempfile::tempdir().unwrap();
    let src = make_tree(tmp.path());
    let out = tmp.path().join("o").join("data.zip");
    let rep = create_archive(&vol_opts(ArchiveFormat::Zip, &out, &src, VOL, VolumeStyle::ZipSpan), &ctl()).unwrap();
    let n = rep.volumes.len();
    assert!(n > 3);
    let expected: Vec<String> = (1..n).map(|i| format!("data.z{i:02}")).chain(["data.zip".to_string()]).collect();
    assert_eq!(names(out.parent().unwrap()), expected);
    assert_eq!(rep.volumes[n - 1], out);
    let first = fs::read(&rep.volumes[0]).unwrap();
    assert_eq!(&first[..4], b"PK\x07\x08", "spanning marker");
    assert_eq!(&first[4..8], b"PK\x03\x04", "the first local header follows the marker");
    for v in &rep.volumes[..n - 1] {
        assert!(fs::metadata(v).unwrap().len() <= VOL);
    }
    // End record: this disk is the last one, and the central directory starts on a disk that exists.
    let last = fs::read(&out).unwrap();
    let e = &last[last.len() - 22..];
    assert_eq!(&e[..4], b"PK\x05\x06");
    assert_eq!(u16::from_le_bytes([e[4], e[5]]) as usize, n - 1);
    assert!((u16::from_le_bytes([e[6], e[7]]) as usize) < n);
    check_all_ways(&rep.volumes, None, &src, tmp.path(), "span");
    // The disks can be opened from the `.zip`, from `.z01` or from any middle disk.
    assert_eq!(default_extract_dir(&rep.volumes[0]), tmp.path().join("o").join("data"));
}

#[test]
fn zip_span_that_fits_one_disk_is_an_ordinary_zip() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("s");
    write(&src.join("a.txt"), b"small");
    let out = tmp.path().join("o").join("one.zip");
    let rep = create_archive(&vol_opts(ArchiveFormat::Zip, &out, &src, 10 * 1024 * 1024, VolumeStyle::ZipSpan), &ctl()).unwrap();
    assert_eq!(rep.volumes, vec![out.clone()]);
    assert_eq!(names(out.parent().unwrap()), vec!["one.zip"]);
    assert_eq!(&fs::read(&out).unwrap()[..4], b"PK\x03\x04");
    assert!(test_archive(&out, None, &SafetyLimits::default(), &ctl()).unwrap().is_ok());

    let out = tmp.path().join("o2").join("one.tar.gz");
    let rep = create_archive(&vol_opts(ArchiveFormat::TarGz, &out, &src, 10 * 1024 * 1024, VolumeStyle::Numbered), &ctl()).unwrap();
    assert_eq!(names(out.parent().unwrap()), vec!["one.tar.gz.001"]);
    assert_eq!(rep.volumes.len(), 1);
    assert!(test_archive(&rep.volumes[0], None, &SafetyLimits::default(), &ctl()).unwrap().is_ok());
}

#[test]
fn selection_works_on_volumes() {
    let tmp = tempfile::tempdir().unwrap();
    let src = make_tree(tmp.path());
    for (format, style) in [(ArchiveFormat::Zip, VolumeStyle::ZipSpan), (ArchiveFormat::TarZst, VolumeStyle::Numbered)] {
        let out = tmp.path().join(format!("sel-{format}")).join(format!("s.{}", format.extension()));
        let rep = create_archive(&vol_opts(format, &out, &src, VOL, style), &ctl()).unwrap();
        let dest = tmp.path().join(format!("seld-{format}"));
        let mut eo = extract_opts(&dest);
        eo.select_exact = vec!["a/same.txt".into(), "hello.txt".into()];
        let r = extract_archive(&rep.volumes[rep.volumes.len() - 1], &eo, &ctl()).unwrap();
        assert_eq!(r.files, 2, "{format}");
        assert_eq!(fs::read(dest.join("a/same.txt")).unwrap(), b"in a");
        assert!(!dest.join("big.bin").exists());
    }
}

#[test]
fn missing_volumes_are_reported_by_name() {
    let tmp = tempfile::tempdir().unwrap();
    let src = make_tree(tmp.path());
    for (format, style, ext) in [(ArchiveFormat::Zip, VolumeStyle::ZipSpan, "zip"), (ArchiveFormat::Tzip, VolumeStyle::Numbered, "tzip")] {
        let out = tmp.path().join(format!("m-{ext}-{style:?}")).join(format!("m.{ext}"));
        let rep = create_archive(&vol_opts(format, &out, &src, VOL, style), &ctl()).unwrap();
        let n = rep.volumes.len();
        let missing = |p: &Path| p.to_path_buf();

        // a middle volume
        let mid = rep.volumes[2].clone();
        let backup = fs::read(&mid).unwrap();
        fs::remove_file(&mid).unwrap();
        for open in [&rep.volumes[0], &rep.volumes[n - 1], &rep.volumes[3]] {
            match list_archive(open, None, &SafetyLimits::default(), &ctl()).unwrap_err() {
                ArchiveError::MissingVolume(p) => assert_eq!(p, missing(&mid)),
                e => panic!("{ext}: expected MissingVolume, got {e}"),
            }
        }
        assert_eq!(
            extract_archive(&rep.volumes[0], &extract_opts(&tmp.path().join("x")), &ctl()).unwrap_err().kind(),
            ErrorKind::MissingVolume
        );
        fs::write(&mid, backup).unwrap();
        assert!(test_archive(&rep.volumes[0], None, &SafetyLimits::default(), &ctl()).unwrap().is_ok());

        // the first volume
        let first = rep.volumes[0].clone();
        let backup = fs::read(&first).unwrap();
        fs::remove_file(&first).unwrap();
        let e = list_archive(&rep.volumes[1], None, &SafetyLimits::default(), &ctl()).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::MissingVolume, "{ext}: {e}");
        fs::write(&first, backup).unwrap();

        // the last volume
        let last = rep.volumes[n - 1].clone();
        let backup = fs::read(&last).unwrap();
        fs::remove_file(&last).unwrap();
        let e = test_archive(&rep.volumes[0], None, &SafetyLimits::default(), &ctl());
        match (style, e) {
            (VolumeStyle::ZipSpan, Err(e)) => assert_eq!(e.kind(), ErrorKind::MissingVolume),
            (VolumeStyle::Numbered, Err(e)) => assert_eq!(e.kind(), ErrorKind::Corrupt, "{e}"),
            (_, Ok(t)) => assert!(!t.is_ok(), "a truncated archive must not pass"),
        }
        fs::write(&last, backup).unwrap();
    }
}

#[test]
fn damage_inside_a_volume_is_detected() {
    let tmp = tempfile::tempdir().unwrap();
    let src = make_tree(tmp.path());
    for (format, style) in [(ArchiveFormat::Tzip, VolumeStyle::Numbered), (ArchiveFormat::Zip, VolumeStyle::ZipSpan)] {
        let out = tmp.path().join(format!("d-{format}")).join(format!("d.{}", format.extension()));
        let rep = create_archive(&vol_opts(format, &out, &src, VOL, style), &ctl()).unwrap();
        let victim = &rep.volumes[3];
        let mut bytes = fs::read(victim).unwrap();
        for b in bytes.iter_mut().skip(1000).take(64) {
            *b ^= 0x5a;
        }
        fs::write(victim, bytes).unwrap();
        match test_archive(&rep.volumes[0], None, &SafetyLimits::default(), &ctl()) {
            Ok(t) => assert!(!t.is_ok(), "{format}: damage went unnoticed"),
            Err(e) => assert_ne!(e.kind(), ErrorKind::Io, "{format}: {e}"),
        }
    }
}

#[test]
fn existing_volumes_are_protected_and_stale_ones_removed() {
    let tmp = tempfile::tempdir().unwrap();
    let src = make_tree(tmp.path());
    let small = tmp.path().join("small");
    write(&small.join("only.txt"), b"tiny");
    for (format, style, ext) in [(ArchiveFormat::Zip, VolumeStyle::ZipSpan, "zip"), (ArchiveFormat::TarXz, VolumeStyle::Numbered, "tar.xz")]
    {
        let dir = tmp.path().join(format!("w-{ext}"));
        let out = dir.join(format!("w.{ext}"));
        let big = create_archive(&vol_opts(format, &out, &src, VOL, style), &ctl()).unwrap();
        assert!(big.volumes.len() > 2);
        let before = names(&dir);
        let e = create_archive(&vol_opts(format, &out, &small, VOL, style), &ctl()).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::OutputExists, "{ext}: {e}");
        assert_eq!(names(&dir), before, "a refused create must not touch anything");

        let mut o = vol_opts(format, &out, &small, VOL, style);
        o.overwrite = true;
        let rep = create_archive(&o, &ctl()).unwrap();
        assert_eq!(rep.volumes.len(), 1, "{ext}");
        let after = names(&dir);
        assert_eq!(after.len(), 1, "{ext}: stale volumes left behind: {after:?}");
        let l = list_archive(&rep.volumes[0], None, &SafetyLimits::default(), &ctl()).unwrap();
        assert_eq!(l.file_count, 1);
    }
}

#[test]
fn the_output_volumes_are_not_archived_into_themselves() {
    let tmp = tempfile::tempdir().unwrap();
    for (format, style) in [(ArchiveFormat::TarZst, VolumeStyle::Numbered), (ArchiveFormat::Zip, VolumeStyle::ZipSpan)] {
        let src = make_tree(&tmp.path().join(format!("t-{format}")));
        let out = src.join(format!("self.{}", format.extension()));
        let mut o = vol_opts(format, &out, &src, VOL, style);
        create_archive(&o, &ctl()).unwrap();
        o.overwrite = true;
        let rep = create_archive(&o, &ctl()).unwrap();
        let l = list_archive(&rep.volumes[0], None, &SafetyLimits::default(), &ctl()).unwrap();
        assert!(
            l.entries.iter().all(|e| !e.path.starts_with("self.")),
            "{format}: {:?}",
            l.entries.iter().map(|e| &e.path).collect::<Vec<_>>()
        );
    }
}

#[test]
fn cancel_while_splitting_leaves_nothing_behind() {
    let tmp = tempfile::tempdir().unwrap();
    let src = make_tree(tmp.path());
    for (format, style) in [(ArchiveFormat::Zip, VolumeStyle::ZipSpan), (ArchiveFormat::TarGz, VolumeStyle::Numbered)] {
        let dir = tmp.path().join(format!("c-{format}"));
        let out = dir.join(format!("c.{}", format.extension()));
        let token = CancellationToken::new();
        let t2 = token.clone();
        let c = ctl().with_cancel(token).with_progress_interval(Duration::ZERO).with_progress(move |p| {
            if p.current.as_deref().is_some_and(|c| c.ends_with(".002") || c.ends_with(".z02")) {
                t2.cancel();
            }
        });
        let e = create_archive(&vol_opts(format, &out, &src, VOL, style), &c).unwrap_err();
        assert!(e.is_cancelled(), "{format}: {e}");
        assert!(names(&dir).is_empty(), "{format}: {:?}", names(&dir));
    }
}

#[test]
fn invalid_volume_settings_are_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    let src = make_tree(tmp.path());
    let out = tmp.path().join("bad.zip");
    let e = create_archive(&vol_opts(ArchiveFormat::Zip, &out, &src, 1000, VolumeStyle::Numbered), &ctl()).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::InvalidInput);
    let out = tmp.path().join("bad.tzip");
    let e = create_archive(&vol_opts(ArchiveFormat::Tzip, &out, &src, VOL, VolumeStyle::ZipSpan), &ctl()).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::Unsupported);
    assert!(names(tmp.path()).iter().all(|n| !n.starts_with("bad")));
}

#[test]
fn single_stream_volumes_can_be_decompressed() {
    let tmp = tempfile::tempdir().unwrap();
    let input = tmp.path().join("report.log");
    let data = noise(700_000, 3);
    fs::write(&input, &data).unwrap();
    compress_file(&input, None, ArchiveFormat::Gz, CompressionLevel::Fast, false, &ctl()).unwrap();
    let gz = fs::read(tmp.path().join("report.log.gz")).unwrap();
    fs::remove_file(&input).unwrap();
    let chunk = gz.len() / 3 + 1;
    for (i, part) in gz.chunks(chunk).enumerate() {
        fs::write(tmp.path().join(format!("report.log.gz.{:03}", i + 1)), part).unwrap();
    }
    fs::remove_file(tmp.path().join("report.log.gz")).unwrap();
    let rep = decompress_file(&tmp.path().join("report.log.gz.002"), None, false, &SafetyLimits::default(), &ctl()).unwrap();
    assert_eq!(rep.output, tmp.path().join("report.log"));
    assert_eq!(fs::read(&input).unwrap(), data);
    assert_eq!(default_decompress_output(&tmp.path().join("report.log.gz.001")), tmp.path().join("report.log"));
}

#[test]
fn volume_names_map_to_the_archive_name() {
    for (given, expected) in [("x/a.zip.001", "x/a"), ("x/a.tar.gz.012", "x/a"), ("x/a.z01", "x/a"), ("x/a.tzip.003", "x/a")] {
        assert_eq!(default_extract_dir(Path::new(given)), PathBuf::from(expected), "{given}");
    }
}

#[test]
fn hostile_spanned_zip_headers_never_panic() {
    let tmp = tempfile::tempdir().unwrap();
    let src = make_tree(tmp.path());
    let out = tmp.path().join("h").join("h.zip");
    let rep = create_archive(&vol_opts(ArchiveFormat::Zip, &out, &src, VOL, VolumeStyle::ZipSpan), &ctl()).unwrap();
    let last = fs::read(&out).unwrap();
    let eocd = last.len() - 22;
    assert_eq!(&last[eocd..eocd + 4], b"PK\x05\x06");
    let try_open = |bytes: &[u8]| {
        fs::write(&out, bytes).unwrap();
        let r = list_archive(&rep.volumes[0], None, &SafetyLimits::default(), &ctl());
        let _ = test_archive(&rep.volumes[0], None, &SafetyLimits::default(), &ctl());
        r.map(|_| ())
    };
    // (offset in the end record, replacement) pairs
    let mutations: [(usize, &[u8]); 8] = [
        (4, &[0xFE, 0xFF]),              // disk number far beyond the existing disks
        (4, &[0xFF, 0xFF]),              // ZIP64 sentinel without a ZIP64 record
        (6, &[0x77, 0x00]),              // central directory on a non-existent disk
        (12, &[0xF0, 0xFF, 0xFF, 0x7F]), // enormous central directory
        (12, &[0xFF, 0xFF, 0xFF, 0xFF]), // sentinel without a ZIP64 record
        (16, &[0xF0, 0xFF, 0xFF, 0x7F]), // central directory offset beyond the disk
        (10, &[0x01, 0x00]),             // wrong entry count
        (16, &[0x00, 0x00, 0x00, 0x00]), // offset pointing at the start of the disk
    ];
    for (off, bytes) in mutations {
        let mut m = last.clone();
        m[eocd + off..eocd + off + bytes.len()].copy_from_slice(bytes);
        assert!(try_open(&m).is_err(), "mutation at {off} {bytes:?} was accepted");
    }
    // Random damage anywhere in the last disk: any outcome is fine except a panic.
    let noise = noise(300, 11);
    for (i, pair) in noise.chunks(2).enumerate() {
        let mut m = last.clone();
        let at = last.len() - 1 - (pair[0] as usize * 7 + i * 13) % last.len().min(4000);
        m[at] ^= pair[1] | 1;
        let _ = try_open(&m);
    }
    // Damage in the central directory records of the middle: bad disk numbers inside a record.
    let mut m = last.clone();
    let cd = last.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
    m[cd + 34] = 0xEE;
    assert!(try_open(&m).is_err());
    fs::write(&out, &last).unwrap();
    assert!(test_archive(&rep.volumes[0], None, &SafetyLimits::default(), &ctl()).unwrap().is_ok());
}
