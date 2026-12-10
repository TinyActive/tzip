use crate::error::{ArchiveError, Result};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArchiveFormat {
    Zip,
    Tzip,
    Tar,
    TarGz,
    TarBz2,
    TarXz,
    TarZst,
    Gz,
    Bz2,
    Xz,
    Zst,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Codec {
    None,
    Gzip,
    Bzip2,
    Xz,
    Zstd,
}

impl Codec {
    pub fn extension(self) -> &'static str {
        match self {
            Codec::None => "",
            Codec::Gzip => "gz",
            Codec::Bzip2 => "bz2",
            Codec::Xz => "xz",
            Codec::Zstd => "zst",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct FormatCapabilities {
    pub create: bool,
    pub extract: bool,
    pub multiple_files: bool,
    pub store_level: bool,
    pub password: bool,
    /// Compresses and decompresses with several threads by default.
    pub parallel: bool,
}

impl ArchiveFormat {
    pub const ALL: [ArchiveFormat; 11] =
        [Self::Zip, Self::Tzip, Self::Tar, Self::TarGz, Self::TarBz2, Self::TarXz, Self::TarZst, Self::Gz, Self::Bz2, Self::Xz, Self::Zst];

    pub fn name(self) -> &'static str {
        match self {
            Self::Zip => "zip",
            Self::Tzip => "tzip",
            Self::Tar => "tar",
            Self::TarGz => "tar.gz",
            Self::TarBz2 => "tar.bz2",
            Self::TarXz => "tar.xz",
            Self::TarZst => "tar.zst",
            Self::Gz => "gz",
            Self::Bz2 => "bz2",
            Self::Xz => "xz",
            Self::Zst => "zst",
        }
    }

    pub fn extension(self) -> &'static str {
        self.name()
    }

    pub fn codec(self) -> Codec {
        match self {
            Self::Zip | Self::Tzip | Self::Tar => Codec::None,
            Self::TarGz | Self::Gz => Codec::Gzip,
            Self::TarBz2 | Self::Bz2 => Codec::Bzip2,
            Self::TarXz | Self::Xz => Codec::Xz,
            Self::TarZst | Self::Zst => Codec::Zstd,
        }
    }

    pub fn is_tar(self) -> bool {
        matches!(self, Self::Tar | Self::TarGz | Self::TarBz2 | Self::TarXz | Self::TarZst)
    }

    pub fn is_single_stream(self) -> bool {
        matches!(self, Self::Gz | Self::Bz2 | Self::Xz | Self::Zst)
    }

    pub fn capabilities(self) -> FormatCapabilities {
        FormatCapabilities {
            create: true,
            extract: true,
            multiple_files: !self.is_single_stream(),
            store_level: matches!(self, Self::Zip | Self::Tzip | Self::Tar),
            password: matches!(self, Self::Zip | Self::Tzip),
            parallel: self == Self::Tzip,
        }
    }

    pub fn tar_with_codec(codec: Codec) -> Self {
        match codec {
            Codec::None => Self::Tar,
            Codec::Gzip => Self::TarGz,
            Codec::Bzip2 => Self::TarBz2,
            Codec::Xz => Self::TarXz,
            Codec::Zstd => Self::TarZst,
        }
    }

    pub fn from_extension_name(name: &str) -> Option<Self> {
        let lower = name.to_lowercase();
        let lower = lower.trim_start_matches('.');
        Some(match lower {
            "zip" => Self::Zip,
            "tzip" => Self::Tzip,
            "tar" => Self::Tar,
            "tar.gz" | "tgz" => Self::TarGz,
            "tar.bz2" | "tbz2" | "tbz" | "tb2" => Self::TarBz2,
            "tar.xz" | "txz" => Self::TarXz,
            "tar.zst" | "tzst" | "tar.zstd" => Self::TarZst,
            "gz" | "gzip" => Self::Gz,
            "bz2" | "bzip2" => Self::Bz2,
            "xz" => Self::Xz,
            "zst" | "zstd" => Self::Zst,
            _ => return None,
        })
    }

    pub fn from_path_extension(path: &Path) -> Option<Self> {
        let name = path.file_name()?.to_string_lossy().to_lowercase();
        for (suffix, f) in Self::extension_table() {
            if name.len() > suffix.len() && name.ends_with(suffix) {
                return Some(*f);
            }
        }
        None
    }

    fn extension_table() -> &'static [(&'static str, ArchiveFormat)] {
        &[
            (".tar.gz", Self::TarGz),
            (".tar.bz2", Self::TarBz2),
            (".tar.xz", Self::TarXz),
            (".tar.zst", Self::TarZst),
            (".tar.zstd", Self::TarZst),
            (".tgz", Self::TarGz),
            (".tbz2", Self::TarBz2),
            (".tbz", Self::TarBz2),
            (".txz", Self::TarXz),
            (".tzst", Self::TarZst),
            (".zip", Self::Zip),
            (".tzip", Self::Tzip),
            (".tar", Self::Tar),
            (".gz", Self::Gz),
            (".bz2", Self::Bz2),
            (".xz", Self::Xz),
            (".zst", Self::Zst),
        ]
    }

    pub fn strip_extension(self, file_name: &str) -> Option<String> {
        let lower = file_name.to_lowercase();
        let candidates: &[&str] = match self {
            Self::Zip => &[".zip"],
            Self::Tzip => &[".tzip"],
            Self::Tar => &[".tar"],
            Self::TarGz => &[".tar.gz", ".tgz"],
            Self::TarBz2 => &[".tar.bz2", ".tbz2", ".tbz"],
            Self::TarXz => &[".tar.xz", ".txz"],
            Self::TarZst => &[".tar.zst", ".tar.zstd", ".tzst"],
            Self::Gz => &[".gz"],
            Self::Bz2 => &[".bz2"],
            Self::Xz => &[".xz"],
            Self::Zst => &[".zst"],
        };
        candidates
            .iter()
            .find(|s| lower.len() > s.len() && lower.ends_with(**s))
            .map(|s| file_name[..file_name.len() - s.len()].to_string())
    }
}

