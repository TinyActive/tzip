//! Deterministic mutation testing: damaged and hostile archives must never panic, hang, or write outside the
//! destination. Complements the `fuzz`-style review in docs/SECURITY.md.

mod common;

use archive_core::*;
use common::*;
use std::fs;
use std::path::Path;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

fn mutate(rng: &mut Rng, original: &[u8]) -> Vec<u8> {
    let mut d = original.to_vec();
    for _ in 0..1 + rng.below(4) {
        if d.is_empty() {
            break;
        }
        let n = d.len();
        let hot = |rng: &mut Rng| if rng.below(2) == 0 { rng.below(n.min(160)) } else { n - 1 - rng.below(n.min(240)) };
        match rng.below(7) {
            0 => {
                let i = hot(rng);
                d[i] ^= 1 << rng.below(8);
            }
            1 => {
                let i = hot(rng);
                d[i] = [0x00, 0xff, 0x7f, 0x80][rng.below(4)];
            }
            2 => d.truncate(rng.below(n)),
            3 => {
                let (a, len) = (rng.below(n), 1 + rng.below(64));
                let chunk: Vec<u8> = d[a..(a + len).min(n)].to_vec();
                let at = rng.below(n);
                d.splice(at..at, chunk);
            }
            4 => {
                let at = rng.below(n);
                d.splice(at..at, (0..1 + rng.below(32)).map(|_| rng.next() as u8));
            }
            5 => {
                let i = hot(rng);
                for k in 0..8.min(n - i) {
                    d[i + k] = 0xff;
                }
            }
            _ => {
                let a = rng.below(n);
                let b = (a + 1 + rng.below(128)).min(n);
                d.drain(a..b);
            }
        }
    }
    d
}

fn limits() -> SafetyLimits {
    SafetyLimits { max_total_size: 256 << 20, max_entry_size: 128 << 20, max_entries: 10_000, ..SafetyLimits::default() }
}

fn exercise(archive: &Path, work: &Path, i: usize, password: Option<&Secret>) {
    let c = ctl();
    let _ = detect_format(archive);
    let _ = list_archive(archive, password, &limits(), &c);
    let _ = test_archive(archive, password, &limits(), &c);
    let dest = work.join(format!("d{i}"));
    let mut eo = extract_opts(&dest);
    eo.limits = limits();
    eo.password = password.cloned();
    eo.overwrite = OverwritePolicy::Rename;
    let _ = extract_archive(archive, &eo, &c);
}

fn assert_contained(work: &Path, fixed: &[&str]) {
    for e in fs::read_dir(work).unwrap() {
        let name = e.unwrap().file_name().to_string_lossy().into_owned();
        assert!(name.starts_with('d') || fixed.contains(&name.as_str()), "unexpected entry next to the destinations: {name}");
    }
}

fn run(format: ArchiveFormat, password: Option<&str>, iterations: usize, seed: u64) {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    write(&src.join("hello.txt"), b"hello world\n");
    write(&src.join("noise.bin"), &noise(40_000, 3));
    write(&src.join("zeros.dat"), &vec![0u8; 60_000]);
    write(&src.join("sub").join("tệp.txt"), "Xin chào".as_bytes());
    fs::create_dir_all(src.join("empty")).unwrap();
    let good = tmp.path().join(format!("good.{}", format.extension()));
    let mut o = create_opts(format, &good, vec![src]);
    o.password = password.map(Secret::new);
    create_archive(&o, &ctl()).unwrap();
    let original = fs::read(&good).unwrap();
    let secret = password.map(Secret::new);
    let work = tmp.path().join("work");
    fs::create_dir_all(&work).unwrap();
    let bad = work.join(format!("bad.{}", format.extension()));
    let mut rng = Rng(seed);
    for i in 0..iterations {
        fs::write(&bad, mutate(&mut rng, &original)).unwrap();
        exercise(&bad, &work, i, secret.as_ref());
    }
    assert_contained(&work, &[bad.file_name().unwrap().to_str().unwrap()]);
    assert!(!tmp.path().join("evil.txt").exists());
}

#[test]
fn damaged_zip_never_panics_or_escapes() {
    run(ArchiveFormat::Zip, None, 300, 0x1234_5678_9abc_def1);
}

#[test]
fn damaged_encrypted_zip_never_panics_or_escapes() {
    run(ArchiveFormat::Zip, Some("pw"), 120, 0x0fed_cba9_8765_4321);
}

#[test]
fn damaged_tzip_never_panics_or_escapes() {
    run(ArchiveFormat::Tzip, None, 300, 0x9e37_79b9_7f4a_7c15);
}

#[test]
fn damaged_encrypted_tzip_never_panics_or_escapes() {
    run(ArchiveFormat::Tzip, Some("pw"), 25, 0xdead_beef_cafe_f00d);
}

#[test]
fn damaged_tar_family_never_panics_or_escapes() {
    for (n, f) in [ArchiveFormat::Tar, ArchiveFormat::TarGz, ArchiveFormat::TarBz2, ArchiveFormat::TarXz, ArchiveFormat::TarZst]
        .into_iter()
        .enumerate()
    {
        run(f, None, 80, 0x1357_9bdf_0246_8ace ^ n as u64);
    }
}
