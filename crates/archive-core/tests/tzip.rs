mod common;

use archive_core::{
    create_archive, detect_format, extract_archive, list_archive, test_archive, ArchiveFormat, CancellationToken, CompressionLevel,
    ErrorKind, SafetyLimits, Secret,
};
use common::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

const BS: u32 = 65536;

fn text(n: usize, len: usize) -> Vec<u8> {
    let mut v = Vec::with_capacity(len + 40);
    let mut i = 0;
    while v.len() < len {
        v.extend_from_slice(format!("file {n} line {i} of compressible text\n").as_bytes());
        i += 1;
    }
    v.truncate(len);
    v
}

/// Five files of 70000 bytes: with 64 KiB blocks they straddle the block boundaries.
fn five_files(root: &Path) -> PathBuf {
    let src = root.join("five");
    for (i, n) in ["a", "b", "c", "d", "e"].iter().enumerate() {
        write(&src.join(format!("{n}.txt")), &text(i, 70000));
    }
    src
}

fn make(root: &Path, src: &Path, name: &str, tweak: impl FnOnce(&mut archive_core::CreateOptions)) -> PathBuf {
    let out = root.join(name);
    let mut o = create_opts(ArchiveFormat::Tzip, &out, vec![src.to_path_buf()]);
    o.include_root_dir = false;
    o.block_size = BS;
    tweak(&mut o);
    create_archive(&o, &ctl()).unwrap();
    out
}

fn footer_index_offset(bytes: &[u8]) -> usize {
    u64::from_le_bytes(bytes[bytes.len() - 96..bytes.len() - 88].try_into().unwrap()) as usize
}

fn flip(path: &Path, at: usize) {
    let mut b = fs::read(path).unwrap();
    b[at] ^= 0x55;
    fs::write(path, b).unwrap();
}

#[test]
fn roundtrip_around_block_boundaries() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("s");
    let sizes = [0usize, 1, 65535, 65536, 65537, 3 * 65536 + 7, 200_000];
    for (i, n) in sizes.iter().enumerate() {
        write(&src.join(format!("f{i}.bin")), &noise(*n, i as u64 + 1));
    }
    write(&src.join("sub").join("t.txt"), &text(9, 150_000));
    fs::create_dir_all(src.join("empty")).unwrap();
    for threads in [1, 2, 8] {
        let a = make(tmp.path(), &src, &format!("r{threads}.tzip"), |o| o.threads = threads);
        assert_eq!(detect_format(&a).unwrap(), ArchiveFormat::Tzip);
        let dest = tmp.path().join(format!("d{threads}"));
        let rep = extract_archive(&a, &extract_opts(&dest), &ctl()).unwrap();
        assert!(rep.failed.is_empty() && rep.skipped.is_empty(), "{rep:?}");
        assert_eq!(tree_map(&src), tree_map(&dest));
    }
}

#[test]
fn output_does_not_depend_on_thread_count() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("s");
    write(&src.join("big.bin"), &noise(500_000, 3));
    write(&src.join("t.txt"), &text(1, 400_000));
    for i in 0..20 {
        write(&src.join("many").join(format!("m{i}.txt")), &text(i, 3000 + i * 100));
    }
    let one = fs::read(make(tmp.path(), &src, "t1.tzip", |o| o.threads = 1)).unwrap();
    for threads in [2, 3, 8] {
        let n = fs::read(make(tmp.path(), &src, &format!("t{threads}.tzip"), |o| o.threads = threads)).unwrap();
        assert!(one == n, "output with {threads} threads differs from the sequential output");
    }
}

#[test]
fn report_shows_threads_and_verification() {
    let tmp = tempfile::tempdir().unwrap();
    let src = five_files(tmp.path());
    let out = tmp.path().join("r.tzip");
    let mut o = create_opts(ArchiveFormat::Tzip, &out, vec![src.clone()]);
    o.block_size = BS;
    o.threads = 3;
    let r = create_archive(&o, &ctl()).unwrap();
    assert!(r.verified && r.threads_used >= 1 && r.threads_used <= 3 && r.warnings.is_empty());
    assert_eq!(r.files, 5);
    let z = tmp.path().join("r.zip");
    let mut zo = create_opts(ArchiveFormat::Zip, &z, vec![src.clone()]);
    assert!(!create_archive(&zo, &ctl()).unwrap().verified);
    fs::remove_file(&z).unwrap();
    zo.verify = Some(true);
    assert!(create_archive(&zo, &ctl()).unwrap().verified);
    let mut bad = create_opts(ArchiveFormat::Tzip, &tmp.path().join("bad.tzip"), vec![src]);
    bad.block_size = 1000;
    assert_eq!(create_archive(&bad, &ctl()).unwrap_err().kind(), ErrorKind::InvalidInput);
}

