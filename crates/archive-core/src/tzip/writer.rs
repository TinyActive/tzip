//! Parallel TZIP writer: the calling thread reads the sources and cuts them into blocks, worker
//! threads hash/compress/encrypt the blocks, and one writer thread stores them in order.

use super::crypto::{self, Crypto};
use super::spec::*;
use crate::control::Tracker;
use crate::create::open_source;
use crate::entry::system_time_to_unix;
use crate::error::{ArchiveError, Result};
use crate::options::CreateOptions;
use crate::report::SkippedItem;
use crate::sources::{SourceItem, SourceKind};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::{Arc, Mutex};

pub(crate) struct WriteParams<'a> {
    pub block_log2: u8,
    pub zstd_level: i32,
    pub store: bool,
    pub threads: usize,
    pub password: Option<&'a str>,
    pub total_bytes: u64,
    pub long_range: bool,
}

pub(crate) struct WriteOutput {
    pub files: u64,
    pub dirs: u64,
    pub len: u64,
    pub threads: usize,
    pub warnings: Vec<String>,
}

struct Job {
    seq: u64,
    data: Vec<u8>,
}

struct Done {
    seq: u64,
    header: [u8; BLOCK_HEADER_LEN],
    payload: Vec<u8>,
    raw_len: u32,
}

#[derive(Default)]
struct Shared {
    abort: AtomicBool,
    error: Mutex<Option<ArchiveError>>,
}

impl Shared {
    fn fail(&self, e: ArchiveError) {
        let mut g = self.error.lock().unwrap_or_else(|p| p.into_inner());
        g.get_or_insert(e);
        self.abort.store(true, Ordering::SeqCst);
    }
    fn aborted(&self) -> bool {
        self.abort.load(Ordering::SeqCst)
    }
    fn take_error(&self) -> Option<ArchiveError> {
        self.error.lock().unwrap_or_else(|p| p.into_inner()).take()
    }
}

/// Rough per-worker memory of a zstd compression context at `level`.
fn zstd_context_bytes(level: i32) -> usize {
    match level {
        ..=3 => 16 << 20,
        4..=12 => 64 << 20,
        _ => 256 << 20,
    }
}

const MEMORY_BUDGET: usize = 1536 << 20;

pub(crate) fn plan_threads(requested: usize, block_size: usize, ctx_bytes: usize, total_bytes: u64) -> usize {
    let blocks = total_bytes.div_ceil(block_size as u64).max(1) as usize;
    let n = if requested > 0 {
        requested.min(64)
    } else {
        let avail = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).min(64);
        avail.min((MEMORY_BUDGET / (block_size * 3 + ctx_bytes)).max(1))
    };
    n.clamp(1, blocks)
}

struct BlockSplitter {
    tx: Option<SyncSender<Job>>,
    shared: Arc<Shared>,
    block_size: usize,
    buf: Vec<u8>,
    seq: u64,
    total: u64,
    hasher: Option<blake3::Hasher>,
}

impl BlockSplitter {
    fn send(&mut self, data: Vec<u8>) -> io::Result<()> {
        let job = Job { seq: self.seq, data };
        self.seq += 1;
        let aborted = || io::Error::other("the compression pipeline stopped");
        if self.shared.aborted() {
            return Err(aborted());
        }
        self.tx.as_ref().ok_or_else(aborted)?.send(job).map_err(|_| aborted())
    }

    fn start_file(&mut self) {
        self.hasher = Some(blake3::Hasher::new());
    }

    fn end_file(&mut self) -> [u8; 32] {
        self.hasher.take().map(|h| *h.finalize().as_bytes()).unwrap_or_default()
    }

    fn finish(&mut self) -> io::Result<()> {
        if !self.buf.is_empty() {
            let data = std::mem::take(&mut self.buf);
            self.send(data)?;
        }
        self.tx = None;
        Ok(())
    }
}

