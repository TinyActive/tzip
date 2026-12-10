//! Multi-volume archives.
//!
//! Two layouts are understood, both for reading and for writing:
//!
//! * **numbered** (`name.ext.001`, `.002`, ...): the archive cut into pieces at arbitrary byte positions, as made by 7-Zip (`-v`),
//!   WinRAR (split), HJSplit or `split`; concatenating the pieces gives the original archive. Works for every format.
//! * **ZIP spanned** (`name.z01`, `name.z02`, ..., `name.zip`): the split ZIP of APPNOTE 8.5 as made by WinZip, with disk numbers in the
//!   central directory. ZIP only.
//!
//! Readers never trust the headers of the pieces: every disk number and offset is checked against the real file sizes.

mod naming;
mod reader;
mod split;
mod zipspan;

pub(crate) use naming::{first_existing, is_part_of_output, logical_path, resolve, MIN_VOLUME_SIZE};
pub(crate) use reader::MultiReader;
pub(crate) use split::commit_volumes;

use crate::error::{ArchiveError, Result};
use crate::format::ArchiveFormat;
use crate::options::VolumeStyle;
use std::path::{Path, PathBuf};

/// Opens an archive for reading. Given any volume of a multi-volume archive this reads the whole set as one stream.
pub(crate) fn open_input(path: &Path) -> Result<MultiReader> {
    match resolve(path)? {
        Some(set) => match set.kind {
            naming::SetKind::Numbered => MultiReader::from_files(set.paths),
            naming::SetKind::ZipSpan => zipspan::open(set.paths),
        },
        None => MultiReader::from_files(vec![path.to_path_buf()]),
    }
}

/// The files an archive is stored in and their total size (one file unless the archive is multi-volume).
pub(crate) fn volume_info(path: &Path) -> Result<(Vec<PathBuf>, u64)> {
    let r = open_input(path)?;
    Ok((r.physical().to_vec(), r.physical_len()))
}

/// Checks the volume settings of a create request.
pub(crate) fn validate(format: ArchiveFormat, style: VolumeStyle, size: u64) -> Result<()> {
    if size < MIN_VOLUME_SIZE {
        return Err(ArchiveError::InvalidInput(format!("the volume size must be at least {MIN_VOLUME_SIZE} bytes (64 KiB)")));
    }
    if style == VolumeStyle::ZipSpan && format != ArchiveFormat::Zip {
        return Err(ArchiveError::Unsupported(format!(
            "the .z01 volume style only exists for ZIP archives, not {format} (use numbered volumes)"
        )));
    }
    Ok(())
}