#[test]
fn levels_and_store() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("s");
    write(&src.join("t.txt"), &text(1, 400_000));
    write(&src.join("n.bin"), &noise(300_000, 5));
    let mut sizes = Vec::new();
    let levels =
        [CompressionLevel::Store, CompressionLevel::Fast, CompressionLevel::Normal, CompressionLevel::High, CompressionLevel::Maximum];
    for level in levels {
        let a = make(tmp.path(), &src, &format!("{level:?}.tzip"), |o| o.level = level);
        sizes.push(fs::metadata(&a).unwrap().len());
        let dest = tmp.path().join(format!("d{level:?}"));
        extract_archive(&a, &extract_opts(&dest), &ctl()).unwrap();
        assert_eq!(tree_map(&src), tree_map(&dest));
    }
    assert!(sizes[0] > 700_000, "store keeps the data as is: {sizes:?}");
    assert!(sizes[1] < 400_000, "text compresses and noise is stored without growing much: {sizes:?}");
    assert!(sizes[3] <= sizes[2], "the high level never compresses worse than normal: {sizes:?}");
}

#[test]
fn strong_levels_store_blocks_that_do_not_compress_and_stay_deterministic() {
    let tmp = tempfile::tempdir().unwrap();
    let noisy = tmp.path().join("noisy");
    write(&noisy.join("n.bin"), &noise(500_000, 11));
    let mixed = tmp.path().join("mixed");
    write(&mixed.join("a.txt"), &text(1, 300_000));
    write(&mixed.join("n.bin"), &noise(300_000, 12));
    for level in [CompressionLevel::High, CompressionLevel::Maximum] {
        let a = make(tmp.path(), &noisy, &format!("n{level:?}.tzip"), |o| o.level = level);
        let len = fs::metadata(&a).unwrap().len();
        assert!(len < 500_000 + 2_000, "{level:?}: noise must be stored, not expanded: {len}");
        let bytes = fs::read(&a).unwrap();
        assert!(bytes[108 + 4] & 1 == 1, "{level:?}: the first block is flagged as stored");

        let one = fs::read(make(tmp.path(), &mixed, &format!("m1{level:?}.tzip"), |o| (o.level, o.threads) = (level, 1))).unwrap();
        let many = fs::read(make(tmp.path(), &mixed, &format!("m4{level:?}.tzip"), |o| (o.level, o.threads) = (level, 4))).unwrap();
        assert!(one == many, "{level:?}: output must not depend on the thread count");
        let dest = tmp.path().join(format!("dm{level:?}"));
        let rep = extract_archive(&tmp.path().join(format!("m1{level:?}.tzip")), &extract_opts(&dest), &ctl()).unwrap();
        assert!(rep.failed.is_empty(), "{rep:?}");
        assert_eq!(tree_map(&mixed), tree_map(&dest));
        assert!(one.len() < 350_000, "{level:?}: the text part is compressed: {}", one.len());
    }
}

#[test]
fn large_blocks_with_long_range_matching_roundtrip() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("s");
    let chunk = noise(1_500_000, 21);
    let mut data = chunk.clone();
    data.extend_from_slice(&text(2, 700_000));
    data.extend_from_slice(&chunk);
    write(&src.join("far.bin"), &data);
    write(&src.join("t.txt"), &text(3, 200_000));
    let a = make(tmp.path(), &src, "ldm.tzip", |o| {
        o.level = CompressionLevel::High;
        o.block_size = 16 << 20;
    });
    assert!(fs::metadata(&a).unwrap().len() < 2_500_000, "the far repeat of the noise is matched");
    let dest = tmp.path().join("d");
    let rep = extract_archive(&a, &extract_opts(&dest), &ctl()).unwrap();
    assert!(rep.failed.is_empty(), "{rep:?}");
    assert_eq!(tree_map(&src), tree_map(&dest));
}

