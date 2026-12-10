//! Spanned (split) ZIP archives as defined by APPNOTE 8.5: `name.z01`, `name.z02`, ..., `name.zip`.
//!
//! Writing takes a finished single-file ZIP and cuts it into disks without ever splitting a local header, a central directory
//! record or an end record, rewriting the disk numbers and offsets. Reading builds a virtual single-file ZIP: the data of all
//! disks laid end to end, followed by a central directory rebuilt in memory with absolute offsets and one end record.

use super::naming::{span_path, MAX_VOLUMES};
use super::reader::{MultiReader, Segment, Source};
use crate::error::{ArchiveError, Result};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const SIG_LOCAL: u32 = 0x0403_4b50;
const SIG_CD: u32 = 0x0201_4b50;
const SIG_EOCD: u32 = 0x0605_4b50;
const SIG_Z64_EOCD: u32 = 0x0606_4b50;
const SIG_Z64_LOC: u32 = 0x0706_4b50;
const SENT16: u32 = 0xFFFF;
const SENT32: u32 = 0xFFFF_FFFF;
const CD_FIXED: usize = 46;
const EOCD_FIXED: usize = 22;
const LOC_LEN: usize = 20;
const Z64_FIXED: usize = 56;
/// The in-memory central directory is bounded so that a hostile header cannot make us allocate without limit.
const MAX_CD: u64 = 512 * 1024 * 1024;
const TAIL_WINDOW: u64 = 65_535 + (EOCD_FIXED + LOC_LEN) as u64 + 16;
/// Spanned ZIPs start with this marker (the first disk is 4 bytes longer than its payload).
pub(super) const MARKER: [u8; 4] = *b"PK\x07\x08";

fn corrupt(m: impl AsRef<str>) -> ArchiveError {
    ArchiveError::Corrupt(format!("spanned ZIP: {}", m.as_ref()))
}

fn slice(b: &[u8], o: usize, n: usize) -> Result<&[u8]> {
    o.checked_add(n).and_then(|e| b.get(o..e)).ok_or_else(|| corrupt("a header is truncated"))
}

fn rd16(b: &[u8], o: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(slice(b, o, 2)?.try_into().map_err(|_| corrupt("a header is truncated"))?))
}

fn rd32(b: &[u8], o: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(slice(b, o, 4)?.try_into().map_err(|_| corrupt("a header is truncated"))?))
}

fn rd64(b: &[u8], o: usize) -> Result<u64> {
    Ok(u64::from_le_bytes(slice(b, o, 8)?.try_into().map_err(|_| corrupt("a header is truncated"))?))
}

fn put(b: &mut [u8], o: usize, bytes: &[u8]) -> Result<()> {
    let end = o.checked_add(bytes.len()).ok_or_else(|| corrupt("a header is truncated"))?;
    b.get_mut(o..end).ok_or_else(|| corrupt("a header is truncated"))?.copy_from_slice(bytes);
    Ok(())
}

fn io_err(what: &str, p: &Path, e: std::io::Error) -> ArchiveError {
    ArchiveError::io(format!("{what} {}", p.display()), e)
}

// ----- end records -----

struct Eocd {
    pos: usize,
    disk: u16,
    cd_disk: u16,
    entries: u16,
    cd_size: u32,
    cd_off: u32,
}

impl Eocd {
    fn needs_zip64(&self) -> bool {
        self.disk as u32 == SENT16
            || self.cd_disk as u32 == SENT16
            || self.entries as u32 == SENT16
            || self.cd_size == SENT32
            || self.cd_off == SENT32
    }
}

fn find_eocd(buf: &[u8]) -> Result<Eocd> {
    let mut i = buf.len().checked_sub(EOCD_FIXED).ok_or_else(|| corrupt("the last disk is too short"))?;
    loop {
        if rd32(buf, i)? == SIG_EOCD && i + EOCD_FIXED + rd16(buf, i + 20)? as usize == buf.len() {
            return Ok(Eocd {
                pos: i,
                disk: rd16(buf, i + 4)?,
                cd_disk: rd16(buf, i + 6)?,
                entries: rd16(buf, i + 10)?,
                cd_size: rd32(buf, i + 12)?,
                cd_off: rd32(buf, i + 16)?,
            });
        }
        if i == 0 {
            return Err(corrupt("no end of central directory record"));
        }
        i -= 1;
    }
}

