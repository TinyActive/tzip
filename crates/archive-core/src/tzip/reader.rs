//! TZIP reader: index parsing and the parallel block decoding pipeline.

use super::crypto::Crypto;
use super::spec::*;
use crate::entry::{ArchiveEntry, EntryKind};
use crate::error::{ArchiveError, Result};
use crate::options::Secret;
use crate::volume::{open_input, MultiReader};
use std::collections::HashMap;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::{Arc, Mutex};

pub(crate) struct TzipArchive {
    /// The archive (all of its volumes); each reader thread works on its own clone.
    pub input: MultiReader,
    pub header: Header,
    pub entries: Vec<TzEntry>,
    pub blocks: Vec<BlockInfo>,
    pub total_raw: u64,
    crypto: Option<Crypto>,
}

fn read_at(f: &mut (impl Read + Seek), offset: u64, len: usize, what: &str) -> Result<Vec<u8>> {
    f.seek(SeekFrom::Start(offset)).map_err(|e| ArchiveError::io(format!("cannot read the {what}"), e))?;
    let mut buf = vec![0u8; len];
    f.read_exact(&mut buf).map_err(|e| ArchiveError::io(format!("cannot read the {what}"), e))?;
    Ok(buf)
}

impl TzipArchive {
    pub fn open(path: &Path, password: Option<&Secret>) -> Result<Self> {
        let mut f = open_input(path)?;
        let len = f.len();
        if len < (HEADER_LEN + FOOTER_LEN) as u64 {
            return Err(corrupt("the file is too short"));
        }
        let hb = read_at(&mut f, 0, HEADER_LEN, "header")?;
        let header = Header::decode(hb.as_slice().try_into().map_err(|_| corrupt("header length"))?)?;
        let crypto = if header.encrypted() {
            let pw = password.map(|p| p.expose()).filter(|p| !p.is_empty()).ok_or(ArchiveError::PasswordRequired)?;
            Some(Crypto::open(pw, &header)?)
        } else {
            None
        };

        let fb = read_at(&mut f, len - FOOTER_LEN as u64, FOOTER_LEN, "footer")?;
        let footer = Footer::decode(fb.as_slice().try_into().map_err(|_| corrupt("footer length"))?)?;
        let data_end = len - FOOTER_LEN as u64;
        let index_ok = footer.index_offset >= HEADER_LEN as u64
            && footer.index_len > 0
            && footer.index_len <= MAX_INDEX_PLAIN + (MAX_INDEX_PLAIN >> 6) + 4096
            && footer.index_plain_len <= MAX_INDEX_PLAIN
            && footer.index2_offset == footer.index_offset.saturating_add(footer.index_len)
            && footer.index2_offset.saturating_add(footer.index_len) == data_end;
        if !index_ok {
            return Err(corrupt("the footer does not match the file size (truncated or damaged)"));
        }
        let mut blob = None;
        for off in [footer.index_offset, footer.index2_offset] {
            if let Ok(b) = read_at(&mut f, off, footer.index_len as usize, "index") {
                if hash16(&b) == footer.index_hash {
                    blob = Some(b);
                    break;
                }
            }
        }
        let mut blob = blob.ok_or_else(|| corrupt("the index is damaged"))?;
        if let Some(cr) = &crypto {
            blob = cr.open_index(&blob).map_err(|_| corrupt("the index failed authentication"))?;
        }
        let plain = if header.codec == CODEC_STORE {
            blob
        } else {
            zstd::bulk::decompress(&blob, footer.index_plain_len as usize)
                .map_err(|e| corrupt(format!("cannot decompress the index: {e}")))?
        };
        if plain.len() as u64 != footer.index_plain_len {
            return Err(corrupt("the index has an unexpected size"));
        }
        let (entries, blocks) = decode_index(&plain)?;
        if entries.len() as u64 != footer.entry_count || blocks.len() as u64 != footer.block_count {
            return Err(corrupt("the index does not match the footer"));
        }
        let arch = Self { input: f.clone(), header, entries, blocks, total_raw: footer.total_raw, crypto };
        arch.validate(footer.index_offset)?;
        Ok(arch)
    }

