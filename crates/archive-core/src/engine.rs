//! Shared reading engine used by list, test and extract.

use crate::codec::decoder;
use crate::control::{ConflictInfo, Control, CountingReader, InputProgress, Operation, Resolution, Tracker};
use crate::entry::{unix_to_system_time, zip_datetime_to_unix, ArchiveEntry, EntryKind};
use crate::error::{ArchiveError, Result};
use crate::format::{ArchiveFormat, Codec};
use crate::fsutil::{absolute, is_link_like, unique_rename};
use crate::options::{ExtractOptions, OverwritePolicy, SafetyLimits, Secret};
use crate::report::{FailedItem, SkippedItem};
use crate::safe_path::{normalize_name, sanitize_entry_path};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::SystemTime;
use tempfile::NamedTempFile;

pub(crate) enum Mode {
    List,
    Test,
    Extract(Box<ExtractState>),
}

pub(crate) struct ExtractState {
    opts: ExtractOptions,
    root: PathBuf,
    root_ready: bool,
    policy: OverwritePolicy,
    dir_times: Vec<(PathBuf, SystemTime)>,
}

impl ExtractState {
    pub fn new(opts: &ExtractOptions) -> Self {
        Self { root: absolute(&opts.output_dir), opts: opts.clone(), root_ready: false, policy: opts.overwrite, dir_times: Vec::new() }
    }
}

struct Selector {
    raw: String,
    glob: Option<glob::Pattern>,
}

impl Selector {
    fn new(s: &str) -> Self {
        let raw = normalize_name(s).trim_start_matches("./").to_string();
        Self { glob: glob::Pattern::new(&raw).ok(), raw }
    }

    fn matches(&self, path: &str) -> bool {
        if path == self.raw || (path.len() > self.raw.len() && path.starts_with(&self.raw) && path.as_bytes()[self.raw.len()] == b'/') {
            return true;
        }
        let m = glob::MatchOptions { case_sensitive: true, require_literal_separator: false, require_literal_leading_dot: false };
        self.glob.as_ref().is_some_and(|g| g.matches_with(path, m))
    }
}

struct LimitState {
    limits: SafetyLimits,
    total: u64,
    tail: u64,
    entry: u64,
    entry_compressed: Option<u64>,
    input: Option<Arc<AtomicU64>>,
}

const MAX_TAIL: u64 = 16 * 1024 * 1024;

impl LimitState {
    /// Bytes after the end-of-archive marker (padding); bounded separately from the content.
    fn account_tail(&mut self, n: u64) -> Result<()> {
        self.tail += n;
        if self.tail > MAX_TAIL {
            return Err(ArchiveError::limit("data after the end of the archive", MAX_TAIL));
        }
        let l = &self.limits;
        if l.max_ratio > 0 {
            if let Some(pos) = &self.input {
                let produced = self.total + self.tail;
                if produced >= l.ratio_min_bytes && produced / pos.load(Ordering::Relaxed).max(1) > l.max_ratio {
                    return Err(ArchiveError::limit("compression ratio", l.max_ratio));
                }
            }
        }
        Ok(())
    }

    fn account(&mut self, n: u64) -> Result<()> {
        let l = &self.limits;
        self.entry += n;
        self.total += n;
        if self.entry > l.max_entry_size {
            return Err(ArchiveError::limit("size of a single entry", l.max_entry_size));
        }
        if self.total > l.max_total_size {
            return Err(ArchiveError::limit("total uncompressed size", l.max_total_size));
        }
        if l.max_ratio > 0 {
            if let Some(c) = self.entry_compressed {
                if self.entry >= l.ratio_min_bytes && self.entry / c.max(1) > l.max_ratio {
                    return Err(ArchiveError::limit("compression ratio of an entry", l.max_ratio));
                }
            }
            if let Some(pos) = &self.input {
                if self.total >= l.ratio_min_bytes && self.total / pos.load(Ordering::Relaxed).max(1) > l.max_ratio {
                    return Err(ArchiveError::limit("compression ratio", l.max_ratio));
                }
            }
        }
        Ok(())
    }
}