struct Locator {
    disk: u32,
    off: u64,
    total_disks: u32,
}

fn find_locator(buf: &[u8], eocd: &Eocd) -> Result<Option<(usize, Locator)>> {
    let Some(p) = eocd.pos.checked_sub(LOC_LEN) else { return Ok(None) };
    if rd32(buf, p)? != SIG_Z64_LOC {
        return Ok(None);
    }
    Ok(Some((p, Locator { disk: rd32(buf, p + 4)?, off: rd64(buf, p + 8)?, total_disks: rd32(buf, p + 16)? })))
}

fn read_tail(f: &mut File, len: u64, path: &Path) -> Result<(Vec<u8>, u64)> {
    let start = len.saturating_sub(TAIL_WINDOW);
    f.seek(SeekFrom::Start(start)).map_err(|e| io_err("cannot read", path, e))?;
    let mut buf = vec![0u8; (len - start) as usize];
    f.read_exact(&mut buf).map_err(|e| io_err("cannot read", path, e))?;
    Ok((buf, start))
}

/// True when `path` is the last disk of a spanned ZIP (its end record says it is not disk 0).
pub(super) fn is_last_disk(path: &Path) -> bool {
    let probe = || -> Result<bool> {
        let mut f = File::open(path).map_err(|e| io_err("cannot open", path, e))?;
        let len = f.metadata().map_err(|e| io_err("cannot read", path, e))?.len();
        let (tail, _) = read_tail(&mut f, len, path)?;
        let e = find_eocd(&tail)?;
        Ok(e.disk != 0)
    };
    probe().unwrap_or(false)
}

// ----- central directory records -----

struct CdRec<'a> {
    raw: &'a [u8],
    n: usize,
    m: usize,
}

impl<'a> CdRec<'a> {
    fn parse(buf: &'a [u8], off: usize) -> Result<Self> {
        if rd32(buf, off)? != SIG_CD {
            return Err(corrupt("bad central directory record"));
        }
        let (n, m, k) = (rd16(buf, off + 28)? as usize, rd16(buf, off + 30)? as usize, rd16(buf, off + 32)? as usize);
        let raw = slice(buf, off, CD_FIXED + n + m + k)?;
        Ok(Self { raw, n, m })
    }

    fn base_usize(&self) -> u32 {
        u32::from_le_bytes([self.raw[24], self.raw[25], self.raw[26], self.raw[27]])
    }
    fn base_csize(&self) -> u32 {
        u32::from_le_bytes([self.raw[20], self.raw[21], self.raw[22], self.raw[23]])
    }
    fn base_off(&self) -> u32 {
        u32::from_le_bytes([self.raw[42], self.raw[43], self.raw[44], self.raw[45]])
    }
    fn base_disk(&self) -> u16 {
        u16::from_le_bytes([self.raw[34], self.raw[35]])
    }
    fn name(&self) -> &[u8] {
        &self.raw[CD_FIXED..CD_FIXED + self.n]
    }
    fn extra(&self) -> &[u8] {
        &self.raw[CD_FIXED + self.n..CD_FIXED + self.n + self.m]
    }
    fn comment(&self) -> &[u8] {
        &self.raw[CD_FIXED + self.n + self.m..]
    }
}

/// `(id, data range within the extra block)` of every extra field.
fn split_extra(extra: &[u8]) -> Result<Vec<(u16, std::ops::Range<usize>)>> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < extra.len() {
        let id = rd16(extra, i)?;
        let len = rd16(extra, i + 2)? as usize;
        let range = i + 4..i + 4 + len;
        slice(extra, range.start, len)?;
        out.push((id, range.clone()));
        i = range.end;
    }
    Ok(out)
}

#[derive(Default)]
struct Z64 {
    usize_: Option<u64>,
    csize: Option<u64>,
    off: Option<u64>,
    disk: Option<u32>,
    /// Where the offset field sits within the field data.
    off_pos: Option<usize>,
}