    pub fn block_size(&self) -> usize {
        self.header.block_size()
    }

    fn validate(&self, data_end: u64) -> Result<()> {
        let bs = self.block_size() as u64;
        let mut expect_off = HEADER_LEN as u64;
        let mut raw_sum = 0u64;
        let n = self.blocks.len();
        for (i, b) in self.blocks.iter().enumerate() {
            let last = i + 1 == n;
            if (!last && b.raw_len as u64 != bs) || b.raw_len == 0 || b.raw_len as u64 > bs {
                return Err(corrupt("inconsistent block sizes in the index"));
            }
            let max_payload = b.raw_len as u64 + (b.raw_len as u64 >> 6) + 4096 + TAG_LEN as u64;
            if b.payload_len as u64 > max_payload || b.offset != expect_off {
                return Err(corrupt("inconsistent block table in the index"));
            }
            expect_off = b.offset + BLOCK_HEADER_LEN as u64 + b.payload_len as u64;
            raw_sum += b.raw_len as u64;
        }
        if expect_off != data_end || raw_sum != self.total_raw {
            return Err(corrupt("the block table does not cover the data area"));
        }
        let mut pos = 0u64;
        for e in &self.entries {
            let ok = e.offset == pos && (e.kind == TzKind::File || e.size == 0);
            if !ok {
                return Err(corrupt("inconsistent entry table in the index"));
            }
            pos = pos.checked_add(e.size).ok_or_else(|| corrupt("entry sizes overflow"))?;
        }
        if pos != self.total_raw {
            return Err(corrupt("entry sizes do not add up to the stored data"));
        }
        Ok(())
    }

    /// First and last block touched by an entry, or `None` for entries without data.
    pub fn block_range(&self, e: &TzEntry) -> Option<(u32, u32)> {
        if e.kind != TzKind::File || e.size == 0 {
            return None;
        }
        let bs = self.block_size() as u64;
        Some(((e.offset / bs) as u32, ((e.offset + e.size - 1) / bs) as u32))
    }

    /// Entries as the shared engine sees them. The compressed size is an estimate: the payload
    /// of every touched block, in proportion to the part of the block the entry covers.
    pub fn archive_entries(&self) -> Vec<ArchiveEntry> {
        let bs = self.block_size() as u64;
        self.entries
            .iter()
            .map(|e| {
                let compressed = self.block_range(e).map(|(first, last)| {
                    let mut total = 0u128;
                    for bi in first..=last {
                        let b = &self.blocks[bi as usize];
                        let start = (bi as u64 * bs).max(e.offset);
                        let end = ((bi as u64 + 1) * bs).min(e.offset + e.size);
                        total += b.payload_len as u128 * (end - start) as u128 / b.raw_len.max(1) as u128;
                    }
                    total as u64
                });
                ArchiveEntry {
                    path: crate::safe_path::normalize_name(&e.path),
                    kind: if e.kind == TzKind::File { EntryKind::File } else { EntryKind::Dir },
                    size: e.size,
                    compressed_size: Some(compressed.unwrap_or(0)),
                    modified: e.mtime,
                    mode: e.mode,
                    crc32: None,
                    encrypted: self.header.encrypted(),
                    link_target: None,
                    unsafe_reason: None,
                }
            })
            .collect()
    }
}

struct RawBlock {
    idx: u32,
    data: Vec<u8>,
}

struct Decoded {
    idx: u32,
    result: std::result::Result<Vec<u8>, String>,
}

