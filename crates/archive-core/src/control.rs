use crate::error::{ArchiveError, Result};
use serde::Serialize;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const BUF_SIZE: usize = 256 * 1024;
const EMIT_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Default)]
pub struct CancellationToken(Arc<AtomicBool>);

impl CancellationToken {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    Create,
    List,
    Extract,
    Test,
    Compress,
    Decompress,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Scanning,
    Running,
    /// Reading the finished archive back to check it before it is saved.
    Verifying,
    Finished,
}

#[derive(Debug, Clone, Serialize)]
pub struct Progress {
    pub operation: Operation,
    pub phase: Phase,
    pub current: Option<String>,
    pub entries_done: u64,
    pub entries_total: Option<u64>,
    pub bytes_done: u64,
    pub bytes_total: Option<u64>,
    /// Reliable completion fraction in `0.0..=1.0`, or `None` when it cannot be determined.
    pub fraction: Option<f64>,
    pub speed_bps: f64,
    pub eta_secs: Option<f64>,
    pub elapsed_secs: f64,
}

#[derive(Debug, Clone)]
pub struct ConflictInfo {
    pub entry: String,
    pub target: PathBuf,
    pub existing_size: u64,
    pub new_size: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resolution {
    Skip,
    Overwrite,
    Rename,
    SkipAll,
    OverwriteAll,
    RenameAll,
    Cancel,
}

pub type ProgressCallback = Arc<dyn Fn(&Progress) + Send + Sync>;
pub type ConflictCallback = Arc<dyn Fn(&ConflictInfo) -> Resolution + Send + Sync>;

/// Runtime hooks for a running operation: cancellation, progress and conflict prompts.
#[derive(Clone, Default)]
pub struct Control {
    pub cancel: CancellationToken,
    pub on_progress: Option<ProgressCallback>,
    pub on_conflict: Option<ConflictCallback>,
    /// Minimum time between progress callbacks (default 100 ms); `Duration::ZERO` reports every chunk.
    pub progress_interval: Option<Duration>,
}

impl Control {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn with_progress_interval(mut self, interval: Duration) -> Self {
        self.progress_interval = Some(interval);
        self
    }
    pub fn with_cancel(mut self, token: CancellationToken) -> Self {
        self.cancel = token;
        self
    }
    pub fn with_progress(mut self, f: impl Fn(&Progress) + Send + Sync + 'static) -> Self {
        self.on_progress = Some(Arc::new(f));
        self
    }
    pub fn with_conflict_handler(mut self, f: impl Fn(&ConflictInfo) -> Resolution + Send + Sync + 'static) -> Self {
        self.on_conflict = Some(Arc::new(f));
        self
    }
    pub fn check_cancelled(&self) -> Result<()> {
        if self.cancel.is_cancelled() {
            Err(ArchiveError::Cancelled)
        } else {
            Ok(())
        }
    }
}

pub(crate) struct InputProgress {
    pub pos: Arc<AtomicU64>,
    pub total: u64,
}

pub(crate) struct Tracker<'a> {
    pub ctl: &'a Control,
    op: Operation,
    started: Instant,
    last_emit: Option<Instant>,
    sample: (Instant, u64),
    speed: f64,
    pub entries_done: u64,
    pub entries_total: Option<u64>,
    pub bytes_done: u64,
    pub bytes_total: Option<u64>,
    current: Option<String>,
    input: Option<InputProgress>,
    buf: Vec<u8>,
    pub read_errors_are_corruption: bool,
}

impl<'a> Tracker<'a> {
    pub fn new(ctl: &'a Control, op: Operation) -> Self {
        let now = Instant::now();
        Self {
            ctl,
            op,
            started: now,
            last_emit: None,
            sample: (now, 0),
            speed: 0.0,
            entries_done: 0,
            entries_total: None,
            bytes_done: 0,
            bytes_total: None,
            current: None,
            input: None,
            buf: Vec::new(),
            read_errors_are_corruption: false,
        }
    }

    pub fn with_totals(mut self, entries: Option<u64>, bytes: Option<u64>) -> Self {
        self.entries_total = entries;
        self.bytes_total = bytes;
        self
    }

    pub fn with_input(mut self, input: InputProgress) -> Self {
        self.input = Some(input);
        self
    }

    pub fn set_input(&mut self, input: InputProgress) {
        self.input = Some(input);
    }

    pub fn set_totals(&mut self, entries: Option<u64>, bytes: Option<u64>) {
        self.entries_total = entries;
        self.bytes_total = bytes;
    }