#[test]
fn listing_is_exact_without_extracting() {
    let tmp = tempfile::tempdir().unwrap();
    let src = five_files(tmp.path());
    let a = make(tmp.path(), &src, "l.tzip", |_| {});
    let l = list_archive(&a, None, &SafetyLimits::default(), &ctl()).unwrap();
    assert_eq!((l.file_count, l.dir_count, l.total_size), (5, 0, 350_000));
    assert!(l.total_compressed_size.is_some_and(|c| c > 0 && c < 350_000));
    assert!(l.entries.iter().all(|e| e.size == 70000 && e.modified.is_some()));
    assert_eq!(l.entries[0].path, "a.txt");
}

#[test]
fn selective_extraction_reads_only_what_is_needed() {
    let tmp = tempfile::tempdir().unwrap();
    let src = five_files(tmp.path());
    let a = make(tmp.path(), &src, "s.tzip", |_| {});
    // Damage block 0 (only a.txt and the start of b.txt live there): selecting d.txt must still work.
    flip(&a, 108 + 32 + 5);
    let dest = tmp.path().join("out");
    let mut eo = extract_opts(&dest);
    eo.select_exact = vec!["d.txt".into()];
    let rep = extract_archive(&a, &eo, &ctl()).unwrap();
    assert!(rep.failed.is_empty(), "{rep:?}");
    assert_eq!(fs::read(dest.join("d.txt")).unwrap(), text(3, 70000));
    assert!(!dest.join("a.txt").exists());
}

fn block_offset(bytes: &[u8], n: usize) -> usize {
    let mut at = 108;
    for _ in 0..n {
        at += 32 + u32::from_le_bytes(bytes[at + 12..at + 16].try_into().unwrap()) as usize;
    }
    at
}

#[test]
fn damaged_block_only_affects_the_files_stored_in_it() {
    let tmp = tempfile::tempdir().unwrap();
    let src = five_files(tmp.path());
    let a = make(tmp.path(), &src, "d.tzip", |_| {});
    let bytes = fs::read(&a).unwrap();
    // Block 0 holds only the first 64 KiB of a.txt; block 1 holds the end of a.txt and the start of b.txt.
    for (block, expected_bad) in [(0usize, vec!["a.txt"]), (1, vec!["a.txt", "b.txt"])] {
        let p = tmp.path().join(format!("d{block}.tzip"));
        fs::write(&p, &bytes).unwrap();
        flip(&p, block_offset(&bytes, block) + 32 + 5);
        let report = test_archive(&p, None, &SafetyLimits::default(), &ctl()).unwrap();
        let bad: Vec<_> = report.issues.iter().map(|i| i.path.as_str()).collect();
        assert_eq!(bad, expected_bad, "{report:?}");
        assert!(report.issues.iter().all(|i| i.error.kind == ErrorKind::Corrupt));
        let dest = tmp.path().join(format!("out{block}"));
        let rep = extract_archive(&p, &extract_opts(&dest), &ctl()).unwrap();
        assert_eq!(rep.failed.len(), expected_bad.len());
        for (i, n) in ["a", "b", "c", "d", "e"].iter().enumerate() {
            let f = dest.join(format!("{n}.txt"));
            if expected_bad.contains(&format!("{n}.txt").as_str()) {
                assert!(!f.exists(), "{n} must not be left behind");
            } else {
                assert_eq!(fs::read(&f).unwrap(), text(i, 70000));
            }
        }
        let leftovers =
            fs::read_dir(&dest).unwrap().filter_map(|e| e.ok()).filter(|e| e.file_name().to_string_lossy().starts_with(".tmp")).count();
        assert_eq!(leftovers, 0);
    }
}
#[test]
fn every_region_of_the_archive_is_protected() {
    let tmp = tempfile::tempdir().unwrap();
    let src = five_files(tmp.path());
    let a = make(tmp.path(), &src, "p.tzip", |_| {});
    let bytes = fs::read(&a).unwrap();
    let index = footer_index_offset(&bytes);
    let index_len = u64::from_le_bytes(bytes[bytes.len() - 88..bytes.len() - 80].try_into().unwrap()) as usize;
    let outcome = |p: &Path| match test_archive(p, None, &SafetyLimits::default(), &ctl()) {
        Ok(r) => Ok(r.is_ok()),
        Err(e) => Err(e.kind()),
    };
    assert_eq!(outcome(&a), Ok(true));

    // Header fields, magic, key check, header hash.
    for at in [0usize, 9, 10, 12, 14, 20, 40, 70, 100] {
        let p = tmp.path().join(format!("h{at}.tzip"));
        fs::write(&p, &bytes).unwrap();
        flip(&p, at);
        assert!(!matches!(outcome(&p), Ok(true)), "header byte {at}");
    }
    // Block header sync marker, payload, and last block.
    for at in [108usize, 108 + 9, 108 + 40, index - 5] {
        let p = tmp.path().join(format!("b{at}.tzip"));
        fs::write(&p, &bytes).unwrap();
        flip(&p, at);
        assert!(!matches!(outcome(&p), Ok(true)), "data byte {at}");
    }
    // One damaged index copy is repaired from the other; both damaged is fatal.
    let p = tmp.path().join("i1.tzip");
    fs::write(&p, &bytes).unwrap();
    flip(&p, index + 3);
    assert_eq!(outcome(&p), Ok(true));
    flip(&p, index + index_len + 3);
    assert_eq!(outcome(&p), Err(ErrorKind::Corrupt));
    // Footer fields and truncation.
    for at in [bytes.len() - 96, bytes.len() - 60, bytes.len() - 20, bytes.len() - 1] {
        let p = tmp.path().join(format!("f{at}.tzip"));
        fs::write(&p, &bytes).unwrap();
        flip(&p, at);
        assert_eq!(outcome(&p), Err(ErrorKind::Corrupt), "footer byte {at}");
    }
    for cut in [1usize, 10, 96, 300, 5000] {
        let p = tmp.path().join(format!("t{cut}.tzip"));
        fs::write(&p, &bytes[..bytes.len() - cut]).unwrap();
        assert_eq!(outcome(&p), Err(ErrorKind::Corrupt), "cut {cut}");
    }
}

