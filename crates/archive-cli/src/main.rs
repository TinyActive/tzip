mod ui;

use archive_core::*;
use clap::{Args, Parser, Subcommand};
use std::io::{BufRead, IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

type StrResult<T> = std::result::Result<T, String>;

const EXIT_ERROR: u8 = 1;
const EXIT_PARTIAL: u8 = 3;
const EXIT_INTEGRITY: u8 = 4;
const EXIT_CANCELLED: u8 = 130;

#[derive(Parser)]
#[command(name = "tzip", version, about = "Create, list, test and safely extract archives", long_about = None)]
struct Cli {
    /// Do not print progress or summaries (errors are still printed)
    #[arg(short, long, global = true)]
    quiet: bool,
    /// Print machine-readable JSON on stdout instead of text
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Args, Default, Clone)]
struct PasswordArgs {
    /// Ask for the password on the terminal (input is hidden)
    #[arg(long)]
    password: bool,
    /// Read the password from this environment variable
    #[arg(long, value_name = "VAR")]
    password_env: Option<String>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Create an archive from files and folders (tzip, zip, tar, tar.gz, tar.bz2, tar.xz, tar.zst)
    Create {
        /// Archive format; inferred from the output file name when omitted
        #[arg(short, long)]
        format: Option<ArchiveFormat>,
        #[arg(short, long)]
        output: PathBuf,
        /// store, fast, normal (default), high or maximum
        #[arg(short = 'c', long, default_value = "normal")]
        compression: CompressionLevel,
        /// For folders, store only their contents instead of the folder itself
        #[arg(long)]
        no_root_dir: bool,
        /// Replace the output file if it exists
        #[arg(long)]
        overwrite: bool,
        /// Stop at the first unreadable file instead of skipping it
        #[arg(long)]
        fail_on_unreadable: bool,
        /// Worker threads for tzip (default: automatic, one per CPU core)
        #[arg(long, value_name = "N", default_value_t = 0)]
        threads: usize,
        /// Uncompressed block size for tzip, e.g. 4M (a power of two from 64K to 64M)
        #[arg(long, value_name = "SIZE")]
        block_size: Option<String>,
        /// Re-read the new archive and check it before saving it (the default for tzip)
        #[arg(long, conflicts_with = "no_verify")]
        verify: bool,
        /// Skip the check of the new archive
        #[arg(long)]
        no_verify: bool,
        /// Split the archive into volumes of at most this size, e.g. 100M, 700M or 4G (name.ext.001, name.ext.002, ...)
        #[arg(short = 'v', long, value_name = "SIZE")]
        volume_size: Option<String>,
        /// Volume naming: numbered (.001, .002 as 7-Zip and WinRAR split) or zip (.z01, .z02, ... .zip as WinZip; ZIP only)
        #[arg(long, value_name = "STYLE", default_value = "numbered")]
        volume_style: VolumeStyle,
        #[command(flatten)]
        pw: PasswordArgs,
        #[arg(required = true)]
        sources: Vec<PathBuf>,
    },
    /// List the contents of an archive
    List {
        archive: PathBuf,
        #[command(flatten)]
        pw: PasswordArgs,
    },
    /// Extract an archive
    Extract {
        archive: PathBuf,
        /// Destination folder (default: a folder named like the archive in the current directory)
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Extract into the current directory
        #[arg(long, conflicts_with = "output")]
        here: bool,
        /// Only extract these entries (paths, folders or glob patterns); repeatable
        #[arg(short, long)]
        include: Vec<String>,
        /// What to do when a file exists: skip (default), overwrite, rename or ask
        #[arg(long, default_value = "skip")]
        on_conflict: OverwritePolicy,
        /// Shortcut for --on-conflict overwrite
        #[arg(long)]
        overwrite: bool,
        /// Do not restore modification times
        #[arg(long)]
        no_timestamps: bool,
        /// Restore Unix permission bits (never setuid/setgid)
        #[arg(long)]
        permissions: bool,
        /// Worker threads for tzip (default: automatic)
        #[arg(long, value_name = "N", default_value_t = 0)]
        threads: usize,
        #[command(flatten)]
        limits: LimitArgs,
        #[command(flatten)]
        pw: PasswordArgs,
    },
    /// Verify the integrity of an archive without extracting it
    Test {
        archive: PathBuf,
        /// Worker threads for tzip (default: automatic)
        #[arg(long, value_name = "N", default_value_t = 0)]
        threads: usize,
        #[command(flatten)]
        limits: LimitArgs,
        #[command(flatten)]
        pw: PasswordArgs,
    },
    /// Compress a single file as gz, bz2, xz or zst
    Compress {
        #[arg(short, long)]
        format: ArchiveFormat,
        #[arg(short, long)]
        input: PathBuf,
        /// Output file (default: the input name plus the format extension)
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[arg(short = 'c', long, default_value = "normal")]
        compression: CompressionLevel,
        #[arg(long)]
        overwrite: bool,
    },
    /// Decompress a single gz, bz2, xz or zst file
    Decompress {
        input: PathBuf,
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[arg(long)]
        overwrite: bool,
        #[command(flatten)]
        limits: LimitArgs,
    },
    /// Show the supported formats
    Formats,
    /// Manage the file manager right-click menu entries (needs the tzip-desktop app)
    Shell {
        #[command(subcommand)]
        action: ShellCmd,
    },
    /// Make the `tzip` command available in new terminals (installers do this automatically)
    Path {
        #[command(subcommand)]
        action: PathCmd,
    },
}

