mod common;

use archive_core::{create_archive, extract_archive, test_archive, ArchiveFormat, SafetyLimits};
use common::*;
use std::fs;

/// Every checksummed format must notice a damaged byte in the middle of the data.
#[test]
fn damaged_data_is_detected_by_test_and_extract() {
    let formats =
        [ArchiveFormat::Zip, ArchiveFormat::Tzip, ArchiveFormat::TarGz, ArchiveFormat::TarBz2, ArchiveFormat::TarXz, ArchiveFormat::TarZst];
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("s");
    write(&src.join("noise.bin"), &noise(1_000_000, 9));
    for format in formats {
        let a = tmp.path().join(format!("x.{}", format.extension()));
        let mut o = create_opts(format, &a, vec![src.clone()]);
        o.include_root_dir = false;
        create_archive(&o, &ctl()).unwrap();
        assert!(test_archive(&a, None, &SafetyLimits::default(), &ctl()).unwrap().is_ok(), "{format} must verify when intact");
        let mut bytes = fs::read(&a).unwrap();
        let mid = bytes.len() / 2;
        bytes[mid] ^= 0x01;
        fs::write(&a, &bytes).unwrap();
        let clean = matches!(test_archive(&a, None, &SafetyLimits::default(), &ctl()), Ok(r) if r.is_ok());
        assert!(!clean, "{format}: test did not notice the damage");
        let dest = tmp.path().join(format!("out-{format}"));
        let ok = matches!(extract_archive(&a, &extract_opts(&dest), &ctl()), Ok(r) if r.failed.is_empty());
        assert!(!ok, "{format}: extract reported success for damaged data");
    }
}

/// A source file that grows or shrinks between the scan and the read must never produce a damaged archive.
#[test]
fn files_changing_while_archiving_do_not_corrupt_the_archive() {
    use archive_core::Phase;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    let formats = [ArchiveFormat::Zip, ArchiveFormat::Tzip, ArchiveFormat::Tar, ArchiveFormat::TarGz, ArchiveFormat::TarZst];
    for (change, name) in [(&b"-appended-"[..], "grow"), (&b""[..], "shrink")] {
        for format in formats {
            let tmp = tempfile::tempdir().unwrap();
            let src = tmp.path().join("s");
            let victim = src.join("a.txt");
            write(&victim, &vec![b'x'; 100_000]);
            write(&src.join("b.txt"), b"neighbour");
            let (v2, done) = (victim.clone(), Arc::new(AtomicBool::new(false)));
            let payload = if change.is_empty() { vec![b'y'; 10] } else { [vec![b'x'; 100_000], change.to_vec()].concat() };
            let c = ctl().with_progress(move |p| {
                if p.phase == Phase::Running && !done.swap(true, Ordering::SeqCst) {
                    fs::write(&v2, &payload).unwrap();
                }
            });
            let a = tmp.path().join(format!("x.{}", format.extension()));
            let mut o = create_opts(format, &a, vec![src.clone()]);
            o.include_root_dir = false;
            match create_archive(&o, &c) {
                Err(_) => assert!(!a.exists(), "{format}/{name}: a failed create must not leave an archive"),
                Ok(_) => {
                    let report =
                        test_archive(&a, None, &SafetyLimits::default(), &ctl()).unwrap_or_else(|e| panic!("{format}/{name}: {e}"));
                    assert!(report.is_ok(), "{format}/{name}: archive is damaged: {report:?}");
                    let dest = tmp.path().join("out");
                    let rep = extract_archive(&a, &extract_opts(&dest), &ctl()).unwrap_or_else(|e| panic!("{format}/{name}: {e}"));
                    assert!(rep.failed.is_empty(), "{format}/{name}: {rep:?}");
                    assert_eq!(fs::read(dest.join("b.txt")).unwrap(), b"neighbour");
                }
            }
        }
    }
}