fn decode_z64(data: &[u8], rec: &CdRec<'_>) -> Result<Z64> {
    let (mut z, mut p) = (Z64::default(), 0usize);
    if rec.base_usize() == SENT32 {
        z.usize_ = Some(rd64(data, p)?);
        p += 8;
    }
    if rec.base_csize() == SENT32 {
        z.csize = Some(rd64(data, p)?);
        p += 8;
    }
    if rec.base_off() == SENT32 {
        z.off_pos = Some(p);
        z.off = Some(rd64(data, p)?);
        p += 8;
    }
    if rec.base_disk() as u32 == SENT16 {
        z.disk = Some(rd32(data, p)?);
    }
    Ok(z)
}

/// `(disk, offset on that disk)` where the local header of the entry starts, and the position of the offset field inside the record
/// when it is stored in a ZIP64 extra field.
fn rec_location(rec: &CdRec<'_>) -> Result<(u32, u64, Option<usize>)> {
    let extra = rec.extra();
    let fields = split_extra(extra)?;
    let z64 = match fields.iter().find(|(id, _)| *id == 1) {
        Some((_, r)) => Some((decode_z64(&extra[r.clone()], rec)?, r.start)),
        None if rec.base_off() == SENT32 || rec.base_disk() as u32 == SENT16 => return Err(corrupt("a ZIP64 field is missing")),
        None => None,
    };
    let (disk, off, off_field) = match &z64 {
        Some((z, start)) => (
            z.disk.unwrap_or(rec.base_disk() as u32),
            z.off.unwrap_or(rec.base_off() as u64),
            z.off_pos.map(|p| CD_FIXED + rec.n + start + p),
        ),
        None => (rec.base_disk() as u32, rec.base_off() as u64, None),
    };
    Ok((disk, off, off_field))
}

// ----- reading -----

fn build_tail(entries: u64, cd_size: u64, cd_start: u64) -> Vec<u8> {
    let zip64 = entries >= SENT16 as u64 || cd_size >= SENT32 as u64 || cd_start >= SENT32 as u64;
    let mut t = Vec::with_capacity(EOCD_FIXED + LOC_LEN + Z64_FIXED);
    if zip64 {
        let z64_pos = cd_start + cd_size;
        t.extend_from_slice(&SIG_Z64_EOCD.to_le_bytes());
        t.extend_from_slice(&44u64.to_le_bytes());
        t.extend_from_slice(&45u16.to_le_bytes());
        t.extend_from_slice(&45u16.to_le_bytes());
        t.extend_from_slice(&0u32.to_le_bytes());
        t.extend_from_slice(&0u32.to_le_bytes());
        t.extend_from_slice(&entries.to_le_bytes());
        t.extend_from_slice(&entries.to_le_bytes());
        t.extend_from_slice(&cd_size.to_le_bytes());
        t.extend_from_slice(&cd_start.to_le_bytes());
        t.extend_from_slice(&SIG_Z64_LOC.to_le_bytes());
        t.extend_from_slice(&0u32.to_le_bytes());
        t.extend_from_slice(&z64_pos.to_le_bytes());
        t.extend_from_slice(&1u32.to_le_bytes());
    }
    t.extend_from_slice(&SIG_EOCD.to_le_bytes());
    t.extend_from_slice(&0u32.to_le_bytes());
    let n16 = entries.min(SENT16 as u64) as u16;
    t.extend_from_slice(&n16.to_le_bytes());
    t.extend_from_slice(&n16.to_le_bytes());
    t.extend_from_slice(&(cd_size.min(SENT32 as u64) as u32).to_le_bytes());
    t.extend_from_slice(&(cd_start.min(SENT32 as u64) as u32).to_le_bytes());
    t.extend_from_slice(&0u16.to_le_bytes());
    t
}

