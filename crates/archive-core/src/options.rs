use crate::error::{ArchiveError, Result};
use crate::format::{ArchiveFormat, Codec};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompressionLevel {
    Store,
    Fast,
    #[default]
    Normal,
    High,
    Maximum,
}

impl CompressionLevel {
    /// Maps the level to the native level scale of a codec. The numbers are
    /// not comparable between codecs (gzip/bzip2/xz: 1-9, zstd: 1-22).
    pub fn for_codec(self, codec: Codec) -> Result<i32> {
        let v = match (codec, self) {
            (Codec::None, _) => 0,
            (_, Self::Store) => {
                return Err(ArchiveError::Unsupported(format!(
                    "the 'store' level is not available for {} (only ZIP and TAR can store data uncompressed)",
                    codec.extension()
                )))
            }
            (Codec::Zstd, Self::Fast) => 1,
            (Codec::Zstd, Self::Normal) => 3,
            (Codec::Zstd, Self::High) => 12,
            (Codec::Zstd, Self::Maximum) => 19,
            (_, Self::Fast) => 1,
            (_, Self::Normal) => 6,
            (_, Self::High) => 8,
            (_, Self::Maximum) => 9,
        };
        Ok(v)
    }

    pub fn zip_level(self) -> Option<i64> {
        match self {
            Self::Store => None,
            Self::Fast => Some(1),
            Self::Normal => Some(6),
            Self::High => Some(8),
            Self::Maximum => Some(9),
        }
    }
}

impl std::str::FromStr for CompressionLevel {
    type Err = ArchiveError;
    fn from_str(s: &str) -> Result<Self> {
        match s.to_lowercase().as_str() {
            "store" | "none" => Ok(Self::Store),
            "fast" => Ok(Self::Fast),
            "normal" | "default" => Ok(Self::Normal),
            "high" => Ok(Self::High),
            "maximum" | "max" | "best" => Ok(Self::Maximum),
            _ => {
                Err(ArchiveError::InvalidInput(format!("unknown compression level '{s}' (expected store, fast, normal, high or maximum)")))
            }
        }
    }
}

/// A password that is never printed or serialized.
#[derive(Clone, Deserialize, PartialEq, Eq)]
#[serde(transparent)]
pub struct Secret(String);

impl Secret {
    pub fn new(s: impl Into<String>) -> Self {
        Self(s.into())
    }
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(***)")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverwritePolicy {
    #[default]
    Skip,
    Overwrite,
    Rename,
    Ask,
}

impl std::str::FromStr for OverwritePolicy {
    type Err = ArchiveError;
    fn from_str(s: &str) -> Result<Self> {
        match s.to_lowercase().as_str() {
            "skip" => Ok(Self::Skip),
            "overwrite" => Ok(Self::Overwrite),
            "rename" => Ok(Self::Rename),
            "ask" => Ok(Self::Ask),
            _ => Err(ArchiveError::InvalidInput(format!("unknown overwrite policy '{s}' (expected skip, overwrite, rename or ask)"))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnreadablePolicy {
    #[default]
    Skip,
    Fail,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct SafetyLimits {
    pub max_total_size: u64,
    pub max_entry_size: u64,
    pub max_entries: u64,
    pub max_depth: usize,
    /// Maximum allowed expansion ratio (uncompressed / compressed). `0` disables the check.
    pub max_ratio: u64,
    /// The ratio check only applies once this many bytes have been produced.
    pub ratio_min_bytes: u64,
}

const GIB: u64 = 1024 * 1024 * 1024;

impl Default for SafetyLimits {
    fn default() -> Self {
        Self {
            max_total_size: 128 * GIB,
            max_entry_size: 64 * GIB,
            max_entries: 500_000,
            max_depth: 128,
            max_ratio: 1000,
            ratio_min_bytes: 256 * 1024 * 1024,
        }
    }
}

impl SafetyLimits {
    pub fn unlimited() -> Self {
        Self {
            max_total_size: u64::MAX,
            max_entry_size: u64::MAX,
            max_entries: u64::MAX,
            max_depth: usize::MAX,
            max_ratio: 0,
            ratio_min_bytes: 0,
        }
    }
}

/// How the parts of a multi-volume archive are named.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VolumeStyle {
    /// `name.ext.001`, `name.ext.002`, ... (7-Zip, WinRAR split, HJSplit); works for every format.
    #[default]
    Numbered,
    /// `name.z01`, `name.z02`, ..., `name.zip` (WinZip / APPNOTE 8.5 spanned ZIP); ZIP only.
    ZipSpan,
}

impl std::str::FromStr for VolumeStyle {
    type Err = ArchiveError;
    fn from_str(s: &str) -> Result<Self> {
        match s.to_lowercase().as_str() {
            "numbered" | "001" | "split" => Ok(Self::Numbered),
            "zip" | "zip_span" | "zip-span" | "z01" => Ok(Self::ZipSpan),
            _ => Err(ArchiveError::InvalidInput(format!("unknown volume style '{s}' (expected numbered or zip)"))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CreateOptions {
    pub format: ArchiveFormat,
    pub output: PathBuf,
    pub sources: Vec<PathBuf>,
    pub level: CompressionLevel,
    /// When a source is a directory: `true` stores `dir/...`, `false` stores only its contents.
    pub include_root_dir: bool,
    pub overwrite: bool,
    #[serde(skip_serializing)]
    pub password: Option<Secret>,
    pub on_unreadable: UnreadablePolicy,
    /// Worker threads for formats that compress in parallel (TZIP). `0` picks automatically.
    pub threads: usize,
    /// Uncompressed block size in bytes for TZIP (a power of two between 64 KiB and 64 MiB). `0` picks from the level.
    pub block_size: u32,
    /// Re-read the finished archive and check it before it replaces the destination.
    /// `None` uses the format default: on for TZIP, off for the other formats.
    pub verify: Option<bool>,
    /// Split the archive into volumes of at most this many bytes (`None` writes a single file).
    pub volume_size: Option<u64>,
    pub volume_style: VolumeStyle,
}

impl Default for CreateOptions {
    fn default() -> Self {
        Self {
            format: ArchiveFormat::Zip,
            output: PathBuf::new(),
            sources: Vec::new(),
            level: CompressionLevel::Normal,
            include_root_dir: true,
            overwrite: false,
            password: None,
            on_unreadable: UnreadablePolicy::Skip,
            threads: 0,
            block_size: 0,
            verify: None,
            volume_size: None,
            volume_style: VolumeStyle::Numbered,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ExtractOptions {
    pub output_dir: PathBuf,
    /// Entry paths (files or directories) or glob patterns. Empty means everything.
    pub select: Vec<String>,
    /// Exact entry paths without any pattern matching (a folder includes its contents).
    pub select_exact: Vec<String>,
    pub overwrite: OverwritePolicy,
    pub limits: SafetyLimits,
    pub restore_timestamps: bool,
    pub restore_permissions: bool,
    #[serde(skip_serializing)]
    pub password: Option<Secret>,
    /// Reject names that are invalid on Windows (reserved device names, `:` and so on).
    pub strict_windows_names: bool,
    /// Worker threads for formats that decompress in parallel (TZIP). `0` picks automatically.
    pub threads: usize,
}

impl Default for ExtractOptions {
    fn default() -> Self {
        Self {
            output_dir: PathBuf::new(),
            select: Vec::new(),
            select_exact: Vec::new(),
            overwrite: OverwritePolicy::Skip,
            limits: SafetyLimits::default(),
            restore_timestamps: true,
            restore_permissions: false,
            password: None,
            strict_windows_names: cfg!(windows),
            threads: 0,
        }
    }
}