#[test]
fn random_single_byte_damage_is_never_silent() {
    let tmp = tempfile::tempdir().unwrap();
    let src = five_files(tmp.path());
    let a = make(tmp.path(), &src, "z.tzip", |_| {});
    let bytes = fs::read(&a).unwrap();
    let index = footer_index_offset(&bytes);
    let index_len = u64::from_le_bytes(bytes[bytes.len() - 88..bytes.len() - 80].try_into().unwrap()) as usize;
    let rnd = noise(120, 11);
    let p = tmp.path().join("x.tzip");
    for r in rnd.chunks(2) {
        // Damage in the two redundant index copies is repaired by design (both is covered elsewhere).
        let at = ((r[0] as usize) << 8 | r[1] as usize) * 7919 % bytes.len();
        let in_index_copies = at >= index && at < index + 2 * index_len;
        if in_index_copies {
            continue;
        }
        fs::write(&p, &bytes).unwrap();
        flip(&p, at);
        let ok = matches!(test_archive(&p, None, &SafetyLimits::default(), &ctl()), Ok(r) if r.is_ok());
        assert!(!ok, "damage at byte {at} of {} went unnoticed", bytes.len());
    }
}

#[test]
fn encrypted_roundtrip_and_password_errors() {
    let tmp = tempfile::tempdir().unwrap();
    let src = five_files(tmp.path());
    let secret = Secret::new("correct horse battery staple");
    let a = make(tmp.path(), &src, "e.tzip", |o| o.password = Some(secret.clone()));
    let raw = fs::read(&a).unwrap();
    assert!(!raw.windows(5).any(|w| w == b"a.txt"), "names must not be readable");
    assert!(!raw.windows(24).any(|w| w == &text(0, 70000)[..24]), "content must not be readable");

    assert_eq!(list_archive(&a, None, &SafetyLimits::default(), &ctl()).unwrap_err().kind(), ErrorKind::PasswordRequired);
    let wrong = Secret::new("wrong");
    assert_eq!(list_archive(&a, Some(&wrong), &SafetyLimits::default(), &ctl()).unwrap_err().kind(), ErrorKind::InvalidPassword);
    assert_eq!(test_archive(&a, Some(&wrong), &SafetyLimits::default(), &ctl()).unwrap_err().kind(), ErrorKind::InvalidPassword);
    let dest = tmp.path().join("out");
    assert_eq!(extract_archive(&a, &extract_opts(&dest), &ctl()).unwrap_err().kind(), ErrorKind::PasswordRequired);

    let l = list_archive(&a, Some(&secret), &SafetyLimits::default(), &ctl()).unwrap();
    assert!(l.encrypted && l.file_count == 5);
    assert!(test_archive(&a, Some(&secret), &SafetyLimits::default(), &ctl()).unwrap().is_ok());
    let mut eo = extract_opts(&dest);
    eo.password = Some(secret.clone());
    assert!(extract_archive(&a, &eo, &ctl()).unwrap().failed.is_empty());
    assert_eq!(tree_map(&src), tree_map(&dest));
}