#[derive(Subcommand)]
enum PathCmd {
    /// Register this tzip for the current user (Windows: user PATH; macOS/Linux: ~/.local/bin and the shell profile)
    Install {
        /// Replace a ~/.local/bin/tzip that TZip did not create
        #[arg(long)]
        force: bool,
    },
    /// Remove the registration and stop the app from registering it again
    Uninstall,
    /// Show whether new terminals will find tzip
    Status,
}

#[derive(Subcommand)]
enum ShellCmd {
    /// Add (or replace) the right-click menu entries for the current user
    Install {
        /// Path of tzip-desktop (default: next to this executable)
        #[arg(long)]
        app: Option<PathBuf>,
        /// Entries to show, comma separated: compress_zip, compress_tar_gz, compress_tar_xz, compress_tar_zst, compress_dialog,
        /// extract_here, extract_folder, extract_to, test, open (default: a sensible subset)
        #[arg(long, value_delimiter = ',')]
        items: Vec<String>,
        /// List the entries at the top level instead of in a "TZip" submenu
        #[arg(long)]
        no_cascade: bool,
        /// Menu language: vi or en
        #[arg(long, default_value = "vi")]
        lang: String,
    },
    /// Remove the right-click menu entries
    Uninstall,
    /// Show whether the entries are installed
    Status,
}

#[derive(Args, Clone)]
struct LimitArgs {
    /// Maximum total uncompressed size, e.g. 50G
    #[arg(long, value_name = "SIZE")]
    max_total_size: Option<String>,
    /// Maximum size of a single entry, e.g. 10G
    #[arg(long, value_name = "SIZE")]
    max_entry_size: Option<String>,
    #[arg(long, value_name = "N")]
    max_entries: Option<u64>,
    /// Maximum expansion ratio (0 disables the check)
    #[arg(long, value_name = "N")]
    max_ratio: Option<u64>,
    #[arg(long, value_name = "N")]
    max_depth: Option<usize>,
    /// Disable all safety limits (only for archives you trust)
    #[arg(long)]
    no_limits: bool,
}

impl LimitArgs {
    fn resolve(&self) -> StrResult<SafetyLimits> {
        if self.no_limits {
            return Ok(SafetyLimits::unlimited());
        }
        let mut l = SafetyLimits::default();
        if let Some(s) = &self.max_total_size {
            l.max_total_size = ui::parse_size(s)?;
        }
        if let Some(s) = &self.max_entry_size {
            l.max_entry_size = ui::parse_size(s)?;
        }
        if let Some(n) = self.max_entries {
            l.max_entries = n;
        }
        if let Some(n) = self.max_ratio {
            l.max_ratio = n;
        }
        if let Some(n) = self.max_depth {
            l.max_depth = n;
        }
        Ok(l)
    }
}

struct Ctx {
    quiet: bool,
    json: bool,
    cancel: CancellationToken,
}