pub(crate) enum Action {
    Skip,
    Data(Option<FilePlan>),
}

pub(crate) struct FilePlan {
    target: PathBuf,
    overwrite: bool,
    mtime: Option<SystemTime>,
    mode: Option<u32>,
}

#[derive(Default)]
pub(crate) struct Output {
    pub entries: Vec<ArchiveEntry>,
    pub files: u64,
    pub dirs: u64,
    pub bytes: u64,
    pub skipped: Vec<SkippedItem>,
    pub failed: Vec<FailedItem>,
    pub unsafe_entries: Vec<SkippedItem>,
}

pub(crate) struct Engine<'a> {
    mode: Mode,
    tracker: Tracker<'a>,
    lim: LimitState,
    strict_windows: bool,
    select: Vec<Selector>,
    exact: HashSet<String>,
    seen: u64,
    corrupt_is_fatal: bool,
    password: Option<Secret>,
    threads: usize,
    out: Output,
}

fn is_fatal(e: &ArchiveError) -> bool {
    matches!(
        e,
        ArchiveError::Cancelled | ArchiveError::LimitExceeded { .. } | ArchiveError::PasswordRequired | ArchiveError::InvalidPassword
    )
}

fn corrupt(e: io::Error) -> ArchiveError {
    ArchiveError::Corrupt(e.to_string())
}

impl<'a> Engine<'a> {
    pub fn new(ctl: &'a Control, op: Operation, mode: Mode, limits: &SafetyLimits, strict_windows: bool, select: &[String]) -> Self {
        let mut tracker = Tracker::new(ctl, op);
        tracker.read_errors_are_corruption = true;
        Self {
            mode,
            tracker,
            lim: LimitState { limits: limits.clone(), total: 0, tail: 0, entry: 0, entry_compressed: None, input: None },
            strict_windows,
            select: select.iter().filter(|s| !s.trim().is_empty()).map(|s| Selector::new(s)).collect(),
            exact: HashSet::new(),
            seen: 0,
            corrupt_is_fatal: false,
            password: None,
            threads: 0,
            out: Output::default(),
        }
    }

    pub fn with_password(mut self, password: Option<Secret>) -> Self {
        self.password = password;
        self
    }

    /// Worker threads for formats that decode in parallel (`0` = automatic).
    pub fn with_threads(mut self, threads: usize) -> Self {
        self.threads = threads;
        self
    }

    /// Exact entry paths (no pattern matching); a folder path selects everything below it.
    pub fn with_exact_paths(mut self, paths: &[String]) -> Self {
        self.exact = paths.iter().map(|p| normalize_name(p)).collect();
        self
    }

    fn is_selected(&self, path: &str) -> bool {
        if self.select.is_empty() && self.exact.is_empty() {
            return true;
        }
        self.select.iter().any(|s| s.matches(path))
            || self.exact.contains(path)
            || path.rmatch_indices('/').any(|(i, _)| self.exact.contains(&path[..i]))
    }

    fn classify(&self, e: &mut ArchiveEntry) {
        e.unsafe_reason =
            if e.path == "." { None } else { sanitize_entry_path(&e.path, self.strict_windows, self.lim.limits.max_depth).err() };
    }

    fn entry_error(&mut self, e: &ArchiveEntry, err: ArchiveError) -> Result<()> {
        if is_fatal(&err) || (self.corrupt_is_fatal && matches!(err, ArchiveError::Corrupt(_))) {
            return Err(err);
        }
        self.out.failed.push(FailedItem { path: e.path.clone(), error: err.to_info() });
        Ok(())
    }

    fn skip(&mut self, e: &ArchiveEntry, reason: impl Into<String>) {
        self.out.skipped.push(SkippedItem { path: e.path.clone(), reason: reason.into() });
    }