    pub fn snapshot(&self, phase: Phase) -> Progress {
        let elapsed = self.started.elapsed().as_secs_f64();
        let fraction = match (self.bytes_total, &self.input) {
            (Some(t), _) if t > 0 => Some((self.bytes_done as f64 / t as f64).min(1.0)),
            (_, Some(i)) if i.total > 0 => Some((i.pos.load(Ordering::Relaxed) as f64 / i.total as f64).min(1.0)),
            (Some(0), _) | (None, None) => match self.entries_total {
                Some(t) if t > 0 => Some((self.entries_done as f64 / t as f64).min(1.0)),
                Some(_) => Some(1.0),
                None => None,
            },
            _ => None,
        };
        let eta = match (fraction, phase) {
            (_, Phase::Finished) => Some(0.0),
            (Some(f), _) if f > 0.02 && f < 1.0 && elapsed > 1.0 => Some(elapsed * (1.0 - f) / f),
            _ => None,
        };
        Progress {
            operation: self.op,
            phase,
            current: self.current.clone(),
            entries_done: self.entries_done,
            entries_total: self.entries_total,
            bytes_done: self.bytes_done,
            bytes_total: self.bytes_total,
            fraction: if phase == Phase::Finished { Some(1.0) } else { fraction },
            speed_bps: self.speed,
            eta_secs: eta,
            elapsed_secs: elapsed,
        }
    }

    pub fn emit(&mut self, phase: Phase, force: bool) {
        let Some(cb) = self.ctl.on_progress.clone() else { return };
        let now = Instant::now();
        let interval = self.ctl.progress_interval.unwrap_or(EMIT_INTERVAL);
        if !force && self.last_emit.is_some_and(|t| now.duration_since(t) < interval) {
            return;
        }
        let dt = now.duration_since(self.sample.0).as_secs_f64();
        if dt >= 0.25 || self.last_emit.is_none() {
            let inst = (self.bytes_done - self.sample.1) as f64 / dt.max(1e-6);
            self.speed = if self.speed == 0.0 { inst } else { self.speed * 0.6 + inst * 0.4 };
            self.sample = (now, self.bytes_done);
        }
        self.last_emit = Some(now);
        cb(&self.snapshot(phase));
    }

    pub fn check_cancelled(&self) -> Result<()> {
        self.ctl.check_cancelled()
    }

    pub fn begin_entry(&mut self, name: &str) -> Result<()> {
        self.check_cancelled()?;
        self.current = Some(name.to_string());
        self.emit(Phase::Running, false);
        Ok(())
    }

    pub fn finish_entry(&mut self) {
        self.entries_done += 1;
        self.emit(Phase::Running, false);
    }

    pub fn add_bytes(&mut self, n: u64) -> Result<()> {
        self.bytes_done += n;
        self.check_cancelled()?;
        self.emit(Phase::Running, false);
        Ok(())
    }

    pub fn finish(mut self) {
        self.emit(Phase::Finished, true);
    }

    pub fn start(&mut self) {
        self.emit(Phase::Running, true);
    }

    /// Copies all of `r` into `w`, reporting progress and honouring cancellation.
    /// `on_chunk` is called with the size of every chunk before it is written.
    pub fn copy<R: Read + ?Sized, W: Write + ?Sized>(
        &mut self,
        r: &mut R,
        w: &mut W,
        mut on_chunk: impl FnMut(u64) -> Result<()>,
    ) -> Result<u64> {
        let mut buf = std::mem::take(&mut self.buf);
        if buf.is_empty() {
            buf.resize(BUF_SIZE, 0);
        }
        let result = (|| {
            let mut total = 0u64;
            loop {
                let n = match r.read(&mut buf) {
                    Ok(0) => return Ok(total),
                    Ok(n) => n,
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(e) if self.read_errors_are_corruption => return Err(ArchiveError::Corrupt(e.to_string())),
                    Err(e) => return Err(ArchiveError::io("read error", e)),
                };
                on_chunk(n as u64)?;
                w.write_all(&buf[..n]).map_err(|e| ArchiveError::io("write error", e))?;
                total += n as u64;
                self.add_bytes(n as u64)?;
            }
        })();
        self.buf = buf;
        result
    }
}

pub(crate) struct CountingReader<R> {
    inner: R,
    pos: Arc<AtomicU64>,
}

impl<R> CountingReader<R> {
    pub fn new(inner: R) -> (Self, Arc<AtomicU64>) {
        let pos = Arc::new(AtomicU64::new(0));
        (Self { inner, pos: pos.clone() }, pos)
    }
}

impl<R: Read> Read for CountingReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.pos.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

/// Wraps a reader so that every read checks cancellation (used for sources that are
/// consumed by third-party code such as the tar builder).
pub(crate) struct TrackedReader<'a, 'b, R> {
    pub inner: R,
    pub tracker: &'b mut Tracker<'a>,
    pub error: Option<ArchiveError>,
}

impl<R: Read> Read for TrackedReader<'_, '_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if let Err(e) = self.tracker.check_cancelled() {
            self.error = Some(e);
            return Err(std::io::Error::other("cancelled"));
        }
        let n = self.inner.read(buf)?;
        if n > 0 {
            if let Err(e) = self.tracker.add_bytes(n as u64) {
                self.error = Some(e);
                return Err(std::io::Error::other("cancelled"));
            }
        }
        Ok(n)
    }
}