#[test]
fn encrypted_archives_detect_tampering_and_reordering() {
    let tmp = tempfile::tempdir().unwrap();
    let src = five_files(tmp.path());
    let secret = Secret::new("pw");
    let a = make(tmp.path(), &src, "t.tzip", |o| o.password = Some(secret.clone()));
    let bytes = fs::read(&a).unwrap();
    let check = |p: &Path| test_archive(p, Some(&secret), &SafetyLimits::default(), &ctl());

    let p = tmp.path().join("flip.tzip");
    fs::write(&p, &bytes).unwrap();
    flip(&p, 108 + 32 + 100);
    assert!(!check(&p).unwrap().is_ok());

    // Swap two whole blocks (same sizes): authentication must fail because the block number is bound to each block.
    let block = 32 + (u32::from_le_bytes(bytes[108 + 12..108 + 16].try_into().unwrap()) as usize);
    let first_len = block;
    let second_start = 108 + first_len;
    let second_len = 32 + u32::from_le_bytes(bytes[second_start + 12..second_start + 16].try_into().unwrap()) as usize;
    if first_len == second_len {
        let mut sw = bytes.clone();
        sw[108..108 + first_len].copy_from_slice(&bytes[second_start..second_start + second_len]);
        sw[second_start..second_start + second_len].copy_from_slice(&bytes[108..108 + first_len]);
        let p = tmp.path().join("swap.tzip");
        fs::write(&p, &sw).unwrap();
        assert!(!check(&p).unwrap().is_ok());
    }
    // Truncating the encrypted index region is detected.
    let p = tmp.path().join("cut.tzip");
    fs::write(&p, &bytes[..bytes.len() - 7]).unwrap();
    assert_eq!(check(&p).unwrap_err().kind(), ErrorKind::Corrupt);
}

#[test]
fn passwords_are_rejected_for_formats_without_encryption() {
    let tmp = tempfile::tempdir().unwrap();
    let src = five_files(tmp.path());
    let mut o = create_opts(ArchiveFormat::TarZst, &tmp.path().join("x.tar.zst"), vec![src]);
    o.password = Some(Secret::new("x"));
    assert_eq!(create_archive(&o, &ctl()).unwrap_err().kind(), ErrorKind::Unsupported);
}

#[test]
fn cancelled_create_leaves_nothing_behind() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("s");
    write(&src.join("big.bin"), &noise(48_000_000, 1));
    let out = tmp.path().join("c.tzip");
    let mut o = create_opts(ArchiveFormat::Tzip, &out, vec![src]);
    o.block_size = BS;
    o.threads = 4;
    let token = CancellationToken::new();
    let t2 = token.clone();
    let c = ctl().with_cancel(token).with_progress_interval(Duration::ZERO).with_progress(move |p| {
        if p.bytes_done > 1_000_000 {
            t2.cancel();
        }
    });
    assert!(create_archive(&o, &c).unwrap_err().is_cancelled());
    assert!(!out.exists());
    let names: Vec<_> = fs::read_dir(tmp.path()).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert!(names.iter().all(|n| n == "s"), "{names:?}");
}