    /// Decides what to do with an entry. For files that need their data the driver must
    /// follow up with [`Engine::consume`].
    pub fn plan(&mut self, e: &mut ArchiveEntry) -> Result<Action> {
        self.tracker.check_cancelled()?;
        self.seen += 1;
        if self.seen > self.lim.limits.max_entries {
            return Err(ArchiveError::limit("number of entries", self.lim.limits.max_entries));
        }
        self.classify(e);
        if matches!(self.mode, Mode::List) {
            self.out.entries.push(e.clone());
            return Ok(Action::Skip);
        }
        if e.path == "." && e.kind == EntryKind::Dir {
            return Ok(Action::Skip);
        }
        if !self.is_selected(&e.path) {
            return Ok(Action::Skip);
        }
        if let Some(reason) = e.unsafe_reason.clone() {
            self.out.unsafe_entries.push(SkippedItem { path: e.path.clone(), reason: reason.clone() });
            if matches!(self.mode, Mode::Extract(_)) {
                self.out
                    .failed
                    .push(FailedItem { path: e.path.clone(), error: ArchiveError::UnsafePath { entry: e.path.clone(), reason }.to_info() });
                return Ok(Action::Skip);
            }
        }
        if e.size > self.lim.limits.max_entry_size {
            return Err(ArchiveError::limit("size of a single entry", self.lim.limits.max_entry_size));
        }
        match e.kind {
            EntryKind::Symlink | EntryKind::HardLink | EntryKind::Other => {
                if matches!(self.mode, Mode::Extract(_)) {
                    let what = match e.kind {
                        EntryKind::Symlink => "symbolic link",
                        EntryKind::HardLink => "hard link",
                        _ => "special file",
                    };
                    self.skip(e, format!("{what} (links and special files are never extracted)"));
                }
                Ok(Action::Skip)
            }
            EntryKind::Dir => {
                match self.plan_dir(e) {
                    Ok(()) => {}
                    Err(err) => self.entry_error(e, err)?,
                }
                Ok(Action::Skip)
            }
            EntryKind::File => {
                self.tracker.begin_entry(&e.path)?;
                self.lim.entry = 0;
                self.lim.entry_compressed = e.compressed_size;
                if matches!(self.mode, Mode::Test) {
                    return Ok(Action::Data(None));
                }
                match self.plan_file(e) {
                    Ok(Some(p)) => Ok(Action::Data(Some(p))),
                    Ok(None) => Ok(Action::Skip),
                    Err(err) => {
                        self.entry_error(e, err)?;
                        Ok(Action::Skip)
                    }
                }
            }
        }
    }

    fn components(&self, e: &ArchiveEntry) -> Result<Vec<String>> {
        sanitize_entry_path(&e.path, self.strict_windows, self.lim.limits.max_depth)
            .map_err(|reason| ArchiveError::UnsafePath { entry: e.path.clone(), reason })
    }

    fn state(&mut self) -> &mut ExtractState {
        match &mut self.mode {
            Mode::Extract(s) => s,
            _ => unreachable!("extract state requested outside of extraction"),
        }
    }

    fn ensure_root(&mut self) -> Result<PathBuf> {
        let st = self.state();
        if !st.root_ready {
            fs::create_dir_all(&st.root).map_err(|err| ArchiveError::io(format!("cannot create {}", st.root.display()), err))?;
            st.root_ready = true;
        }
        Ok(st.root.clone())
    }