/// Rewrites one central directory record so that it describes the entry in the virtual single-file ZIP: disk 0 and an absolute offset.
fn rebuild_record(rec: &CdRec<'_>, prefix: &[u64], sizes: &[u64], abs_cd: u64, out: &mut Vec<u8>) -> Result<()> {
    let (disk, off, _) = rec_location(rec)?;
    let disk =
        usize::try_from(disk).ok().filter(|d| *d < sizes.len()).ok_or_else(|| corrupt("an entry refers to a disk that does not exist"))?;
    if off >= sizes[disk] {
        return Err(corrupt("an entry starts beyond the end of its disk"));
    }
    let abs = prefix[disk].checked_add(off).filter(|a| *a < abs_cd).ok_or_else(|| corrupt("an entry starts outside the data"))?;

    let extra = rec.extra();
    let fields = split_extra(extra)?;
    let old = fields.iter().find(|(id, _)| *id == 1).map(|(_, r)| decode_z64(&extra[r.clone()], rec)).transpose()?;
    let mut z64 = Vec::new();
    if let Some(v) = old.as_ref().and_then(|z| z.usize_) {
        z64.extend_from_slice(&v.to_le_bytes());
    }
    if let Some(v) = old.as_ref().and_then(|z| z.csize) {
        z64.extend_from_slice(&v.to_le_bytes());
    }
    let wide = abs >= SENT32 as u64 || old.as_ref().is_some_and(|z| z.off.is_some());
    if wide {
        z64.extend_from_slice(&abs.to_le_bytes());
    }
    let mut new_extra = Vec::with_capacity(extra.len() + 12);
    let mut z64_written = z64.is_empty();
    let push_z64 = |buf: &mut Vec<u8>, z64: &[u8]| {
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&(z64.len() as u16).to_le_bytes());
        buf.extend_from_slice(z64);
    };
    if !z64_written && !fields.iter().any(|(id, _)| *id == 1) {
        push_z64(&mut new_extra, &z64);
        z64_written = true;
    }
    for (id, r) in &fields {
        if *id == 1 {
            if !z64_written {
                push_z64(&mut new_extra, &z64);
                z64_written = true;
            }
            continue;
        }
        new_extra.extend_from_slice(&id.to_le_bytes());
        new_extra.extend_from_slice(&(r.len() as u16).to_le_bytes());
        new_extra.extend_from_slice(&extra[r.clone()]);
    }
    if new_extra.len() > u16::MAX as usize {
        return Err(corrupt("an extra field is too long"));
    }

    let mut head = rec.raw[..CD_FIXED].to_vec();
    put(&mut head, 30, &(new_extra.len() as u16).to_le_bytes())?;
    put(&mut head, 34, &0u16.to_le_bytes())?;
    put(&mut head, 42, &(if wide { SENT32 } else { abs as u32 }).to_le_bytes())?;
    out.extend_from_slice(&head);
    out.extend_from_slice(rec.name());
    out.extend_from_slice(&new_extra);
    out.extend_from_slice(rec.comment());
    Ok(())
}