#[test]
fn cancelled_extract_stops_the_pipeline() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("s");
    write(&src.join("big.bin"), &noise(4_000_000, 2));
    let a = tmp.path().join("c.tzip");
    let mut o = create_opts(ArchiveFormat::Tzip, &a, vec![src]);
    o.block_size = BS;
    create_archive(&o, &ctl()).unwrap();
    let token = CancellationToken::new();
    token.cancel();
    let dest = tmp.path().join("out");
    let c = ctl().with_cancel(token.clone());
    assert!(extract_archive(&a, &extract_opts(&dest), &c).unwrap_err().is_cancelled());
    assert!(!dest.join("big.bin").exists());
    assert!(test_archive(&a, None, &SafetyLimits::default(), &c).unwrap_err().is_cancelled());
    let c = ctl().with_cancel(token);
    assert!(list_archive(&a, None, &SafetyLimits::default(), &c).unwrap_err().is_cancelled());
}
#[test]
fn progress_is_monotonic_and_reports_verification() {
    use archive_core::Phase;
    let tmp = tempfile::tempdir().unwrap();
    let src = five_files(tmp.path());
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let s2 = seen.clone();
    let c = ctl().with_progress(move |p| s2.lock().unwrap().push((p.phase, p.bytes_done)));
    let mut o = create_opts(ArchiveFormat::Tzip, &tmp.path().join("m.tzip"), vec![src]);
    o.block_size = BS;
    create_archive(&o, &c).unwrap();
    let v = seen.lock().unwrap();
    let running: Vec<u64> = v.iter().filter(|e| e.0 == Phase::Running).map(|e| e.1).collect();
    assert!(running.windows(2).all(|w| w[0] <= w[1]));
    assert_eq!(v.last().unwrap().1, 350_000);
    assert!(v.iter().any(|e| e.0 == Phase::Verifying), "verification must report progress: {v:?}");
    assert_eq!(v.iter().filter(|e| e.0 == Phase::Finished).count(), 1);
    assert_eq!(v.last().unwrap().0, Phase::Finished);
}
// ----- hand-made archives: an independent implementation of the documented layout -----

fn h16(d: &[u8]) -> [u8; 16] {
    blake3::hash(d).as_bytes()[..16].try_into().unwrap()
}

enum Kind {
    File,
    Dir,
}