    /// Creates the directories below the destination one component at a time, refusing to
    /// pass through symbolic links.
    fn ensure_dirs(&mut self, comps: &[String]) -> Result<PathBuf> {
        let mut cur = self.ensure_root()?;
        for c in comps {
            cur.push(c);
            match fs::symlink_metadata(&cur) {
                Ok(m) if is_link_like(&m) => {
                    return Err(ArchiveError::UnsafePath {
                        entry: cur.display().to_string(),
                        reason: "path passes through a symbolic link".into(),
                    })
                }
                Ok(m) if m.is_dir() => {}
                Ok(_) => {
                    return Err(ArchiveError::InvalidInput(format!("a file already exists where the folder {} is needed", cur.display())))
                }
                Err(err) if err.kind() == io::ErrorKind::NotFound => match fs::create_dir(&cur) {
                    Ok(()) => {}
                    Err(err)
                        if err.kind() == io::ErrorKind::AlreadyExists
                            && fs::symlink_metadata(&cur).is_ok_and(|m| m.is_dir() && !is_link_like(&m)) => {}
                    Err(err) => return Err(ArchiveError::io(format!("cannot create {}", cur.display()), err)),
                },
                Err(err) => return Err(ArchiveError::io(format!("cannot access {}", cur.display()), err)),
            }
        }
        Ok(cur)
    }

    fn plan_dir(&mut self, e: &ArchiveEntry) -> Result<()> {
        if !matches!(self.mode, Mode::Extract(_)) {
            self.out.dirs += 1;
            return Ok(());
        }
        let comps = self.components(e)?;
        let path = self.ensure_dirs(&comps)?;
        self.out.dirs += 1;
        let restore = self.state().opts.restore_timestamps;
        if let (true, Some(m)) = (restore, e.modified) {
            self.state().dir_times.push((path, unix_to_system_time(m)));
        }
        Ok(())
    }

    fn resolve_conflict(&mut self, e: &ArchiveEntry, target: &Path, existing: u64) -> Result<Resolution> {
        let policy = self.state().policy;
        Ok(match policy {
            OverwritePolicy::Skip => Resolution::Skip,
            OverwritePolicy::Overwrite => Resolution::Overwrite,
            OverwritePolicy::Rename => Resolution::Rename,
            OverwritePolicy::Ask => {
                let Some(cb) = self.tracker.ctl.on_conflict.clone() else { return Ok(Resolution::Skip) };
                let r = cb(&ConflictInfo {
                    entry: e.path.clone(),
                    target: target.to_path_buf(),
                    existing_size: existing,
                    new_size: Some(e.size),
                });
                match r {
                    Resolution::SkipAll => self.state().policy = OverwritePolicy::Skip,
                    Resolution::OverwriteAll => self.state().policy = OverwritePolicy::Overwrite,
                    Resolution::RenameAll => self.state().policy = OverwritePolicy::Rename,
                    Resolution::Cancel => return Err(ArchiveError::Cancelled),
                    _ => {}
                }
                r
            }
        })
    }