/// Opens the disks of a spanned ZIP (`z01`, `z02`, ..., then the `.zip` file) as one virtual ZIP stream.
pub(super) fn open(paths: Vec<PathBuf>) -> Result<MultiReader> {
    let last = paths.last().ok_or_else(|| corrupt("no disks"))?.clone();
    let mut sizes = Vec::with_capacity(paths.len());
    for p in &paths {
        sizes.push(std::fs::metadata(p).map_err(|e| io_err("cannot open", p, e))?.len());
    }
    let mut lf = File::open(&last).map_err(|e| io_err("cannot open", &last, e))?;
    let last_len = *sizes.last().ok_or_else(|| corrupt("no disks"))?;
    let (tail, _) = read_tail(&mut lf, last_len, &last)?;
    let eocd = find_eocd(&tail)?;
    let locator = find_locator(&tail, &eocd)?;
    let expected = match &locator {
        Some((_, l)) => l.total_disks as u64,
        None => eocd.disk as u64 + 1,
    };
    if expected == 0 || expected > MAX_VOLUMES + 1 {
        return Err(corrupt("the number of disks is invalid"));
    }
    if expected > paths.len() as u64 {
        return Err(ArchiveError::MissingVolume(span_path(&last, paths.len() as u64)));
    }
    // Stale extra disks (older, larger sets with the same name) are ignored.
    let n = expected as usize;
    let mut used: Vec<PathBuf> = paths[..n - 1].to_vec();
    used.push(last.clone());
    let mut used_sizes: Vec<u64> = sizes[..n - 1].to_vec();
    used_sizes.push(last_len);
    let mut prefix = Vec::with_capacity(n);
    let mut total = 0u64;
    for s in &used_sizes {
        prefix.push(total);
        total = total.checked_add(*s).ok_or_else(|| corrupt("the disks are too large"))?;
    }
    let mut files = MultiReader::from_files(used.clone())?;

    let (entries, cd_disk, cd_off, cd_size) = if eocd.needs_zip64() {
        let (_, l) = locator.ok_or_else(|| corrupt("ZIP64 values without a ZIP64 locator"))?;
        let d = usize::try_from(l.disk).ok().filter(|d| *d < n).ok_or_else(|| corrupt("the ZIP64 record is on a missing disk"))?;
        if l.off.checked_add(Z64_FIXED as u64).is_none_or(|e| e > used_sizes[d]) {
            return Err(corrupt("the ZIP64 record is outside its disk"));
        }
        let mut rec = [0u8; Z64_FIXED];
        files.seek(SeekFrom::Start(prefix[d] + l.off)).map_err(|e| ArchiveError::io("cannot read the ZIP64 record", e))?;
        files.read_exact(&mut rec).map_err(|e| ArchiveError::io("cannot read the ZIP64 record", e))?;
        if rd32(&rec, 0)? != SIG_Z64_EOCD {
            return Err(corrupt("bad ZIP64 end record"));
        }
        (rd64(&rec, 32)?, rd32(&rec, 20)? as u64, rd64(&rec, 48)?, rd64(&rec, 40)?)
    } else {
        (eocd.entries as u64, eocd.cd_disk as u64, eocd.cd_off as u64, eocd.cd_size as u64)
    };
    let cd_disk = usize::try_from(cd_disk).ok().filter(|d| *d < n).ok_or_else(|| corrupt("the central directory is on a missing disk"))?;
    if cd_off > used_sizes[cd_disk] || cd_size > MAX_CD {
        return Err(corrupt("the central directory position or size is invalid"));
    }
    let abs_cd = prefix[cd_disk] + cd_off;
    if abs_cd.checked_add(cd_size).is_none_or(|e| e > total) {
        return Err(corrupt("the central directory extends past the last disk"));
    }
    let mut cd = vec![0u8; cd_size as usize];
    files.seek(SeekFrom::Start(abs_cd)).map_err(|e| ArchiveError::io("cannot read the central directory", e))?;
    files.read_exact(&mut cd).map_err(|e| ArchiveError::io("cannot read the central directory", e))?;

    let mut new_cd = Vec::with_capacity(cd.len() + cd.len() / 8);
    let (mut off, mut count) = (0usize, 0u64);
    while off < cd.len() {
        let rec = CdRec::parse(&cd, off)?;
        rebuild_record(&rec, &prefix, &used_sizes, abs_cd, &mut new_cd)?;
        off += rec.raw.len();
        count += 1;
    }
    if count != entries {
        return Err(corrupt("the entry count does not match the central directory"));
    }
    let new_tail = build_tail(count, new_cd.len() as u64, abs_cd);

    let mut segs = Vec::with_capacity(cd_disk + 3);
    for d in 0..cd_disk {
        segs.push(Segment { source: Source::File(used[d].clone()), len: used_sizes[d] });
    }
    segs.push(Segment { source: Source::File(used[cd_disk].clone()), len: cd_off });
    segs.push(Segment { len: new_cd.len() as u64, source: Source::Mem(Arc::new(new_cd)) });
    segs.push(Segment { len: new_tail.len() as u64, source: Source::Mem(Arc::new(new_tail)) });
    MultiReader::from_segments(segs, used, total)
}

// ----- writing -----

/// How a finished single-file ZIP is cut into disks.
pub(super) struct SpanPlan {
    /// Size of every disk file (the first one includes the 4-byte marker).
    pub disk_lens: Vec<u64>,
    /// Bytes of the source ZIP before the central directory (copied as they are).
    pub head_len: u64,
    /// The central directory and end records with disk numbers and offsets rewritten.
    pub tail: Vec<u8>,
}