/// Builds an unencrypted, uncompressed TZIP with 64 KiB blocks following docs/TZIP.md.
fn raw_tzip(entries: &[(&str, Kind, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut prefix = vec![0u8; 60];
    prefix[..8].copy_from_slice(&[0x89, b'T', b'Z', b'I', b'P', 0x0D, 0x0A, 0x1A]);
    prefix[8] = 1;
    prefix[12] = 0;
    prefix[14] = 16;
    out.extend_from_slice(&prefix);
    out.extend_from_slice(&[0u8; 32]);
    let hh = h16(&out);
    out.extend_from_slice(&hh);
    let data: Vec<u8> = entries.iter().flat_map(|(_, _, d)| d.iter().copied()).collect();
    let mut blocks = Vec::new();
    for chunk in data.chunks(65536) {
        blocks.push((out.len() as u64, chunk.len() as u32));
        out.extend_from_slice(b"TBK\x01");
        out.extend_from_slice(&[1, 0, 0, 0]);
        out.extend_from_slice(&(chunk.len() as u32).to_le_bytes());
        out.extend_from_slice(&(chunk.len() as u32).to_le_bytes());
        out.extend_from_slice(&h16(chunk));
        out.extend_from_slice(chunk);
    }
    let mut idx = Vec::new();
    idx.extend_from_slice(&(entries.len() as u64).to_le_bytes());
    idx.extend_from_slice(&(blocks.len() as u64).to_le_bytes());
    let mut off = 0u64;
    for (name, kind, d) in entries {
        idx.push(matches!(kind, Kind::Dir) as u8);
        idx.extend_from_slice(&(name.len() as u32).to_le_bytes());
        idx.extend_from_slice(name.as_bytes());
        idx.extend_from_slice(&(d.len() as u64).to_le_bytes());
        idx.extend_from_slice(&i64::MIN.to_le_bytes());
        idx.extend_from_slice(&u32::MAX.to_le_bytes());
        idx.extend_from_slice(&off.to_le_bytes());
        idx.extend_from_slice(blake3::hash(d).as_bytes());
        off += d.len() as u64;
    }
    for (o, l) in &blocks {
        idx.extend_from_slice(&o.to_le_bytes());
        idx.extend_from_slice(&l.to_le_bytes());
        idx.extend_from_slice(&l.to_le_bytes());
    }
    let index_offset = out.len() as u64;
    out.extend_from_slice(&idx);
    out.extend_from_slice(&idx);
    let mut f = Vec::new();
    f.extend_from_slice(&index_offset.to_le_bytes());
    f.extend_from_slice(&(idx.len() as u64).to_le_bytes());
    f.extend_from_slice(&(index_offset + idx.len() as u64).to_le_bytes());
    f.extend_from_slice(&(idx.len() as u64).to_le_bytes());
    f.extend_from_slice(&h16(&idx));
    f.extend_from_slice(&off.to_le_bytes());
    f.extend_from_slice(&(blocks.len() as u64).to_le_bytes());
    f.extend_from_slice(&(entries.len() as u64).to_le_bytes());
    let fh = h16(&f);
    f.extend_from_slice(&fh);
    f.extend_from_slice(b"TZIPEND\0");
    out.extend_from_slice(&f);
    out
}

#[test]
fn hand_made_archive_follows_the_documented_layout() {
    let tmp = tempfile::tempdir().unwrap();
    let big = noise(150_000, 4);
    let bytes = raw_tzip(&[
        ("docs", Kind::Dir, b""),
        ("docs/a.txt", Kind::File, b"hello"),
        ("b.bin", Kind::File, &big),
        ("empty", Kind::File, b""),
    ]);
    let a = tmp.path().join("hand.tzip");
    fs::write(&a, bytes).unwrap();
    assert_eq!(detect_format(&a).unwrap(), ArchiveFormat::Tzip);
    let l = list_archive(&a, None, &SafetyLimits::default(), &ctl()).unwrap();
    assert_eq!((l.file_count, l.dir_count, l.total_size), (3, 1, 150_005));
    let dest = tmp.path().join("out");
    let rep = extract_archive(&a, &extract_opts(&dest), &ctl()).unwrap();
    assert!(rep.failed.is_empty(), "{rep:?}");
    assert_eq!(fs::read(dest.join("docs/a.txt")).unwrap(), b"hello");
    assert_eq!(fs::read(dest.join("b.bin")).unwrap(), big);
    assert_eq!(fs::read(dest.join("empty")).unwrap(), b"");
}

#[test]
fn malicious_paths_in_the_index_are_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let a = tmp.path().join("evil.tzip");
    fs::write(&a, raw_tzip(&[("../escape.txt", Kind::File, b"x"), ("/abs.txt", Kind::File, b"y"), ("ok.txt", Kind::File, b"fine")]))
        .unwrap();
    let dest = tmp.path().join("out");
    let rep = extract_archive(&a, &extract_opts(&dest), &ctl()).unwrap();
    assert_eq!(rep.failed.len(), 2);
    assert!(rep.failed.iter().all(|f| f.error.kind == ErrorKind::UnsafePath));
    assert_eq!(fs::read(dest.join("ok.txt")).unwrap(), b"fine");
    assert!(!tmp.path().join("escape.txt").exists());
    let l = list_archive(&a, None, &SafetyLimits::default(), &ctl()).unwrap();
    assert_eq!(l.unsafe_entry_count, 2);
}

#[test]
fn inconsistent_indexes_are_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    let good = raw_tzip(&[("a", Kind::File, b"hello"), ("b", Kind::File, b"world")]);
    let try_open = |name: &str, bytes: Vec<u8>| {
        let p = tmp.path().join(name);
        fs::write(&p, bytes).unwrap();
        list_archive(&p, None, &SafetyLimits::default(), &ctl())
    };
    assert!(try_open("good.tzip", good.clone()).is_ok());
    // Claim a gigantic entry count: the index is too small to hold it.
    let n = good.len();
    let index_offset = footer_index_offset(&good);
    let mut bad = good.clone();
    bad[index_offset..index_offset + 8].copy_from_slice(&u64::MAX.to_le_bytes());
    // Both copies and the hashes have to be consistent for the parser to get that far, so rebuild them.
    let idx_len = (n - 96 - index_offset) / 2;
    let copy = bad[index_offset..index_offset + idx_len].to_vec();
    bad[index_offset + idx_len..index_offset + 2 * idx_len].copy_from_slice(&copy);
    let hash = h16(&copy);
    bad[n - 96 + 32..n - 96 + 48].copy_from_slice(&hash);
    let fh = h16(&bad[n - 96..n - 96 + 72]);
    bad[n - 96 + 72..n - 96 + 88].copy_from_slice(&fh);
    assert_eq!(try_open("huge.tzip", bad).unwrap_err().kind(), ErrorKind::Corrupt);
    assert_eq!(try_open("short.tzip", good[..50].to_vec()).unwrap_err().kind(), ErrorKind::Corrupt);
}