    fn plan_file(&mut self, e: &ArchiveEntry) -> Result<Option<FilePlan>> {
        let comps = self.components(e)?;
        let (name, parents) = comps.split_last().expect("sanitized paths are never empty");
        let dir = self.ensure_dirs(parents)?;
        let mut target = dir.join(name);
        let mut overwrite = false;
        match fs::symlink_metadata(&target) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(ArchiveError::io(format!("cannot access {}", target.display()), err)),
            Ok(m) if m.is_dir() && !is_link_like(&m) => {
                return Err(ArchiveError::InvalidInput(format!("a folder named {} already exists", target.display())))
            }
            Ok(m) => match self.resolve_conflict(e, &target, m.len())? {
                Resolution::Skip | Resolution::SkipAll => {
                    self.skip(e, "file already exists");
                    return Ok(None);
                }
                Resolution::Overwrite | Resolution::OverwriteAll => overwrite = true,
                Resolution::Rename | Resolution::RenameAll => target = unique_rename(&target)?,
                Resolution::Cancel => return Err(ArchiveError::Cancelled),
            },
        }
        Ok(Some(FilePlan { target, overwrite, mtime: e.modified.map(unix_to_system_time), mode: e.mode }))
    }

    /// Reads the data of a planned file (writing it for extraction, discarding it for tests).
    pub fn consume(&mut self, e: &ArchiveEntry, plan: Option<FilePlan>, r: &mut dyn Read) -> Result<()> {
        let res = self.consume_inner(e, plan, r);
        self.tracker.finish_entry();
        match res {
            Ok(()) => Ok(()),
            Err(err) => self.entry_error(e, err),
        }
    }

    fn consume_inner(&mut self, e: &ArchiveEntry, plan: Option<FilePlan>, r: &mut dyn Read) -> Result<()> {
        let Engine { tracker, lim, mode, out, .. } = self;
        let Some(plan) = plan else {
            let n = tracker.copy(r, &mut io::sink(), |n| lim.account(n))?;
            out.files += 1;
            out.bytes += n;
            return Ok(());
        };
        let Mode::Extract(st) = mode else { unreachable!() };
        let parent = plan.target.parent().unwrap_or_else(|| Path::new("."));
        let mut tmp = NamedTempFile::new_in(parent)
            .map_err(|err| ArchiveError::io(format!("cannot create a temporary file in {}", parent.display()), err))?;
        let n = {
            let mut w = BufWriter::with_capacity(256 * 1024, tmp.as_file_mut());
            let n = tracker.copy(r, &mut w, |n| lim.account(n))?;
            w.flush().map_err(|err| ArchiveError::io(format!("cannot write {}", plan.target.display()), err))?;
            n
        };
        if st.opts.restore_timestamps {
            if let Some(t) = plan.mtime {
                let _ = tmp.as_file().set_modified(t);
            }
        }
        apply_mode(tmp.path(), plan.mode, st.opts.restore_permissions);
        let ctx = || format!("cannot write {}", plan.target.display());
        if plan.overwrite {
            tmp.persist(&plan.target).map_err(|err| ArchiveError::io(ctx(), err.error))?;
        } else if let Err(err) = tmp.persist_noclobber(&plan.target) {
            if err.error.kind() == io::ErrorKind::AlreadyExists {
                out.skipped.push(SkippedItem { path: e.path.clone(), reason: "file was created by another process".into() });
                return Ok(());
            }
            return Err(ArchiveError::io(ctx(), err.error));
        }
        out.files += 1;
        out.bytes += n;
        Ok(())
    }

    fn finish(mut self) -> Result<Output> {
        if let Mode::Extract(st) = &mut self.mode {
            for (p, t) in st.dir_times.iter().rev() {
                set_dir_mtime(p, *t);
            }
        }
        self.tracker.finish();
        Ok(self.out)
    }

    // ----- drivers -----

    pub fn run(mut self, path: &Path, format: ArchiveFormat) -> Result<Output> {
        match format {
            ArchiveFormat::Zip => self.run_zip(path)?,
            ArchiveFormat::Tzip => self.run_tzip(path)?,
            f if f.is_tar() => self.run_tar(path, f.codec())?,
            f => self.run_stream(path, f.codec())?,
        }
        self.finish()
    }

    fn run_zip(&mut self, path: &Path) -> Result<()> {
        use zip::read::ZipReadOptions;
        let zerr = |e| ArchiveError::from_zip(e, "cannot read ZIP archive");
        let file = File::open(path).map_err(|e| ArchiveError::io(format!("cannot open {}", path.display()), e))?;
        let mut archive = zip::ZipArchive::new(BufReader::with_capacity(64 * 1024, file)).map_err(zerr)?;
        let n = archive.len();
        if n as u64 > self.lim.limits.max_entries {
            return Err(ArchiveError::limit("number of entries", self.lim.limits.max_entries));
        }
        let mut metas = Vec::with_capacity(n);
        for i in 0..n {
            let f = archive.by_index_raw(i).map_err(zerr)?;
            metas.push(zip_entry(&f));
        }
        let (mut count, mut bytes) = (0u64, 0u64);
        for m in metas.iter_mut() {
            self.classify(m);
            if self.is_selected(&m.path) && m.unsafe_reason.is_none() && m.kind != EntryKind::Other {
                count += 1;
                bytes += m.size;
            }
        }
        self.tracker.set_totals(Some(count), Some(bytes));
        self.tracker.start();
        let consumed = Arc::new(AtomicU64::new(0));
        self.lim.input = Some(consumed.clone());
        let password = self.password.clone().filter(|p| !p.expose().is_empty());
        for (i, e) in metas.iter_mut().enumerate() {
            let Action::Data(plan) = self.plan(e)? else { continue };
            consumed.fetch_add(e.compressed_size.unwrap_or(0), Ordering::Relaxed);
            let opts = ZipReadOptions::new().password(password.as_ref().map(|p| p.expose().as_bytes()));
            match archive.by_index_with_options(i, opts) {
                Ok(mut zf) => self.consume(e, plan, &mut zf)?,
                Err(err) => self.entry_error(e, zerr(err))?,
            }
        }
        Ok(())
    }

    fn run_tzip(&mut self, path: &Path) -> Result<()> {
        let arch = crate::tzip::TzipArchive::open(path, self.password.as_ref())?;
        if arch.entries.len() as u64 > self.lim.limits.max_entries {
            return Err(ArchiveError::limit("number of entries", self.lim.limits.max_entries));
        }
        let mut metas = arch.archive_entries();
        let listing = matches!(self.mode, Mode::List);
        let (mut count, mut bytes) = (0u64, 0u64);
        let mut needed: Vec<u32> = Vec::new();
        for (i, m) in metas.iter_mut().enumerate() {
            self.classify(m);
            if !self.is_selected(&m.path) {
                continue;
            }
            let safe = m.unsafe_reason.is_none();
            if safe {
                count += 1;
                bytes += m.size;
            }
            if safe || matches!(self.mode, Mode::Test) {
                if let Some((first, last)) = arch.block_range(&arch.entries[i]) {
                    let from = needed.last().map_or(first, |l| first.max(*l + 1));
                    needed.extend(from..=last);
                }
            }
        }
        self.tracker.set_totals(Some(count), Some(bytes));
        self.tracker.start();
        let consumed = Arc::new(AtomicU64::new(0));
        self.lim.input = Some(consumed.clone());
        if listing {
            for e in metas.iter_mut() {
                self.plan(e)?;
            }
            return Ok(());
        }
        let threads = self.threads;
        std::thread::scope(|s| {
            let mut pipe = crate::tzip::Pipeline::start(s, &arch, needed, threads, consumed);
            for (i, e) in metas.iter_mut().enumerate() {
                let Action::Data(plan) = self.plan(e)? else { continue };
                let mut reader = pipe.entry_reader(&arch, &arch.entries[i]);
                self.consume(e, plan, &mut reader)?;
            }
            Ok(())
        })
    }

    fn run_tar(&mut self, path: &Path, codec: Codec) -> Result<()> {
        self.corrupt_is_fatal = true;
        let file = File::open(path).map_err(|e| ArchiveError::io(format!("cannot open {}", path.display()), e))?;
        let total = file.metadata().map(|m| m.len()).unwrap_or(0);
        let (counting, pos) = CountingReader::new(BufReader::with_capacity(64 * 1024, file));
        self.tracker.set_input(InputProgress { pos: pos.clone(), total });
        self.lim.input = Some(pos);
        self.tracker.start();
        let mut dec = decoder(codec, counting)?;
        {
            let mut archive = tar::Archive::new(&mut dec);
            for entry in archive.entries().map_err(corrupt)? {
                let mut entry = entry.map_err(corrupt)?;
                let Some(mut e) = tar_entry(&mut entry) else { continue };
                if let Action::Data(plan) = self.plan(&mut e)? {
                    self.consume(&e, plan, &mut entry)?;
                }
            }
        }
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            self.tracker.check_cancelled()?;
            match dec.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    self.lim.account_tail(n as u64)?;
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(corrupt(e)),
            }
        }
        Ok(())
    }

    fn run_stream(&mut self, path: &Path, codec: Codec) -> Result<()> {
        self.corrupt_is_fatal = true;
        let file = File::open(path).map_err(|e| ArchiveError::io(format!("cannot open {}", path.display()), e))?;
        let total = file.metadata().map(|m| m.len()).unwrap_or(0);
        let (counting, pos) = CountingReader::new(file);
        self.tracker.set_input(InputProgress { pos: pos.clone(), total });
        self.lim.input = Some(pos);
        self.tracker.set_totals(Some(1), None);
        self.tracker.start();
        let mut dec = decoder(codec, counting)?;
        let name = crate::stream::default_decompress_output(path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "data".into());
        let mut e = ArchiveEntry {
            path: name,
            kind: EntryKind::File,
            size: 0,
            compressed_size: Some(total),
            modified: None,
            mode: None,
            crc32: None,
            encrypted: false,
            link_target: None,
            unsafe_reason: None,
        };
        if matches!(self.mode, Mode::List) {
            self.seen += 1;
            self.lim.entry = 0;
            e.size = self.tracker.copy(&mut dec, &mut io::sink(), |n| self.lim.account(n))?;
            self.out.entries.push(e);
            return Ok(());
        }
        if let Action::Data(plan) = self.plan(&mut e)? {
            self.consume(&e, plan, &mut dec)?;
        }
        Ok(())
    }
}