impl Ctx {
    fn control(&self) -> Control {
        let mut c = Control::new().with_cancel(self.cancel.clone());
        if !self.quiet && !self.json && ui::stderr_is_tty() {
            c = c.with_progress(|p| {
                if p.phase == Phase::Finished {
                    ui::clear_progress_line();
                    return;
                }
                let mut line = ui::progress_line(p, 100);
                let pad = 100usize.saturating_sub(line.chars().count());
                line.push_str(&" ".repeat(pad));
                let mut e = std::io::stderr();
                let _ = write!(e, "\r{line}");
                let _ = e.flush();
            });
        }
        c
    }

    fn say(&self, msg: impl AsRef<str>) {
        if !self.quiet && !self.json {
            println!("{}", ui::sanitize(msg.as_ref()));
        }
    }

    fn warn(&self, msg: impl AsRef<str>) {
        if !self.quiet {
            ui::clear_progress_line();
            eprintln!("warning: {}", ui::sanitize(msg.as_ref()));
        }
    }

    fn json<T: serde::Serialize>(&self, v: &T) {
        if self.json {
            println!("{}", serde_json::to_string_pretty(v).unwrap_or_else(|_| "{}".into()));
        }
    }
}

fn read_password(pw: &PasswordArgs, confirm: bool) -> StrResult<Option<Secret>> {
    if let Some(var) = &pw.password_env {
        return std::env::var(var).map(|v| Some(Secret::new(v))).map_err(|_| format!("environment variable {var} is not set"));
    }
    if !pw.password {
        return Ok(None);
    }
    prompt_password(confirm).map(Some)
}

fn prompt_password(confirm: bool) -> StrResult<Secret> {
    let first = rpassword::prompt_password("Password: ").map_err(|e| format!("cannot read password: {e}"))?;
    if confirm {
        let second = rpassword::prompt_password("Repeat password: ").map_err(|e| format!("cannot read password: {e}"))?;
        if first != second {
            return Err("passwords do not match".into());
        }
    }
    if first.is_empty() {
        return Err("the password must not be empty".into());
    }
    Ok(Secret::new(first))
}

fn interactive() -> bool {
    std::io::stdin().is_terminal() && std::io::stderr().is_terminal()
}

fn ask_conflict(info: &ConflictInfo) -> Resolution {
    ui::clear_progress_line();
    let mut err = std::io::stderr();
    let _ = write!(
        err,
        "'{}' already exists ({}). [s]kip, [o]verwrite, [r]ename, [S]kip all, [O]verwrite all, [R]ename all, [c]ancel: ",
        info.target.display(),
        ui::human_bytes(info.existing_size)
    );
    let _ = err.flush();
    let mut line = String::new();
    if std::io::stdin().lock().read_line(&mut line).is_err() {
        return Resolution::Cancel;
    }
    match line.trim() {
        "s" => Resolution::Skip,
        "o" => Resolution::Overwrite,
        "r" => Resolution::Rename,
        "S" => Resolution::SkipAll,
        "O" => Resolution::OverwriteAll,
        "R" => Resolution::RenameAll,
        _ => Resolution::Cancel,
    }
}

fn print_problems(ctx: &Ctx, skipped: &[SkippedItem], failed: &[FailedItem]) {
    if ctx.quiet && failed.is_empty() {
        return;
    }
    ui::clear_progress_line();
    for s in skipped.iter().take(20) {
        eprintln!("skipped: {} ({})", ui::sanitize(&s.path), ui::sanitize(&s.reason));
    }
    if skipped.len() > 20 {
        eprintln!("... and {} more skipped entries", skipped.len() - 20);
    }
    for f in failed.iter().take(20) {
        eprintln!("failed:  {} ({})", ui::sanitize(&f.path), ui::sanitize(&f.error.message));
    }
    if failed.len() > 20 {
        eprintln!("... and {} more failed entries", failed.len() - 20);
    }
}

fn with_password_retry<T>(given: Option<Secret>, mut op: impl FnMut(Option<&Secret>) -> Result<T>) -> Result<T> {
    let mut pw = given.clone();
    let mut attempts = 0;
    loop {
        match op(pw.as_ref()) {
            Err(ArchiveError::PasswordRequired) | Err(ArchiveError::InvalidPassword) if interactive() && attempts < 3 => {
                attempts += 1;
                ui::clear_progress_line();
                eprintln!("{}", if pw.is_some() { "The password is incorrect." } else { "This archive is encrypted." });
                match prompt_password(false) {
                    Ok(p) => pw = Some(p),
                    Err(m) => return Err(ArchiveError::InvalidInput(m)),
                }
            }
            other => return other,
        }
    }
}

