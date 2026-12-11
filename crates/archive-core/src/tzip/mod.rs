//! The TZIP container: independent blocks compressed (and optionally encrypted) in parallel.

mod crypto;
pub(crate) mod reader;
mod spec;
pub(crate) mod writer;

use crate::options::CompressionLevel;

pub(crate) use reader::{Pipeline, TzipArchive};
pub(crate) use spec::{block_log2_for, MAGIC};
pub(crate) use writer::{write_tzip, WriteParams};

pub(crate) const DEFAULT_BLOCK_LOG2: u8 = 22;
const MAXIMUM_LEVEL_MIN_BLOCK_LOG2: u8 = 23;
const STRONG_LEVEL_MAX_BLOCK_LOG2: u8 = 25;
/// Strong levels want at least this many blocks so that the cores stay busy and blocks stay independent.
const TARGET_BLOCKS: u64 = 8;
/// From this zstd level on, blocks are first probed with a fast compressor so incompressible data skips the slow one.
pub(crate) const PROBE_MIN_LEVEL: i32 = 7;
const LONG_RANGE_MIN_LEVEL: i32 = 7;
const LONG_RANGE_MIN_BLOCK_LOG2: u8 = 24;

/// Block size (log2) used when the caller does not choose one. It only depends on the level and the amount of
/// data, never on the machine, so the same input always produces the same archive.
pub(crate) fn auto_block_log2(level: CompressionLevel, total_bytes: u64) -> u8 {
    let (min, max) = match level {
        CompressionLevel::High => (DEFAULT_BLOCK_LOG2, STRONG_LEVEL_MAX_BLOCK_LOG2),
        CompressionLevel::Maximum => (MAXIMUM_LEVEL_MIN_BLOCK_LOG2, STRONG_LEVEL_MAX_BLOCK_LOG2),
        _ => return DEFAULT_BLOCK_LOG2,
    };
    let wanted = (total_bytes / TARGET_BLOCKS).max(1);
    ((wanted.ilog2() as u8).clamp(min, max)).min(spec::MAX_BLOCK_LOG2)
}

/// Whether zstd long distance matching pays off: only for strong levels with blocks big enough to hold distant repeats.
pub(crate) fn long_range(zstd_level: i32, block_log2: u8) -> bool {
    zstd_level >= LONG_RANGE_MIN_LEVEL && block_log2 >= LONG_RANGE_MIN_BLOCK_LOG2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_block_size_depends_only_on_level_and_data() {
        assert_eq!(auto_block_log2(CompressionLevel::Normal, 10 << 30), 22);
        assert_eq!(auto_block_log2(CompressionLevel::Fast, 0), 22);
        assert_eq!(auto_block_log2(CompressionLevel::High, 0), 22);
        assert_eq!(auto_block_log2(CompressionLevel::High, 20 << 20), 22);
        assert_eq!(auto_block_log2(CompressionLevel::High, 358 << 20), 25);
        assert_eq!(auto_block_log2(CompressionLevel::High, 100 << 20), 23);
        assert_eq!(auto_block_log2(CompressionLevel::Maximum, 1 << 20), 23);
        assert_eq!(auto_block_log2(CompressionLevel::Maximum, 64 << 30), 25);
    }

    #[test]
    fn long_range_matching_needs_strong_levels_and_large_blocks() {
        assert!(!long_range(3, 25));
        assert!(!long_range(10, 22));
        assert!(long_range(10, 24));
        assert!(long_range(19, 25));
    }
}