#[cfg(windows)]
fn open_dir_for_times(p: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    fs::OpenOptions::new().access_mode(0x0100).custom_flags(0x0200_0000).open(p)
}

#[cfg(not(windows))]
fn open_dir_for_times(p: &Path) -> io::Result<File> {
    File::open(p)
}

fn set_dir_mtime(p: &Path, t: SystemTime) {
    if let Ok(f) = open_dir_for_times(p) {
        let _ = f.set_times(fs::FileTimes::new().set_modified(t));
    }
}

#[cfg(unix)]
fn apply_mode(path: &Path, mode: Option<u32>, restore: bool) {
    use std::os::unix::fs::PermissionsExt;
    let m = if restore { mode.map(|m| m & 0o777).unwrap_or(0o644) } else { 0o644 };
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(m));
}

#[cfg(not(unix))]
fn apply_mode(_path: &Path, _mode: Option<u32>, _restore: bool) {}

fn zip_entry<R: Read>(f: &zip::read::ZipFile<'_, R>) -> ArchiveEntry {
    let name = f.name().map(|c| c.into_owned()).unwrap_or_else(|_| String::from_utf8_lossy(f.name_raw()).into_owned());
    let kind = if f.is_dir() {
        EntryKind::Dir
    } else if f.is_symlink() {
        EntryKind::Symlink
    } else if f.is_file() {
        EntryKind::File
    } else {
        EntryKind::Other
    };
    ArchiveEntry {
        path: normalize_name(&name),
        kind,
        size: f.size(),
        compressed_size: Some(f.compressed_size()),
        modified: f.last_modified().and_then(zip_datetime_to_unix),
        mode: f.unix_mode(),
        crc32: Some(f.crc32()),
        encrypted: f.encrypted(),
        link_target: None,
        unsafe_reason: None,
    }
}

fn tar_entry<R: Read>(entry: &mut tar::Entry<'_, R>) -> Option<ArchiveEntry> {
    use tar::EntryType as T;
    let ty = entry.header().entry_type();
    if matches!(ty, T::XGlobalHeader) {
        return None;
    }
    let kind = match ty {
        T::Regular | T::Continuous => EntryKind::File,
        T::Directory => EntryKind::Dir,
        T::Symlink => EntryKind::Symlink,
        T::Link => EntryKind::HardLink,
        _ => EntryKind::Other,
    };
    let name = String::from_utf8_lossy(&entry.path_bytes()).into_owned();
    let link_target = entry.link_name_bytes().map(|b| String::from_utf8_lossy(&b).into_owned());
    let h = entry.header();
    Some(ArchiveEntry {
        path: normalize_name(&name),
        kind,
        size: entry.size(),
        compressed_size: None,
        modified: h.mtime().ok().map(|t| t as i64),
        mode: h.mode().ok(),
        crc32: None,
        encrypted: false,
        link_target,
        unsafe_reason: None,
    })
}
