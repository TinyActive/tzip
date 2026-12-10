#![allow(dead_code)]

use archive_core::{ArchiveFormat, CompressionLevel, Control, CreateOptions, ExtractOptions, OverwritePolicy};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub const MULTI_FORMATS: [ArchiveFormat; 7] = [
    ArchiveFormat::Zip,
    ArchiveFormat::Tzip,
    ArchiveFormat::Tar,
    ArchiveFormat::TarGz,
    ArchiveFormat::TarBz2,
    ArchiveFormat::TarXz,
    ArchiveFormat::TarZst,
];

pub const STREAM_FORMATS: [ArchiveFormat; 4] = [ArchiveFormat::Gz, ArchiveFormat::Bz2, ArchiveFormat::Xz, ArchiveFormat::Zst];

/// Deterministic pseudo-random bytes (not compressible).
pub fn noise(len: usize, seed: u64) -> Vec<u8> {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 24) as u8
        })
        .collect()
}

pub fn write(path: &Path, data: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, data).unwrap();
}

/// Builds a representative source tree under `root` and returns it.
pub fn make_tree(root: &Path) -> PathBuf {
    let src = root.join("src tree");
    write(&src.join("hello.txt"), b"hello world\n");
    write(&src.join("empty.bin"), b"");
    write(&src.join("big.bin"), &noise(3 * 1024 * 1024 + 123, 7));
    write(&src.join("zeros.dat"), &vec![0u8; 1_500_000]);
    write(&src.join("tiếng Việt").join("Tệp đẹp - ảnh (1).txt"), "Xin chào, thế giới! 你好 🌏".as_bytes());
    write(&src.join("a").join("same.txt"), b"in a");
    write(&src.join("b").join("same.txt"), b"in b");
    write(&src.join("deep").join("er").join("and").join("deeper").join("f.txt"), b"deep");
    write(&src.join("name with spaces & (symbols) [x]+=.txt"), b"symbols");
    write(
        &src.join("long-directory-name-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
            .join("long-directory-name-bbbbbbbbbbbbbbbbbbbbbbbbbbbbbb")
            .join("long-file-name-cccccccccccccccccccccccccccccccccc.txt"),
        b"long path",
    );
    fs::create_dir_all(src.join("empty dir")).unwrap();
    src
}

pub fn tree_map(root: &Path) -> BTreeMap<String, Option<Vec<u8>>> {
    let mut map = BTreeMap::new();
    fn walk(base: &Path, dir: &Path, map: &mut BTreeMap<String, Option<Vec<u8>>>) {
        for e in fs::read_dir(dir).unwrap() {
            let e = e.unwrap();
            let p = e.path();
            let rel = p.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
            if e.file_type().unwrap().is_dir() {
                map.insert(rel, None);
                walk(base, &p, map);
            } else {
                map.insert(rel, Some(fs::read(&p).unwrap()));
            }
        }
    }
    walk(root, root, &mut map);
    map
}

pub fn create_opts(format: ArchiveFormat, output: &Path, sources: Vec<PathBuf>) -> CreateOptions {
    CreateOptions { format, output: output.to_path_buf(), sources, level: CompressionLevel::Fast, ..Default::default() }
}

pub fn extract_opts(dir: &Path) -> ExtractOptions {
    ExtractOptions { output_dir: dir.to_path_buf(), overwrite: OverwritePolicy::Skip, strict_windows_names: true, ..Default::default() }
}

pub fn ctl() -> Control {
    Control::default()
}

/// Raw TAR header with an arbitrary (possibly malicious) name, bypassing the tar crate's validation.
pub fn raw_tar_entry(out: &mut Vec<u8>, name: &str, kind: u8, link: Option<&str>, data: &[u8]) {
    let mut h = tar::Header::new_gnu();
    h.set_size(data.len() as u64);
    h.set_mode(0o644);
    h.set_mtime(1_700_000_000);
    h.set_entry_type(tar::EntryType::new(kind));
    {
        let old = h.as_old_mut();
        old.name = [0; 100];
        assert!(name.len() < 100);
        old.name[..name.len()].copy_from_slice(name.as_bytes());
        if let Some(l) = link {
            old.linkname[..l.len()].copy_from_slice(l.as_bytes());
        }
    }
    h.set_cksum();
    out.extend_from_slice(h.as_bytes());
    out.extend_from_slice(data);
    let pad = (512 - data.len() % 512) % 512;
    out.extend(std::iter::repeat_n(0, pad));
}

pub fn finish_tar(out: &mut Vec<u8>) {
    out.extend(std::iter::repeat_n(0, 1024));
}