impl std::fmt::Display for ArchiveFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for ArchiveFormat {
    type Err = ArchiveError;
    fn from_str(s: &str) -> Result<Self> {
        Self::from_extension_name(s).ok_or_else(|| {
            ArchiveError::InvalidInput(format!(
                "unknown format '{s}' (expected one of: {})",
                Self::ALL.iter().map(|f| f.name()).collect::<Vec<_>>().join(", ")
            ))
        })
    }
}

pub(crate) fn codec_from_magic(head: &[u8]) -> Option<Codec> {
    if head.starts_with(&[0x1f, 0x8b]) {
        Some(Codec::Gzip)
    } else if head.starts_with(b"BZh") && head.len() > 3 && (b'1'..=b'9').contains(&head[3]) {
        Some(Codec::Bzip2)
    } else if head.starts_with(&[0xfd, b'7', b'z', b'X', b'Z', 0x00]) {
        Some(Codec::Xz)
    } else if head.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        Some(Codec::Zstd)
    } else {
        None
    }
}

fn is_zip_magic(head: &[u8]) -> bool {
    head.starts_with(b"PK\x03\x04") || head.starts_with(b"PK\x05\x06") || head.starts_with(b"PK\x07\x08")
}

pub(crate) fn looks_like_tar(block: &[u8]) -> bool {
    if block.len() < 512 {
        return false;
    }
    if &block[257..262] == b"ustar" {
        return true;
    }
    // Pre-POSIX tar: verify the header checksum.
    let stored = std::str::from_utf8(&block[148..156])
        .ok()
        .map(|s| s.trim_matches(|c: char| c == '\0' || c == ' '))
        .and_then(|s| u32::from_str_radix(s, 8).ok());
    let Some(stored) = stored else { return false };
    let sum: u32 = block[..512].iter().enumerate().map(|(i, b)| if (148..156).contains(&i) { 32 } else { *b as u32 }).sum();
    sum == stored && block[0] != 0
}

/// Detects the format from file contents (magic numbers and, for compressed
/// streams, the first decompressed block), using the file name only as a hint.
pub fn detect_format(path: &Path) -> Result<ArchiveFormat> {
    let mut file = File::open(path).map_err(|e| ArchiveError::io(format!("cannot open {}", path.display()), e))?;
    let mut head = [0u8; 512];
    let n = read_up_to(&mut file, &mut head).map_err(|e| ArchiveError::io(format!("cannot read {}", path.display()), e))?;
    let head = &head[..n];
    let by_ext = ArchiveFormat::from_path_extension(path);
    if head.starts_with(&crate::tzip::MAGIC) {
        return Ok(ArchiveFormat::Tzip);
    }
    if is_zip_magic(head) {
        return Ok(ArchiveFormat::Zip);
    }
    if let Some(codec) = codec_from_magic(head) {
        let file = File::open(path).map_err(|e| ArchiveError::io(format!("cannot open {}", path.display()), e))?;
        let mut dec = crate::codec::decoder(codec, file)?;
        let mut block = [0u8; 512];
        let got = read_up_to(&mut dec, &mut block).unwrap_or(0);
        if looks_like_tar(&block[..got]) || by_ext.is_some_and(|f| f.is_tar() && f.codec() == codec) {
            return Ok(ArchiveFormat::tar_with_codec(codec));
        }
        return Ok(match codec {
            Codec::Gzip => ArchiveFormat::Gz,
            Codec::Bzip2 => ArchiveFormat::Bz2,
            Codec::Xz => ArchiveFormat::Xz,
            Codec::Zstd => ArchiveFormat::Zst,
            Codec::None => unreachable!(),
        });
    }
    if looks_like_tar(head) || (by_ext == Some(ArchiveFormat::Tar) && n >= 512) {
        return Ok(ArchiveFormat::Tar);
    }
    Err(ArchiveError::UnknownFormat(path.to_path_buf()))
}

pub(crate) fn read_up_to<R: Read + ?Sized>(r: &mut R, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut total = 0;
    while total < buf.len() {
        match r.read(&mut buf[total..]) {
            Ok(0) => break,
            Ok(n) => total += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(total)
}