fn collect_range(blocks: &mut Vec<(u64, u64)>, start: u64, len: u64) {
    blocks.push((start, len));
}

/// Plans the split of the ZIP in `f` (`len` bytes) into disks of at most `size` bytes.
pub(super) fn plan(f: &mut File, len: u64, size: u64, path: &Path) -> Result<SpanPlan> {
    let marker = MARKER.len() as u64;
    let (tail_buf, tail_start) = read_tail(f, len, path)?;
    let eocd = find_eocd(&tail_buf)?;
    let eocd_abs = tail_start + eocd.pos as u64;
    let eocd_len = (tail_buf.len() - eocd.pos) as u64;
    let locator = find_locator(&tail_buf, &eocd)?;
    let loc_abs = locator.as_ref().map(|(p, _)| tail_start + *p as u64);

    // The ZIP64 end record (if any): (offset, total length, entries, cd size, cd offset).
    let z64 = match &locator {
        Some((_, l)) => {
            let mut rec = [0u8; Z64_FIXED];
            f.seek(SeekFrom::Start(l.off)).map_err(|e| io_err("cannot read", path, e))?;
            f.read_exact(&mut rec).map_err(|e| io_err("cannot read", path, e))?;
            if rd32(&rec, 0)? != SIG_Z64_EOCD {
                return Err(corrupt("bad ZIP64 end record"));
            }
            let total = rd64(&rec, 4)?.checked_add(12).filter(|t| *t >= Z64_FIXED as u64 && l.off.saturating_add(*t) <= len);
            let total = total.ok_or_else(|| corrupt("the ZIP64 end record has an invalid size"))?;
            Some((l.off, total, rd64(&rec, 32)?, rd64(&rec, 40)?, rd64(&rec, 48)?))
        }
        None => None,
    };
    let z64_abs = z64.map(|z| (z.0, z.1));
    let (entries, cd_size, cd_off) = if eocd.needs_zip64() {
        let z = z64.ok_or_else(|| corrupt("ZIP64 values without a ZIP64 locator"))?;
        (z.2, z.3, z.4)
    } else {
        (eocd.entries as u64, eocd.cd_size as u64, eocd.cd_off as u64)
    };
    if cd_size > MAX_CD || cd_off.checked_add(cd_size).is_none_or(|e| e > len) {
        return Err(corrupt("the central directory is outside the file"));
    }
    f.seek(SeekFrom::Start(cd_off)).map_err(|e| io_err("cannot read", path, e))?;
    let mut tail = vec![0u8; (len - cd_off) as usize];
    f.read_exact(&mut tail).map_err(|e| io_err("cannot read", path, e))?;

    // Atomic blocks: (start, length) in source coordinates; everything else may be cut anywhere.
    let mut blocks: Vec<(u64, u64)> = Vec::new();
    // (record offset in `tail`, local header offset, position of a ZIP64 offset field in `tail`)
    let mut recs: Vec<(usize, u64, Option<usize>)> = Vec::new();
    let mut off = 0usize;
    while (off as u64) < cd_size {
        let rec = CdRec::parse(&tail, off)?;
        let (disk, lho, off_field) = rec_location(&rec)?;
        if disk != 0 || rec.base_disk() != 0 {
            return Err(corrupt("the source ZIP is not a single-disk archive"));
        }
        let mut lh = [0u8; 30];
        f.seek(SeekFrom::Start(lho)).map_err(|e| io_err("cannot read", path, e))?;
        f.read_exact(&mut lh).map_err(|e| io_err("cannot read", path, e))?;
        if rd32(&lh, 0)? != SIG_LOCAL {
            return Err(corrupt("bad local header"));
        }
        let hl = 30 + rd16(&lh, 26)? as u64 + rd16(&lh, 28)? as u64;
        if lho + hl > cd_off {
            return Err(corrupt("a local header overlaps the central directory"));
        }
        collect_range(&mut blocks, lho, hl);
        collect_range(&mut blocks, cd_off + off as u64, rec.raw.len() as u64);
        recs.push((off, lho, off_field));
        off += rec.raw.len();
    }
    if recs.len() as u64 != entries {
        return Err(corrupt("the entry count does not match the central directory"));
    }
    if let Some((p, l)) = z64_abs {
        collect_range(&mut blocks, p, l);
    }
    if let Some(p) = loc_abs {
        collect_range(&mut blocks, p, LOC_LEN as u64);
    }
    collect_range(&mut blocks, eocd_abs, eocd_len);
    blocks.sort_unstable();
    blocks.dedup();
    if blocks.windows(2).any(|w| w[0].0 + w[0].1 > w[1].0) {
        return Err(corrupt("overlapping structures in the source ZIP"));
    }

    let mut cuts: Vec<u64> = Vec::new();
    let (mut pos, mut disk_start, mut room) = (0u64, 0u64, size - marker);
    let free = |pos: &mut u64, upto: u64, room: &mut u64, disk_start: &mut u64, cuts: &mut Vec<u64>| {
        while *pos < upto {
            if *room == 0 {
                cuts.push(*pos);
                *disk_start = *pos;
                *room = size;
            }
            let take = (*room).min(upto - *pos);
            *pos += take;
            *room -= take;
        }
    };
    for (start, blen) in blocks {
        free(&mut pos, start, &mut room, &mut disk_start, &mut cuts);
        if blen > room {
            if pos > disk_start {
                cuts.push(pos);
                disk_start = pos;
                room = size;
            }
            if blen > room {
                return Err(ArchiveError::InvalidInput("the volume size is too small for the headers of this archive".into()));
            }
        }
        pos += blen;
        room -= blen;
    }
    free(&mut pos, len, &mut room, &mut disk_start, &mut cuts);
    if cuts.len() as u64 + 1 > MAX_VOLUMES {
        return Err(ArchiveError::InvalidInput(format!("too many volumes (more than {MAX_VOLUMES}); use a larger volume size")));
    }

    let disks = cuts.len() + 1;
    let last = (disks - 1) as u16;
    let disk_of = |s: u64| cuts.partition_point(|c| *c <= s);
    let rel = |s: u64| {
        let d = disk_of(s);
        if d == 0 {
            s + marker
        } else {
            s - cuts[d - 1]
        }
    };
    let mut on_last = 0u64;
    for (roff, lho, off_field) in &recs {
        let rs = cd_off + *roff as u64;
        on_last += (disk_of(rs) == disks - 1) as u64;
        let (d, r) = (disk_of(*lho), rel(*lho));
        put(&mut tail, roff + 34, &(d as u16).to_le_bytes())?;
        match off_field {
            Some(p) => put(&mut tail, *p, &r.to_le_bytes())?,
            None => put(&mut tail, roff + 42, &(u32::try_from(r).map_err(|_| corrupt("an offset does not fit 32 bits"))?).to_le_bytes())?,
        }
    }
    let e = (eocd_abs - cd_off) as usize;
    let cd_disk = disk_of(cd_off) as u16;
    put(&mut tail, e + 4, &last.to_le_bytes())?;
    put(&mut tail, e + 6, &cd_disk.to_le_bytes())?;
    put(&mut tail, e + 8, &(on_last.min(SENT16 as u64) as u16).to_le_bytes())?;
    if eocd.cd_off != SENT32 {
        put(&mut tail, e + 16, &(rel(cd_off) as u32).to_le_bytes())?;
    }
    if let Some((p, _)) = z64_abs {
        let z = (p - cd_off) as usize;
        put(&mut tail, z + 16, &(last as u32).to_le_bytes())?;
        put(&mut tail, z + 20, &(cd_disk as u32).to_le_bytes())?;
        put(&mut tail, z + 24, &on_last.to_le_bytes())?;
        put(&mut tail, z + 48, &rel(cd_off).to_le_bytes())?;
    }
    if let Some(p) = loc_abs {
        let l = (p - cd_off) as usize;
        let z = z64_abs.map(|(p, _)| p).ok_or_else(|| corrupt("a ZIP64 locator without a ZIP64 record"))?;
        put(&mut tail, l + 4, &(disk_of(z) as u32).to_le_bytes())?;
        put(&mut tail, l + 8, &rel(z).to_le_bytes())?;
        put(&mut tail, l + 16, &(disks as u32).to_le_bytes())?;
    }

    let disk_lens = (0..disks)
        .map(|d| {
            let start = if d == 0 { 0 } else { cuts[d - 1] };
            let end = if d + 1 == disks { len } else { cuts[d] };
            end - start + if d == 0 { marker } else { 0 }
        })
        .collect();
    Ok(SpanPlan { disk_lens, head_len: cd_off, tail })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(name: &str, off: u32, disk: u16, extra: &[u8]) -> Vec<u8> {
        let mut r = vec![0u8; CD_FIXED];
        r[..4].copy_from_slice(&SIG_CD.to_le_bytes());
        r[28..30].copy_from_slice(&(name.len() as u16).to_le_bytes());
        r[30..32].copy_from_slice(&(extra.len() as u16).to_le_bytes());
        r[34..36].copy_from_slice(&disk.to_le_bytes());
        r[42..46].copy_from_slice(&off.to_le_bytes());
        r.extend_from_slice(name.as_bytes());
        r.extend_from_slice(extra);
        r
    }

    #[test]
    fn rebuilds_offsets_beyond_4_gib() {
        let gib = 1u64 << 30;
        let sizes = vec![5 * gib, 5 * gib, gib];
        let prefix = vec![0, 5 * gib, 10 * gib];
        let abs_cd = 10 * gib + 100;
        let src = record("a.txt", 10, 1, &[]);
        let rec = CdRec::parse(&src, 0).unwrap();
        let mut out = Vec::new();
        rebuild_record(&rec, &prefix, &sizes, abs_cd, &mut out).unwrap();
        let r = CdRec::parse(&out, 0).unwrap();
        assert_eq!(r.base_disk(), 0);
        assert_eq!(r.base_off(), SENT32);
        let (disk, off, _) = rec_location(&r).unwrap();
        assert_eq!((disk, off), (0, 5 * gib + 10));
        assert_eq!(r.name(), b"a.txt");

        let src = record("b", 5, 0, &[]);
        let mut out = Vec::new();
        rebuild_record(&CdRec::parse(&src, 0).unwrap(), &prefix, &sizes, abs_cd, &mut out).unwrap();
        let r = CdRec::parse(&out, 0).unwrap();
        assert_eq!((r.base_off(), r.m), (5, 0));
    }

    #[test]
    fn rejects_bad_disk_and_offsets() {
        let sizes = vec![100, 100];
        let prefix = vec![0, 100];
        for (off, disk) in [(10u32, 7u16), (500, 0), (100, 1)] {
            let src = record("x", off, disk, &[]);
            let mut out = Vec::new();
            let e = rebuild_record(&CdRec::parse(&src, 0).unwrap(), &prefix, &sizes, 150, &mut out).unwrap_err();
            assert!(matches!(e, ArchiveError::Corrupt(_)), "{off} {disk}");
        }
        let src = record("x", 150, 1, &[]);
        assert!(rebuild_record(&CdRec::parse(&src, 0).unwrap(), &prefix, &sizes, 150, &mut Vec::new()).is_err());
    }

    #[test]
    fn rejects_truncated_records_and_extras() {
        let mut src = record("x", 1, 0, &[1, 0, 8, 0, 1, 2]);
        assert!(CdRec::parse(&src, 0).is_ok());
        let rec = CdRec::parse(&src, 0).unwrap();
        assert!(split_extra(rec.extra()).is_err());
        src.truncate(50);
        assert!(CdRec::parse(&src, 0).is_err());
    }

    #[test]
    fn tail_uses_zip64_when_needed() {
        let t = build_tail(3, 300, 1000);
        assert_eq!(t.len(), EOCD_FIXED);
        let t = build_tail(3, 300, 5 << 30);
        assert_eq!(t.len(), EOCD_FIXED + LOC_LEN + Z64_FIXED);
    }
}