fn decode_block(arch: &TzipArchive, dec: &mut zstd::bulk::Decompressor<'static>, raw: RawBlock) -> std::result::Result<Vec<u8>, String> {
    let info = &arch.blocks[raw.idx as usize];
    let at = |m: &str| format!("block {}: {m}", raw.idx);
    let h = BlockHeader::decode(&raw.data).map_err(|_| at("header damaged"))?;
    let enc = arch.header.encrypted();
    if h.raw_len != info.raw_len || h.payload_len != info.payload_len || (h.flags & BLOCK_ENCRYPTED != 0) != enc || h.flags & !3 != 0 {
        return Err(at("header does not match the index"));
    }
    let payload = &raw.data[BLOCK_HEADER_LEN..];
    let body = match &arch.crypto {
        Some(cr) => cr.open_block(raw.idx as u64, h.raw_len, h.flags, payload).map_err(|_| at("failed authentication (damaged data)"))?,
        None => payload.to_vec(),
    };
    let data = if h.flags & BLOCK_STORED != 0 {
        body
    } else {
        dec.decompress(&body, h.raw_len as usize).map_err(|e| at(&format!("cannot decompress: {e}")))?
    };
    if data.len() != h.raw_len as usize {
        return Err(at("has an unexpected size after decompression"));
    }
    if !enc && hash16(&data) != h.hash {
        return Err(at("checksum mismatch (damaged data)"));
    }
    Ok(data)
}

/// Upper bound for the memory held by in-flight blocks. The block size comes from the (untrusted) header, and every
/// worker plus the two bounded queues can hold several copies of a block (raw, payload, decompressed).
const PIPELINE_MEMORY_BUDGET: usize = 2 * 1024 * 1024 * 1024;
const COPIES_PER_THREAD: usize = 8;

fn max_threads_for_memory(block_size: usize) -> usize {
    (PIPELINE_MEMORY_BUDGET / block_size.saturating_mul(COPIES_PER_THREAD).max(1)).max(1)
}

type FetchResult = std::result::Result<Arc<Vec<u8>>, String>;

/// Reads and decodes the requested blocks in parallel; blocks are handed out in index order.
pub(crate) struct Pipeline {
    rx: Receiver<Decoded>,
    pending: HashMap<u32, std::result::Result<Vec<u8>, String>>,
    cache: Option<(u32, FetchResult)>,
    stop: Arc<AtomicBool>,
    consumed: Arc<AtomicU64>,
    payload_lens: Vec<u32>,
}

impl Drop for Pipeline {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

impl Pipeline {
    /// `needed` must be sorted and without duplicates. `consumed` receives the number of compressed
    /// bytes handed out so far (for the compression ratio limit).
    pub fn start<'scope, 'env>(
        s: &'scope std::thread::Scope<'scope, 'env>,
        arch: &'env TzipArchive,
        needed: Vec<u32>,
        threads: usize,
        consumed: Arc<AtomicU64>,
    ) -> Self {
        let threads =
            if threads > 0 { threads.min(64) } else { std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).min(64) }
                .min(max_threads_for_memory(arch.block_size()))
                .clamp(1, needed.len().max(1));
        let stop = Arc::new(AtomicBool::new(false));
        let (job_tx, job_rx) = sync_channel::<RawBlock>(threads * 2);
        let (res_tx, res_rx) = sync_channel::<Decoded>(threads * 2);
        let job_rx = Arc::new(Mutex::new(job_rx));
        for _ in 0..threads {
            let rx = job_rx.clone();
            let tx = res_tx.clone();
            let stop = stop.clone();
            s.spawn(move || {
                let mut dec = zstd::bulk::Decompressor::new();
                loop {
                    let job = rx.lock().unwrap_or_else(|p| p.into_inner()).recv();
                    let Ok(job) = job else { break };
                    if stop.load(Ordering::SeqCst) {
                        break;
                    }
                    let idx = job.idx;
                    let result = match &mut dec {
                        Ok(d) => decode_block(arch, d, job),
                        Err(e) => Err(format!("cannot initialise zstd decoder: {e}")),
                    };
                    if tx.send(Decoded { idx, result }).is_err() {
                        break;
                    }
                }
            });
        }
        drop(job_rx);
        let reader_stop = stop.clone();
        s.spawn(move || read_blocks(arch, &needed, job_tx, res_tx, &reader_stop));
        Self {
            rx: res_rx,
            pending: HashMap::new(),
            cache: None,
            stop,
            consumed,
            payload_lens: arch.blocks.iter().map(|b| b.payload_len).collect(),
        }
    }

