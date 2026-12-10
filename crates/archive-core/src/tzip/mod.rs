//! The TZIP container: independent blocks compressed (and optionally encrypted) in parallel.

mod crypto;
pub(crate) mod reader;
mod spec;
pub(crate) mod writer;

pub(crate) use reader::{Pipeline, TzipArchive};
pub(crate) use spec::{block_log2_for, MAGIC};
pub(crate) use writer::{write_tzip, WriteParams};

pub(crate) const DEFAULT_BLOCK_LOG2: u8 = 22;
pub(crate) const MAXIMUM_LEVEL_BLOCK_LOG2: u8 = 23;
