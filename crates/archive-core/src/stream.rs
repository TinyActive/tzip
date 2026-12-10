//! Single-stream formats: gz, bz2, xz, zst.

use crate::codec::{decoder, Encoder};
use crate::control::{Control, CountingReader, InputProgress, Operation, Tracker};
use crate::create::{commit_output, finish_file, prepare_output};
use crate::error::{ArchiveError, Result};
use crate::format::{codec_from_magic, read_up_to, ArchiveFormat, Codec};
use crate::fsutil::same_path;
use crate::options::{CompressionLevel, SafetyLimits};
use crate::report::StreamReport;
use std::fs::{self, File};
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::Instant;

pub fn default_compress_output(input: &Path, format: ArchiveFormat) -> PathBuf {
    let mut name = input.as_os_str().to_os_string();
    name.push(format!(".{}", format.extension()));
    PathBuf::from(name)
}

pub fn default_decompress_output(input: &Path) -> PathBuf {
    let file_name = input.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let lower = file_name.to_lowercase();
    let mapped: Option<String> = [(".tgz", ".tar"), (".tbz2", ".tar"), (".tbz", ".tar"), (".txz", ".tar"), (".tzst", ".tar")]
        .iter()
        .find(|(s, _)| lower.len() > s.len() && lower.ends_with(s))
        .map(|(s, r)| format!("{}{}", &file_name[..file_name.len() - s.len()], r))
        .or_else(|| {
            [".gz", ".bz2", ".xz", ".zst", ".zstd"]
                .iter()
                .find(|s| lower.len() > s.len() && lower.ends_with(**s))
                .map(|s| file_name[..file_name.len() - s.len()].to_string())
        });
    let out = mapped.unwrap_or_else(|| format!("{file_name}.decompressed"));
    input.with_file_name(out)
}

fn check_io_paths(input: &Path, output: &Path) -> Result<()> {
    if same_path(input, output) {
        return Err(ArchiveError::InvalidInput("the output path is the same as the input path".into()));
    }
    Ok(())
}

pub fn compress_file(
    input: &Path,
    output: Option<&Path>,
    format: ArchiveFormat,
    level: CompressionLevel,
    overwrite: bool,
    ctl: &Control,
) -> Result<StreamReport> {
    let started = Instant::now();
    if !format.is_single_stream() {
        return Err(ArchiveError::InvalidInput(format!("{format} is a multi-file archive format; use create instead of compress")));
    }
    let meta = fs::metadata(input).map_err(|e| ArchiveError::io(format!("cannot read {}", input.display()), e))?;
    if !meta.is_file() {
        return Err(ArchiveError::InvalidInput(format!("{} is not a file (use create for folders)", input.display())));
    }
    let output = output.map(Path::to_path_buf).unwrap_or_else(|| default_compress_output(input, format));
    check_io_paths(input, &output)?;
    level.for_codec(format.codec())?;
    let mut src = File::open(input).map_err(|e| ArchiveError::io(format!("cannot open {}", input.display()), e))?;
    let temp = prepare_output(&output, overwrite)?;
    let file = temp.as_file().try_clone().map_err(|e| ArchiveError::io("cannot open temporary file", e))?;
    let mut enc = Encoder::new(format.codec(), level, BufWriter::with_capacity(256 * 1024, file))?;
    let mut tracker = Tracker::new(ctl, Operation::Compress).with_totals(Some(1), Some(meta.len()));
    tracker.begin_entry(&input.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())?;
    tracker.start();
    let bytes_in = tracker.copy(&mut src, &mut enc, |_| Ok(()))?;
    let w = enc.finish().map_err(|e| ArchiveError::io("cannot finish compression", e))?;
    let bytes_out = finish_file(w)?;
    tracker.check_cancelled()?;
    commit_output(temp, &output, overwrite)?;
    tracker.finish_entry();
    tracker.finish();
    Ok(StreamReport { format, input: input.to_path_buf(), output, bytes_in, bytes_out, duration_secs: started.elapsed().as_secs_f64() })
}

pub(crate) fn sniff_codec(path: &Path) -> Result<Codec> {
    let mut f = File::open(path).map_err(|e| ArchiveError::io(format!("cannot open {}", path.display()), e))?;
    let mut head = [0u8; 8];
    let n = read_up_to(&mut f, &mut head).map_err(|e| ArchiveError::io(format!("cannot read {}", path.display()), e))?;
    codec_from_magic(&head[..n]).ok_or_else(|| ArchiveError::UnknownFormat(path.to_path_buf()))
}

pub fn decompress_file(input: &Path, output: Option<&Path>, overwrite: bool, limits: &SafetyLimits, ctl: &Control) -> Result<StreamReport> {
    let started = Instant::now();
    let codec = sniff_codec(input)?;
    let format = match codec {
        Codec::Gzip => ArchiveFormat::Gz,
        Codec::Bzip2 => ArchiveFormat::Bz2,
        Codec::Xz => ArchiveFormat::Xz,
        Codec::Zstd => ArchiveFormat::Zst,
        Codec::None => return Err(ArchiveError::UnknownFormat(input.to_path_buf())),
    };
    let output = output.map(Path::to_path_buf).unwrap_or_else(|| default_decompress_output(input));
    check_io_paths(input, &output)?;
    let file = File::open(input).map_err(|e| ArchiveError::io(format!("cannot open {}", input.display()), e))?;
    let total = file.metadata().map(|m| m.len()).unwrap_or(0);
    let (counting, pos) = CountingReader::new(file);
    let mut dec = decoder(codec, counting)?;
    let temp = prepare_output(&output, overwrite)?;
    let out_file = temp.as_file().try_clone().map_err(|e| ArchiveError::io("cannot open temporary file", e))?;
    let mut w = BufWriter::with_capacity(256 * 1024, out_file);
    let mut tracker =
        Tracker::new(ctl, Operation::Decompress).with_totals(Some(1), None).with_input(InputProgress { pos: pos.clone(), total });
    tracker.read_errors_are_corruption = true;
    tracker.begin_entry(&output.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())?;
    tracker.start();
    let mut written = 0u64;
    let bytes_out = tracker.copy(&mut dec, &mut w, |n| {
        written += n;
        if written > limits.max_entry_size || written > limits.max_total_size {
            return Err(ArchiveError::limit("decompressed size", limits.max_entry_size.min(limits.max_total_size)));
        }
        if limits.max_ratio > 0 && written >= limits.ratio_min_bytes {
            let consumed = pos.load(Ordering::Relaxed).max(1);
            if written / consumed > limits.max_ratio {
                return Err(ArchiveError::limit("compression ratio", limits.max_ratio));
            }
        }
        Ok(())
    })?;
    finish_file(w)?;
    tracker.check_cancelled()?;
    commit_output(temp, &output, overwrite)?;
    tracker.finish_entry();
    tracker.finish();
    Ok(StreamReport {
        format,
        input: input.to_path_buf(),
        output,
        bytes_in: total,
        bytes_out,
        duration_secs: started.elapsed().as_secs_f64(),
    })
}