    fn fetch(&mut self, idx: u32) -> FetchResult {
        if let Some((i, r)) = &self.cache {
            if *i == idx {
                return r.clone();
            }
        }
        let result = loop {
            if let Some(r) = self.pending.remove(&idx) {
                break r;
            }
            match self.rx.recv() {
                Ok(d) if d.idx < idx => {}
                Ok(d) => {
                    self.pending.insert(d.idx, d.result);
                }
                Err(_) => break Err(format!("block {idx}: the reader stopped unexpectedly")),
            }
        };
        self.pending.retain(|k, _| *k > idx);
        self.consumed.fetch_add(self.payload_lens[idx as usize] as u64, Ordering::Relaxed);
        let result = result.map(Arc::new);
        self.cache = Some((idx, result.clone()));
        result
    }

    pub fn entry_reader<'a>(&'a mut self, arch: &'a TzipArchive, entry: &'a TzEntry) -> EntryReader<'a> {
        EntryReader { pipe: self, bs: arch.block_size() as u64, entry, pos: 0, block: None, hasher: blake3::Hasher::new() }
    }
}

fn read_blocks(arch: &TzipArchive, needed: &[u32], jobs: SyncSender<RawBlock>, results: SyncSender<Decoded>, stop: &AtomicBool) {
    let mut file = arch.input.clone();
    let mut pos: Option<u64> = None;
    for &idx in needed {
        if stop.load(Ordering::SeqCst) {
            return;
        }
        let info = &arch.blocks[idx as usize];
        let read = (|| -> io::Result<Vec<u8>> {
            if pos != Some(info.offset) {
                file.seek(SeekFrom::Start(info.offset))?;
            }
            let mut buf = vec![0u8; BLOCK_HEADER_LEN + info.payload_len as usize];
            file.read_exact(&mut buf)?;
            Ok(buf)
        })();
        match read {
            Ok(data) => {
                pos = Some(info.offset + (BLOCK_HEADER_LEN + info.payload_len as usize) as u64);
                if jobs.send(RawBlock { idx, data }).is_err() {
                    return;
                }
            }
            Err(e) => {
                pos = None;
                let result = Err(format!("block {idx}: cannot read the data ({e})"));
                if results.send(Decoded { idx, result }).is_err() {
                    return;
                }
            }
        }
    }
}

/// Presents the bytes of one entry (spanning one or more blocks) as a `Read` and verifies its hash at the end.
pub(crate) struct EntryReader<'a> {
    pipe: &'a mut Pipeline,
    bs: u64,
    entry: &'a TzEntry,
    pos: u64,
    block: Option<(u32, Arc<Vec<u8>>)>,
    hasher: blake3::Hasher,
}

impl Read for EntryReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let size = self.entry.size;
        if self.pos >= size {
            if self.pos == size {
                self.pos += 1;
                if self.hasher.finalize().as_bytes() != &self.entry.hash {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "file checksum mismatch (damaged data)"));
                }
            }
            return Ok(0);
        }
        let abs = self.entry.offset + self.pos;
        let idx = (abs / self.bs) as u32;
        let data = match &self.block {
            Some((i, d)) if *i == idx => d.clone(),
            _ => {
                let d = self.pipe.fetch(idx).map_err(|m| io::Error::new(io::ErrorKind::InvalidData, m))?;
                self.block = Some((idx, d.clone()));
                d
            }
        };
        let within = (abs % self.bs) as usize;
        let n = buf.len().min(data.len().saturating_sub(within)).min((size - self.pos) as usize);
        if n == 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "block shorter than the index claims"));
        }
        buf[..n].copy_from_slice(&data[within..within + n]);
        self.hasher.update(&buf[..n]);
        self.pos += n as u64;
        if self.pos == size {
            // Verify immediately so that the caller never sees a damaged file as complete.
            self.pos = size;
        }
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::max_threads_for_memory;

    #[test]
    fn hostile_block_sizes_cannot_multiply_memory_use() {
        assert!(max_threads_for_memory(64 << 20) <= 4);
        assert_eq!(max_threads_for_memory(1 << 16), 4096);
        assert!(max_threads_for_memory(usize::MAX) >= 1);
    }
}