impl Write for BlockSplitter {
    fn write(&mut self, mut data: &[u8]) -> io::Result<usize> {
        let n = data.len();
        if let Some(h) = &mut self.hasher {
            h.update(data);
        }
        self.total += n as u64;
        while !data.is_empty() {
            if self.buf.capacity() == 0 {
                self.buf = Vec::with_capacity(self.block_size);
            }
            let take = (self.block_size - self.buf.len()).min(data.len());
            self.buf.extend_from_slice(&data[..take]);
            data = &data[take..];
            if self.buf.len() == self.block_size {
                let full = std::mem::take(&mut self.buf);
                self.send(full)?;
            }
        }
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct WorkerCfg<'a> {
    store: bool,
    level: i32,
    long_range: bool,
    crypto: Option<&'a Crypto>,
}

struct Encoders {
    main: zstd::bulk::Compressor<'static>,
    /// Cheap compressor used to spot blocks that the main (slow) one could not shrink anyway.
    probe: Option<zstd::bulk::Compressor<'static>>,
}

fn encoders(cfg: &WorkerCfg<'_>) -> io::Result<Encoders> {
    let mut main = zstd::bulk::Compressor::new(cfg.level)?;
    main.include_checksum(true)?;
    if cfg.long_range {
        main.set_parameter(zstd::zstd_safe::CParameter::EnableLongDistanceMatching(true))?;
    }
    let probe = if cfg.level >= super::PROBE_MIN_LEVEL { Some(zstd::bulk::Compressor::new(1)?) } else { None };
    Ok(Encoders { main, probe })
}

fn incompressible(compressed: usize, raw: usize) -> bool {
    (compressed as u64) * 100 >= (raw as u64) * 95
}

fn worker(rx: &Mutex<Receiver<Job>>, tx: SyncSender<Done>, sh: &Shared, cfg: &WorkerCfg<'_>) {
    let mut enc = None;
    if !cfg.store {
        match encoders(cfg) {
            Ok(e) => enc = Some(e),
            Err(e) => {
                sh.fail(ArchiveError::io("cannot initialise zstd encoder", e));
                return;
            }
        }
    }
    loop {
        let job = rx.lock().unwrap_or_else(|p| p.into_inner()).recv();
        let Ok(job) = job else { break };
        if sh.aborted() {
            continue;
        }
        match process(job, enc.as_mut(), cfg) {
            Ok(d) => {
                if tx.send(d).is_err() {
                    break;
                }
            }
            Err(e) => sh.fail(e),
        }
    }
}

fn process(job: Job, enc: Option<&mut Encoders>, cfg: &WorkerCfg<'_>) -> Result<Done> {
    let raw_len = job.data.len() as u32;
    let hash = hash16(&job.data);
    let zerr = |e| ArchiveError::io("zstd compression failed", e);
    let (mut flags, mut payload) = match enc {
        Some(enc) => {
            let skip = match &mut enc.probe {
                Some(p) => incompressible(p.compress(&job.data).map_err(zerr)?.len(), job.data.len()),
                None => false,
            };
            let z = if skip { None } else { Some(enc.main.compress(&job.data).map_err(zerr)?) };
            match z {
                Some(z) if !incompressible(z.len(), job.data.len()) => (0, z),
                _ => (BLOCK_STORED, job.data),
            }
        }
        None => (BLOCK_STORED, job.data),
    };
    let mut stored_hash = hash;
    if let Some(cr) = cfg.crypto {
        flags |= BLOCK_ENCRYPTED;
        payload = cr.seal_block(job.seq, raw_len, flags, &payload)?;
        stored_hash = [0u8; 16];
    }
    let header = BlockHeader { flags, raw_len, payload_len: payload.len() as u32, hash: stored_hash }.encode();
    Ok(Done { seq: job.seq, header, payload, raw_len })
}

fn writer_thread(mut w: BufWriter<File>, rx: Receiver<Done>, sh: &Shared, start: u64) -> (BufWriter<File>, Vec<BlockInfo>, u64) {
    let mut pending: BTreeMap<u64, Done> = BTreeMap::new();
    let mut next = 0u64;
    let mut pos = start;
    let mut infos = Vec::new();
    for d in rx {
        if sh.aborted() {
            continue;
        }
        pending.insert(d.seq, d);
        while let Some(d) = pending.remove(&next) {
            if let Err(e) = w.write_all(&d.header).and_then(|_| w.write_all(&d.payload)) {
                sh.fail(ArchiveError::io("cannot write the archive", e));
                break;
            }
            infos.push(BlockInfo { offset: pos, payload_len: d.payload.len() as u32, raw_len: d.raw_len });
            pos += (BLOCK_HEADER_LEN + d.payload.len()) as u64;
            next += 1;
        }
    }
    (w, infos, pos)
}

fn build_header(p: &WriteParams<'_>) -> Result<(Header, Option<Crypto>)> {
    let mut h = Header {
        flags: 0,
        codec: if p.store { CODEC_STORE } else { CODEC_ZSTD },
        level: if p.store { 0 } else { p.zstd_level.clamp(0, 127) as i8 },
        block_log2: p.block_log2,
        file_id: if p.password.is_some() { crypto::random()? } else { [0; 16] },
        salt: [0; 16],
        m_cost: 0,
        t_cost: 0,
        p_cost: 0,
        key_check: [0; 32],
    };
    let crypto = match p.password {
        Some(pw) => {
            h.flags |= FLAG_ENCRYPTED;
            h.salt = crypto::random()?;
            h.m_cost = crypto::DEFAULT_M_COST_KIB;
            h.t_cost = crypto::DEFAULT_T_COST;
            h.p_cost = crypto::DEFAULT_P_COST;
            Some(Crypto::create(pw, &mut h)?)
        }
        None => None,
    };
    Ok((h, crypto))
}

type Produced = (Vec<TzEntry>, u64, u64, Vec<String>);

fn produce(
    items: &[SourceItem],
    opts: &CreateOptions,
    splitter: &mut BlockSplitter,
    tracker: &mut Tracker<'_>,
    skipped: &mut Vec<SkippedItem>,
) -> Result<Produced> {
    let (mut files, mut dirs) = (0u64, 0u64);
    let mut entries = Vec::with_capacity(items.len());
    let mut warnings = Vec::new();
    for item in items {
        tracker.begin_entry(&item.name)?;
        let mtime = item.mtime.map(system_time_to_unix);
        match item.kind {
            SourceKind::Dir => {
                entries.push(TzEntry {
                    kind: TzKind::Dir,
                    path: item.name.clone(),
                    size: 0,
                    mtime,
                    mode: item.mode,
                    offset: splitter.total,
                    hash: [0; 32],
                });
                dirs += 1;
            }
            SourceKind::File => {
                let Some(mut f) = open_source(item, opts.on_unreadable, skipped)? else {
                    tracker.finish_entry();
                    continue;
                };
                let offset = splitter.total;
                splitter.start_file();
                let copied = tracker.copy(&mut f, splitter, |_| Ok(()));
                let hash = splitter.end_file();
                let size = copied?;
                if size != item.size {
                    warnings.push(format!(
                        "{}: the file changed while it was being archived ({} bytes expected, {size} read)",
                        item.name, item.size
                    ));
                }
                entries.push(TzEntry { kind: TzKind::File, path: item.name.clone(), size, mtime, mode: item.mode, offset, hash });
                files += 1;
            }
        }
        tracker.finish_entry();
    }
    splitter.finish().map_err(|e| ArchiveError::io("cannot finish the compression pipeline", e))?;
    Ok((entries, files, dirs, warnings))
}

pub(crate) fn write_tzip(
    mut writer: BufWriter<File>,
    items: &[SourceItem],
    opts: &CreateOptions,
    p: &WriteParams<'_>,
    tracker: &mut Tracker<'_>,
    skipped: &mut Vec<SkippedItem>,
) -> Result<WriteOutput> {
    let block_size = 1usize << p.block_log2;
    let (header, crypto) = build_header(p)?;
    writer.write_all(&header.encode()).map_err(|e| ArchiveError::io("cannot write the archive", e))?;
    let ctx = if p.store { 0 } else { zstd_context_bytes(p.zstd_level) };
    let threads = plan_threads(p.threads, block_size, ctx, p.total_bytes);
    let shared = Arc::new(Shared::default());
    let cfg = WorkerCfg { store: p.store, level: p.zstd_level, long_range: p.long_range, crypto: crypto.as_ref() };

    let (job_tx, job_rx) = sync_channel::<Job>(threads * 2);
    let (done_tx, done_rx) = sync_channel::<Done>(threads * 2);
    let job_rx = Arc::new(Mutex::new(job_rx));

    let scoped = std::thread::scope(|s| {
        let sh = &*shared;
        let cfg = &cfg;
        let wh = s.spawn(move || writer_thread(writer, done_rx, sh, HEADER_LEN as u64));
        for _ in 0..threads {
            let rx = job_rx.clone();
            let tx = done_tx.clone();
            s.spawn(move || worker(&rx, tx, sh, cfg));
        }
        drop(done_tx);
        drop(job_rx);
        let mut splitter =
            BlockSplitter { tx: Some(job_tx), shared: shared.clone(), block_size, buf: Vec::new(), seq: 0, total: 0, hasher: None };
        let res = produce(items, opts, &mut splitter, tracker, skipped);
        if res.is_err() {
            shared.abort.store(true, Ordering::SeqCst);
        }
        drop(splitter);
        let out = wh.join().map_err(|_| ArchiveError::Io { context: "writer thread".into(), source: io::Error::other("panic") });
        (res, out)
    });
    let (res, out) = scoped;
    if let Some(e) = shared.take_error() {
        return Err(e);
    }
    let (entries, files, dirs, warnings) = res?;
    let (mut w, blocks, pos) = out?;

    let total_raw: u64 = entries.last().map(|e| e.offset + e.size).unwrap_or(0);
    let plain = encode_index(&entries, &blocks);
    let mut blob = if p.store {
        plain.clone()
    } else {
        zstd::bulk::compress(&plain, 3).map_err(|e| ArchiveError::io("cannot compress the index", e))?
    };
    if let Some(cr) = &crypto {
        blob = cr.seal_index(&blob)?;
    }
    let footer = Footer {
        index_offset: pos,
        index_len: blob.len() as u64,
        index2_offset: pos + blob.len() as u64,
        index_plain_len: plain.len() as u64,
        index_hash: hash16(&blob),
        total_raw,
        block_count: blocks.len() as u64,
        entry_count: entries.len() as u64,
    };
    let wr = |e| ArchiveError::io("cannot write the archive", e);
    w.write_all(&blob).map_err(wr)?;
    w.write_all(&blob).map_err(wr)?;
    w.write_all(&footer.encode()).map_err(wr)?;
    w.flush().map_err(wr)?;
    let len = crate::create::finish_file(w)?;
    Ok(WriteOutput { files, dirs, len, threads, warnings })
}
