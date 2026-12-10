//! A `Read + Seek` view over several files (and in-memory pieces) laid end to end.

use crate::error::{ArchiveError, Result};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone)]
pub(super) enum Source {
    File(PathBuf),
    Mem(Arc<Vec<u8>>),
}

#[derive(Clone)]
pub(super) struct Segment {
    pub source: Source,
    /// Number of bytes of the source that are visible (may be less than the file size).
    pub len: u64,
}

/// Reads a sequence of segments as one stream. Cloning gives an independent reader at position 0 (files are reopened lazily),
/// which the parallel TZIP reader uses for its I/O thread.
pub(crate) struct MultiReader {
    segs: Vec<Segment>,
    starts: Vec<u64>,
    total: u64,
    pos: u64,
    open: Option<Open>,
    physical: Vec<PathBuf>,
    physical_len: u64,
}

struct Open {
    idx: usize,
    file: File,
    /// Position of `file` within the segment.
    at: u64,
}

impl Clone for MultiReader {
    fn clone(&self) -> Self {
        Self {
            segs: self.segs.clone(),
            starts: self.starts.clone(),
            total: self.total,
            pos: 0,
            open: None,
            physical: self.physical.clone(),
            physical_len: self.physical_len,
        }
    }
}

impl MultiReader {
    pub(super) fn from_segments(segs: Vec<Segment>, physical: Vec<PathBuf>, physical_len: u64) -> Result<Self> {
        let mut starts = Vec::with_capacity(segs.len());
        let mut total = 0u64;
        for s in &segs {
            starts.push(total);
            total = total.checked_add(s.len).ok_or_else(|| ArchiveError::Corrupt("the volumes are too large".into()))?;
        }
        Ok(Self { segs, starts, total, pos: 0, open: None, physical, physical_len })
    }

    /// The given files one after another. Fails with the usual "cannot open" error if one cannot be read.
    pub(crate) fn from_files(paths: Vec<PathBuf>) -> Result<Self> {
        let mut segs = Vec::with_capacity(paths.len());
        let mut physical_len = 0u64;
        for p in &paths {
            let len = std::fs::metadata(p).map_err(|e| ArchiveError::io(format!("cannot open {}", p.display()), e))?.len();
            // Opening now reports unreadable files up front; the handle is reopened lazily.
            File::open(p).map_err(|e| ArchiveError::io(format!("cannot open {}", p.display()), e))?;
            physical_len = physical_len.saturating_add(len);
            segs.push(Segment { source: Source::File(p.clone()), len });
        }
        Self::from_segments(segs, paths, physical_len)
    }

    /// Total length of the stream.
    pub(crate) fn len(&self) -> u64 {
        self.total
    }

    /// The files on disk this stream is made of.
    pub(crate) fn physical(&self) -> &[PathBuf] {
        &self.physical
    }

    /// Sum of the sizes of the files on disk.
    pub(crate) fn physical_len(&self) -> u64 {
        self.physical_len
    }

    fn segment_at(&self, pos: u64) -> Option<usize> {
        if pos >= self.total {
            return None;
        }
        let i = self.starts.partition_point(|s| *s <= pos);
        // Skip zero-length segments that share their start with the next one.
        (0..i).rev().find(|&k| self.segs[k].len > 0 && self.starts[k] <= pos && pos < self.starts[k] + self.segs[k].len)
    }
}

impl Read for MultiReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let Some(idx) = self.segment_at(self.pos) else { return Ok(0) };
        let within = self.pos - self.starts[idx];
        let avail = (self.segs[idx].len - within).min(buf.len() as u64) as usize;
        let n = match &self.segs[idx].source {
            Source::Mem(data) => {
                let from = within as usize;
                let src =
                    data.get(from..from + avail).ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "short in-memory volume"))?;
                buf[..avail].copy_from_slice(src);
                avail
            }
            Source::File(path) => {
                if self.open.as_ref().is_none_or(|o| o.idx != idx) {
                    self.open = Some(Open { idx, file: File::open(path)?, at: u64::MAX });
                }
                let Some(o) = self.open.as_mut() else { return Ok(0) };
                if o.at != within {
                    o.file.seek(SeekFrom::Start(within))?;
                }
                let n = o.file.read(&mut buf[..avail])?;
                o.at = within + n as u64;
                if n == 0 {
                    return Err(io::Error::new(io::ErrorKind::UnexpectedEof, format!("{} is shorter than expected", path.display())));
                }
                n
            }
        };
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for MultiReader {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let target = match from {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(d) => self.total.checked_add_signed(d),
            SeekFrom::Current(d) => self.pos.checked_add_signed(d),
        };
        match target {
            Some(t) => {
                self.pos = t;
                Ok(t)
            }
            None => Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid seek to a negative or overflowing position")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem(b: &[u8]) -> Segment {
        Segment { source: Source::Mem(Arc::new(b.to_vec())), len: b.len() as u64 }
    }

    #[test]
    fn reads_across_segments_and_seeks() {
        let segs = vec![mem(b"abc"), mem(b""), mem(b"defg"), mem(b"h")];
        let mut r = MultiReader::from_segments(segs, vec![], 0).unwrap();
        assert_eq!(r.len(), 8);
        let mut s = String::new();
        r.read_to_string(&mut s).unwrap();
        assert_eq!(s, "abcdefgh");
        r.seek(SeekFrom::Start(2)).unwrap();
        let mut b = [0u8; 4];
        r.read_exact(&mut b).unwrap();
        assert_eq!(&b, b"cdef");
        r.seek(SeekFrom::End(-1)).unwrap();
        let mut b = [0u8; 4];
        assert_eq!(r.read(&mut b).unwrap(), 1);
        assert_eq!(r.read(&mut b).unwrap(), 0);
        assert!(r.seek(SeekFrom::Current(-100)).is_err());
        let mut c = r.clone();
        let mut s = String::new();
        c.read_to_string(&mut s).unwrap();
        assert_eq!(s, "abcdefgh");
    }
}