fn shell_err(e: archive_shell::ShellError) -> ArchiveError {
    match e {
        archive_shell::ShellError::Io { context, source } => ArchiveError::Io { context, source },
        archive_shell::ShellError::Conflict(m) => ArchiveError::InvalidInput(m),
        other => ArchiveError::Unsupported(other.to_string()),
    }
}

fn run(cli: Cli, cancel: CancellationToken) -> Result<u8> {
    let ctx = Ctx { quiet: cli.quiet, json: cli.json, cancel };
    let bad = |m: String| ArchiveError::InvalidInput(m);
    match cli.command {
        Cmd::Create {
            format,
            output,
            compression,
            no_root_dir,
            overwrite,
            fail_on_unreadable,
            threads,
            block_size,
            verify,
            no_verify,
            volume_size,
            volume_style,
            pw,
            sources,
        } => {
            let format = format
                .or_else(|| ArchiveFormat::from_path_extension(&output))
                .ok_or_else(|| bad("cannot infer the format from the output name; pass --format".into()))?;
            let password = read_password(&pw, true).map_err(bad)?;
            let opts = CreateOptions {
                format,
                output,
                sources,
                level: compression,
                include_root_dir: !no_root_dir,
                overwrite,
                password,
                on_unreadable: if fail_on_unreadable { UnreadablePolicy::Fail } else { UnreadablePolicy::Skip },
                threads,
                block_size: match block_size {
                    Some(s) => u32::try_from(ui::parse_size(&s).map_err(bad)?).map_err(|_| bad("the block size is too large".into()))?,
                    None => 0,
                },
                verify: if verify {
                    Some(true)
                } else if no_verify {
                    Some(false)
                } else {
                    None
                },
                volume_size: volume_size.map(|s| ui::parse_size(&s)).transpose().map_err(bad)?,
                volume_style,
            };
            let rep = create_archive(&opts, &ctx.control())?;
            ctx.json(&rep);
            let parts = if rep.volumes.len() > 1 { format!(" in {} volumes", rep.volumes.len()) } else { String::new() };
            ctx.say(format!(
                "Created {} ({}){parts}: {} files, {} folders, {} -> {}",
                rep.output.display(),
                rep.format,
                rep.files,
                rep.directories,
                ui::human_bytes(rep.bytes_in),
                ui::human_bytes(rep.bytes_out)
            ));
            for s in &rep.skipped {
                ctx.warn(format!("skipped {} ({})", s.path, s.reason));
            }
            for w in &rep.warnings {
                ctx.warn(w);
            }
            if rep.verified {
                ctx.say(format!("Verified the new archive ({} thread(s) used)", rep.threads_used));
            }
            Ok(0)
        }
        Cmd::List { archive, pw } => {
            let password = read_password(&pw, false).map_err(bad)?;
            let control = ctx.control();
            let l = with_password_retry(password, |p| list_archive(&archive, p, &SafetyLimits::default(), &control))?;
            if ctx.json {
                ctx.json(&l);
            } else if !ctx.quiet {
                println!("{} ({}), {}", archive.display(), l.format, ui::human_bytes(l.archive_size));
                println!("{:>12} {:>12} {:<16} Path", "Size", "Packed", "Modified");
                for e in &l.entries {
                    let size = if e.kind == EntryKind::Dir { String::new() } else { ui::human_bytes(e.size) };
                    let packed = e.compressed_size.map(ui::human_bytes).unwrap_or_default();
                    let when = e.modified.map(ui::format_time).unwrap_or_default();
                    let mut name = if e.kind == EntryKind::Dir { format!("{}/", e.path) } else { e.path.clone() };
                    if let Some(t) = &e.link_target {
                        name = format!("{name} -> {t}");
                    }
                    let flags = format!(
                        "{}{}",
                        if e.encrypted { " [encrypted]" } else { "" },
                        if e.unsafe_reason.is_some() { " [UNSAFE PATH]" } else { "" }
                    );
                    println!("{size:>12} {packed:>12} {when:<16} {}{flags}", ui::sanitize(&name));
                }
                println!("{} files, {} folders, {} uncompressed", l.file_count, l.dir_count, ui::human_bytes(l.total_size));
                if l.unsafe_entry_count > 0 {
                    eprintln!("warning: {} entries have unsafe paths and will not be extracted", l.unsafe_entry_count);
                }
            }
            Ok(0)
        }
        Cmd::Extract { archive, output, here, include, on_conflict, overwrite, no_timestamps, permissions, threads, limits, pw } => {
            let policy = if overwrite { OverwritePolicy::Overwrite } else { on_conflict };
            if policy == OverwritePolicy::Ask && !interactive() {
                return Err(bad("--on-conflict ask needs an interactive terminal".into()));
            }
            let output_dir = if here {
                PathBuf::from(".")
            } else {
                output.unwrap_or_else(|| default_extract_dir(&archive).file_name().map(PathBuf::from).unwrap_or_else(|| "extracted".into()))
            };
            let password = read_password(&pw, false).map_err(bad)?;
            let base = ExtractOptions {
                output_dir,
                select: include,
                overwrite: policy,
                limits: limits.resolve().map_err(bad)?,
                restore_timestamps: !no_timestamps,
                restore_permissions: permissions,
                threads,
                ..Default::default()
            };
            let mut control = ctx.control();
            if policy == OverwritePolicy::Ask {
                control = control.with_conflict_handler(ask_conflict);
            }
            let rep = with_password_retry(password, |p| {
                let mut o = base.clone();
                o.password = p.cloned();
                extract_archive(&archive, &o, &control)
            })?;
            ctx.json(&rep);
            ctx.say(format!(
                "Extracted {} files, {} folders ({}) to {}",
                rep.files,
                rep.directories,
                ui::human_bytes(rep.bytes),
                rep.output_dir.display()
            ));
            if !ctx.json {
                print_problems(&ctx, &rep.skipped, &rep.failed);
            }
            Ok(if rep.failed.is_empty() { 0 } else { EXIT_PARTIAL })
        }
        Cmd::Test { archive, threads, limits, pw } => {
            let password = read_password(&pw, false).map_err(bad)?;
            let limits = limits.resolve().map_err(bad)?;
            let control = ctx.control();
            let rep = with_password_retry(password, |p| test_archive_with_threads(&archive, p, &limits, threads, &control))?;
            ctx.json(&rep);
            if rep.is_ok() {
                ctx.say(format!("OK: {} files, {} folders, {} verified", rep.files, rep.directories, ui::human_bytes(rep.bytes)));
            } else {
                ui::clear_progress_line();
                eprintln!("archive has {} damaged entries:", rep.issues.len());
                print_problems(&ctx, &[], &rep.issues);
            }
            for u in &rep.unsafe_entries {
                ctx.warn(format!("unsafe entry path {} ({})", u.path, u.reason));
            }
            Ok(if rep.is_ok() { 0 } else { EXIT_INTEGRITY })
        }
        Cmd::Compress { format, input, output, compression, overwrite } => {
            let rep = compress_file(&input, output.as_deref(), format, compression, overwrite, &ctx.control())?;
            ctx.json(&rep);
            ctx.say(format!(
                "Compressed {} -> {} ({} -> {})",
                rep.input.display(),
                rep.output.display(),
                ui::human_bytes(rep.bytes_in),
                ui::human_bytes(rep.bytes_out)
            ));
            Ok(0)
        }
        Cmd::Decompress { input, output, overwrite, limits } => {
            let rep = decompress_file(&input, output.as_deref(), overwrite, &limits.resolve().map_err(bad)?, &ctx.control())?;
            ctx.json(&rep);
            ctx.say(format!("Decompressed {} -> {} ({})", rep.input.display(), rep.output.display(), ui::human_bytes(rep.bytes_out)));
            Ok(0)
        }
        Cmd::Path { action } => {
            let exe = std::env::current_exe().map_err(|e| ArchiveError::Io { context: "cannot locate this program".into(), source: e })?;
            match action {
                PathCmd::Install { force } => {
                    let report = archive_shell::cli_path_install(&exe, force).map_err(shell_err)?;
                    ctx.json(&report);
                    ctx.say(&report.message);
                }
                PathCmd::Uninstall => {
                    let report = archive_shell::cli_path_uninstall(&exe, true).map_err(shell_err)?;
                    ctx.json(&report);
                    ctx.say(&report.message);
                }
                PathCmd::Status => {
                    let st = archive_shell::cli_path_status(&exe);
                    if ctx.json {
                        ctx.json(&st);
                    } else {
                        println!("registered: {}\nremoved on purpose: {}\n{}", st.registered, st.opted_out, st.message);
                    }
                }
            }
            Ok(0)
        }
        Cmd::Shell { action } => {
            match action {
                ShellCmd::Install { app, items, no_cascade, lang } => {
                    let exe = app
                        .or_else(archive_shell::default_app_path)
                        .ok_or_else(|| bad("cannot find tzip-desktop next to this executable; pass --app <path>".into()))?;
                    if !exe.is_file() {
                        return Err(bad(format!("{} does not exist", exe.display())));
                    }
                    let mut settings = archive_shell::ShellSettings { cascade: !no_cascade, ..Default::default() };
                    settings.lang = match lang.as_str() {
                        "vi" => archive_shell::Lang::Vi,
                        "en" => archive_shell::Lang::En,
                        _ => return Err(bad("--lang must be vi or en".into())),
                    };
                    if !items.is_empty() {
                        settings.items = items
                            .iter()
                            .map(|k| archive_shell::ItemId::from_key(k.trim()).ok_or_else(|| bad(format!("unknown menu entry '{k}'"))))
                            .collect::<Result<_>>()?;
                    }
                    archive_shell::install(&exe, &settings).map_err(shell_err)?;
                    ctx.say(format!("Right-click menu installed for {}", exe.display()));
                }
                ShellCmd::Uninstall => {
                    archive_shell::uninstall().map_err(shell_err)?;
                    ctx.say("Right-click menu entries removed");
                }
                ShellCmd::Status => {
                    let st = archive_shell::status();
                    if ctx.json {
                        ctx.json(&st);
                    } else {
                        println!("platform: {}\nsupported: {}\ninstalled: {}\n{}", st.platform, st.supported, st.installed, st.note);
                    }
                }
            }
            Ok(0)
        }
        Cmd::Formats => {
            if ctx.json {
                let v: Vec<_> =
                    ArchiveFormat::ALL.iter().map(|f| serde_json::json!({"format": f.name(), "capabilities": f.capabilities()})).collect();
                ctx.json(&v);
            } else {
                println!("{:<9} {:<8} {:<8} {:<7} {:<6} Password", "Format", "Create", "Extract", "Files", "Store");
                for f in ArchiveFormat::ALL {
                    let c = f.capabilities();
                    let yn = |b: bool| if b { "yes" } else { "no" };
                    println!(
                        "{:<9} {:<8} {:<8} {:<7} {:<6} {}",
                        f.name(),
                        yn(c.create),
                        yn(c.extract),
                        if c.multiple_files { "many" } else { "single" },
                        yn(c.store_level),
                        match (c.password, c.parallel) {
                            (true, true) => "XChaCha20",
                            (true, false) => "AES-256",
                            _ => "no",
                        }
                    );
                }
                println!("\nVolumes: every format can be split with create --volume-size (name.ext.001, .002, ...); zip also supports --volume-style zip (.z01, ... .zip).");
                println!("Any volume can be given to list, test and extract.");
            }
            Ok(0)
        }
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let json = cli.json;
    let cancel = CancellationToken::new();
    let hit = Arc::new(AtomicBool::new(false));
    {
        let (c, hit) = (cancel.clone(), hit.clone());
        let _ = ctrlc::set_handler(move || {
            if hit.swap(true, Ordering::SeqCst) {
                std::process::exit(EXIT_CANCELLED as i32);
            }
            c.cancel();
        });
    }
    match run(cli, cancel) {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            ui::clear_progress_line();
            if json {
                eprintln!("{}", serde_json::json!({ "error": e.to_info() }));
            } else {
                eprintln!("error: {}", ui::sanitize(&e.to_string()));
                if let ArchiveError::OutputExists(_) = e {
                    eprintln!("hint: use --overwrite to replace it");
                }
            }
            ExitCode::from(match e.kind() {
                ErrorKind::Cancelled => EXIT_CANCELLED,
                ErrorKind::Corrupt => EXIT_INTEGRITY,
                _ => EXIT_ERROR,
            })
        }
    }
}
