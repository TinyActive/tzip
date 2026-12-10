use crate::entry::ArchiveEntry;
use crate::error::ErrorInfo;
use crate::format::ArchiveFormat;
use serde::Serialize;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize)]
pub struct SkippedItem {
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct FailedItem {
    pub path: String,
    pub error: ErrorInfo,
}

#[derive(Debug, Clone, Serialize)]
pub struct ArchiveListing {
    pub format: ArchiveFormat,
    pub archive_size: u64,
    pub entries: Vec<ArchiveEntry>,
    pub file_count: u64,
    pub dir_count: u64,
    pub total_size: u64,
    pub total_compressed_size: Option<u64>,
    pub unsafe_entry_count: u64,
    pub encrypted: bool,
    /// Number of files the archive is stored in (1 unless it is a multi-volume archive).
    pub volume_count: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct CreateReport {
    pub format: ArchiveFormat,
    /// The archive file; for a multi-volume archive its first volume.
    pub output: PathBuf,
    /// Every file written (a single entry unless the archive was split into volumes).
    pub volumes: Vec<PathBuf>,
    pub files: u64,
    pub directories: u64,
    pub bytes_in: u64,
    pub bytes_out: u64,
    pub skipped: Vec<SkippedItem>,
    /// Non-fatal problems, such as a file that changed while it was being archived.
    pub warnings: Vec<String>,
    /// Worker threads used (1 for formats that compress sequentially).
    pub threads_used: usize,
    /// True when the finished archive was read back and checked before it was saved.
    pub verified: bool,
    pub duration_secs: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExtractReport {
    pub format: ArchiveFormat,
    pub output_dir: PathBuf,
    pub files: u64,
    pub directories: u64,
    pub bytes: u64,
    pub skipped: Vec<SkippedItem>,
    pub failed: Vec<FailedItem>,
    pub duration_secs: f64,
}

impl ExtractReport {
    pub fn is_clean(&self) -> bool {
        self.failed.is_empty()
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct TestReport {
    pub format: ArchiveFormat,
    pub files: u64,
    pub directories: u64,
    pub bytes: u64,
    pub issues: Vec<FailedItem>,
    pub unsafe_entries: Vec<SkippedItem>,
    pub duration_secs: f64,
}

impl TestReport {
    pub fn is_ok(&self) -> bool {
        self.issues.is_empty()
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct StreamReport {
    pub format: ArchiveFormat,
    pub input: PathBuf,
    pub output: PathBuf,
    pub bytes_in: u64,
    pub bytes_out: u64,
    pub duration_secs: f64,
}
