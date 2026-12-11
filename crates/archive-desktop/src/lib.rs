//! Tauri backend: thin command layer over `archive-core`. No archive logic lives here.

use archive_core::{
    compress_file, create_archive, default_extract_dir, detect_format, extract_archive, list_archive, test_archive, ArchiveFormat,
    ArchiveListing, CancellationToken, ConflictInfo, Control, CreateOptions, CreateReport, ErrorInfo, ErrorKind, ExtractOptions,
    ExtractReport, Progress, Resolution, SafetyLimits, Secret, StreamReport, TestReport,
};
use archive_shell::{ShellSettings, ShellStatus};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, Manager, State};

mod launch;
use launch::{merge_action, parse_args, LaunchAction};

#[derive(Default)]
struct Jobs(Mutex<HashMap<u64, Arc<JobHandle>>>);

struct JobHandle {
    token: CancellationToken,
    conflict: Mutex<Option<mpsc::Sender<Resolution>>>,
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum JobEvent {
    Progress(Progress),
    Conflict { entry: String, target: String, existing_size: u64, new_size: Option<u64> },
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum CreateOutcome {
    Archive(CreateReport),
    Stream(StreamReport),
}

#[derive(Serialize)]
struct FormatInfo {
    id: ArchiveFormat,
    name: &'static str,
    extension: &'static str,
    multiple_files: bool,
    store_level: bool,
    password: bool,
    parallel: bool,
}

#[derive(Serialize)]
struct PathInfo {
    path: String,
    name: String,
    is_dir: bool,
    is_symlink: bool,
    size: Option<u64>,
    archive_format: Option<ArchiveFormat>,
    error: Option<String>,
}

fn internal_error(msg: impl ToString) -> ErrorInfo {
    ErrorInfo { kind: ErrorKind::Io, message: msg.to_string() }
}

async fn run_job<T: Send + 'static>(
    jobs: &Jobs,
    job_id: u64,
    events: Channel<JobEvent>,
    f: impl FnOnce(Control) -> archive_core::Result<T> + Send + 'static,
) -> Result<T, ErrorInfo> {
    let handle = Arc::new(JobHandle { token: CancellationToken::new(), conflict: Mutex::new(None) });
    jobs.0.lock().map_err(|_| internal_error("job registry poisoned"))?.insert(job_id, handle.clone());
    let progress_events = events.clone();
    let conflict_handle = handle.clone();
    let control = Control::new()
        .with_cancel(handle.token.clone())
        .with_progress(move |p| {
            let _ = progress_events.send(JobEvent::Progress(p.clone()));
        })
        .with_conflict_handler(move |info: &ConflictInfo| {
            let (tx, rx) = mpsc::channel();
            match conflict_handle.conflict.lock() {
                Ok(mut slot) => *slot = Some(tx),
                Err(_) => return Resolution::Cancel,
            }
            let sent = events.send(JobEvent::Conflict {
                entry: info.entry.clone(),
                target: info.target.display().to_string(),
                existing_size: info.existing_size,
                new_size: info.new_size,
            });
            if sent.is_err() {
                return Resolution::Cancel;
            }
            rx.recv().unwrap_or(Resolution::Cancel)
        });
    let joined = tauri::async_runtime::spawn_blocking(move || f(control)).await;
    if let Ok(mut map) = jobs.0.lock() {
        map.remove(&job_id);
    }
    match joined {
        Ok(result) => result.map_err(|e| e.to_info()),
        Err(e) => Err(internal_error(format!("the task stopped unexpectedly: {e}"))),
    }
}

#[tauri::command]
fn cancel_job(job_id: u64, jobs: State<'_, Jobs>) {
    if let Ok(map) = jobs.0.lock() {
        if let Some(h) = map.get(&job_id) {
            h.token.cancel();
            if let Ok(mut slot) = h.conflict.lock() {
                *slot = None;
            }
        }
    }
}

#[tauri::command]
fn resolve_conflict(job_id: u64, resolution: String, jobs: State<'_, Jobs>) -> Result<(), ErrorInfo> {
    let r = match resolution.as_str() {
        "skip" => Resolution::Skip,
        "overwrite" => Resolution::Overwrite,
        "rename" => Resolution::Rename,
        "skip_all" => Resolution::SkipAll,
        "overwrite_all" => Resolution::OverwriteAll,
        "rename_all" => Resolution::RenameAll,
        _ => Resolution::Cancel,
    };
    let map = jobs.0.lock().map_err(|_| internal_error("job registry poisoned"))?;
    if let Some(h) = map.get(&job_id) {
        if let Ok(mut slot) = h.conflict.lock() {
            if let Some(tx) = slot.take() {
                let _ = tx.send(r);
            }
        }
    }
    Ok(())
}

#[tauri::command]
fn format_list() -> Vec<FormatInfo> {
    ArchiveFormat::ALL
        .iter()
        .map(|f| {
            let c = f.capabilities();
            FormatInfo {
                id: *f,
                name: f.name(),
                extension: f.extension(),
                multiple_files: c.multiple_files,
                store_level: c.store_level,
                password: c.password,
                parallel: c.parallel,
            }
        })
        .collect()
}

#[tauri::command]
fn path_info(paths: Vec<String>) -> Vec<PathInfo> {
    paths.into_iter().map(|p| describe_path(&p)).collect()
}

fn describe_path(p: &str) -> PathInfo {
    let path = Path::new(p);
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string());
    let mut info = PathInfo { path: p.to_string(), name, is_dir: false, is_symlink: false, size: None, archive_format: None, error: None };
    match std::fs::symlink_metadata(path) {
        Ok(m) => {
            info.is_symlink = m.file_type().is_symlink();
            info.is_dir = m.is_dir();
            if m.is_file() {
                info.size = Some(m.len());
                info.archive_format = detect_format(path).ok();
            }
        }
        Err(e) => info.error = Some(e.to_string()),
    }
    info
}

fn unique_path(base: PathBuf) -> PathBuf {
    if !base.exists() {
        return base;
    }
    let stem = base.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = base.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (1..1000).map(|n| base.with_file_name(format!("{stem} ({n}){ext}"))).find(|c| !c.exists()).unwrap_or(base)
}

fn suggest_output_path(sources: &[String], format: ArchiveFormat) -> PathBuf {
    let first = sources.first().map(PathBuf::from).unwrap_or_default();
    let dir = first.parent().map(Path::to_path_buf).unwrap_or_default();
    let base = if sources.len() == 1 {
        first.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "archive".into())
    } else {
        dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "archive".into())
    };
    let name = if format.is_single_stream() {
        format!("{base}.{}", format.extension())
    } else {
        let stem = if sources.len() == 1 && first.is_file() {
            first.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or(base)
        } else {
            base
        };
        format!("{stem}.{}", format.extension())
    };
    unique_path(dir.join(name))
}

#[tauri::command]
fn suggest_output(sources: Vec<String>, format: ArchiveFormat) -> String {
    suggest_output_path(&sources, format).display().to_string()
}

#[tauri::command]
fn suggest_extract_dir(archive: String) -> String {
    default_extract_dir(Path::new(&archive)).display().to_string()
}

#[derive(Default)]
struct QuickState {
    pending: Mutex<Vec<LaunchAction>>,
    ready: Mutex<Vec<LaunchAction>>,
    generation: AtomicU64,
    /// The process was started only to run a non-interactive action from the context menu.
    started_quick: AtomicBool,
}

#[derive(Serialize)]
struct QuickBatch {
    quick: bool,
    actions: Vec<LaunchAction>,
}

const QUICK_DEBOUNCE: Duration = Duration::from_millis(600);

/// Queues an action. Explorer launches one process per selected file, so actions are collected for a short
/// time and merged before the frontend is told to run them.
fn push_action(app: &AppHandle, state: &Arc<QuickState>, action: LaunchAction) {
    if let Ok(mut pending) = state.pending.lock() {
        merge_action(&mut pending, action);
    }
    let generation = state.generation.fetch_add(1, Ordering::SeqCst) + 1;
    let (app, state) = (app.clone(), state.clone());
    std::thread::spawn(move || {
        std::thread::sleep(QUICK_DEBOUNCE);
        if state.generation.load(Ordering::SeqCst) != generation {
            return;
        }
        let batch = state.pending.lock().map(|mut p| std::mem::take(&mut *p)).unwrap_or_default();
        if let Ok(mut ready) = state.ready.lock() {
            ready.extend(batch);
        }
        let _ = app.emit("quick-actions", ());
    });
}

fn focus_main_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

#[tauri::command]
fn take_quick_actions(state: State<'_, Arc<QuickState>>) -> QuickBatch {
    let actions = state.ready.lock().map(|mut r| std::mem::take(&mut *r)).unwrap_or_default();
    QuickBatch { quick: state.started_quick.load(Ordering::SeqCst), actions }
}

#[tauri::command]
fn quit_app(app: AppHandle) {
    app.exit(0);
}

#[derive(Serialize)]
struct ShellInfo {
    status: ShellStatus,
    settings: ShellSettings,
    app_path: String,
}

fn shell_config_path(app: &AppHandle) -> Result<PathBuf, ErrorInfo> {
    app.path().app_config_dir().map(|d| d.join("shell-integration.json")).map_err(internal_error)
}

fn load_shell_settings(app: &AppHandle) -> ShellSettings {
    shell_config_path(app)
        .ok()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn shell_error(e: archive_shell::ShellError) -> ErrorInfo {
    let kind = if matches!(e, archive_shell::ShellError::Unsupported(_)) { ErrorKind::Unsupported } else { ErrorKind::Io };
    ErrorInfo { kind, message: e.to_string() }
}

#[tauri::command]
fn shell_get(app: AppHandle) -> ShellInfo {
    ShellInfo {
        status: archive_shell::status(),
        settings: load_shell_settings(&app),
        app_path: std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default(),
    }
}

#[tauri::command]
fn shell_apply(app: AppHandle, settings: ShellSettings) -> Result<ShellInfo, ErrorInfo> {
    let exe = std::env::current_exe().map_err(internal_error)?;
    archive_shell::install(&exe, &settings).map_err(shell_error)?;
    let path = shell_config_path(&app)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(internal_error)?;
    }
    std::fs::write(&path, serde_json::to_string_pretty(&settings).map_err(internal_error)?).map_err(internal_error)?;
    Ok(shell_get(app))
}

#[tauri::command]
fn shell_remove(app: AppHandle) -> Result<ShellInfo, ErrorInfo> {
    archive_shell::uninstall().map_err(shell_error)?;
    Ok(shell_get(app))
}

#[tauri::command]
fn assoc_get() -> archive_shell::AssocInfo {
    archive_shell::assoc_status()
}

#[tauri::command]
fn assoc_apply(exts: Vec<String>) -> Result<archive_shell::AssocOutcome, ErrorInfo> {
    let exe = std::env::current_exe().map_err(internal_error)?;
    archive_shell::assoc_apply(&exe, &exts).map_err(shell_error)
}

#[tauri::command]
fn assoc_remove(exts: Vec<String>) -> Result<archive_shell::AssocInfo, ErrorInfo> {
    archive_shell::assoc_remove(&exts).map_err(shell_error)
}

#[tauri::command]
fn assoc_open_settings() -> Result<(), ErrorInfo> {
    archive_shell::open_default_apps_settings().map_err(shell_error)
}

#[tauri::command]
async fn open_archive(
    job_id: u64,
    path: String,
    password: Option<Secret>,
    events: Channel<JobEvent>,
    jobs: State<'_, Jobs>,
) -> Result<ArchiveListing, ErrorInfo> {
    run_job(&jobs, job_id, events, move |ctl| list_archive(Path::new(&path), password.as_ref(), &SafetyLimits::default(), &ctl)).await
}

#[tauri::command]
async fn run_create(
    job_id: u64,
    options: CreateOptions,
    events: Channel<JobEvent>,
    jobs: State<'_, Jobs>,
) -> Result<CreateOutcome, ErrorInfo> {
    run_job(&jobs, job_id, events, move |ctl| {
        if options.format.is_single_stream() {
            let [source] = options.sources.as_slice() else {
                return Err(archive_core::ArchiveError::InvalidInput(format!("{} compresses exactly one file", options.format)));
            };
            compress_file(source, Some(&options.output), options.format, options.level, options.overwrite, &ctl).map(CreateOutcome::Stream)
        } else {
            create_archive(&options, &ctl).map(CreateOutcome::Archive)
        }
    })
    .await
}

#[tauri::command]
async fn run_extract(
    job_id: u64,
    archive: String,
    options: ExtractOptions,
    events: Channel<JobEvent>,
    jobs: State<'_, Jobs>,
) -> Result<ExtractReport, ErrorInfo> {
    run_job(&jobs, job_id, events, move |ctl| extract_archive(Path::new(&archive), &options, &ctl)).await
}

#[tauri::command]
async fn run_test(
    job_id: u64,
    archive: String,
    password: Option<Secret>,
    events: Channel<JobEvent>,
    jobs: State<'_, Jobs>,
) -> Result<TestReport, ErrorInfo> {
    run_job(&jobs, job_id, events, move |ctl| test_archive(Path::new(&archive), password.as_ref(), &SafetyLimits::default(), &ctl)).await
}

/// Handles `--cli-register` / `--cli-unregister`; the result is printed for the installer log and returned as the exit code.
fn run_cli_path(register: bool) -> i32 {
    let result = std::env::current_exe().map_err(|e| e.to_string()).and_then(|exe| {
        let report = if register { archive_shell::cli_path_install(&exe, false) } else { archive_shell::cli_path_uninstall(&exe, false) };
        report.map_err(|e| e.to_string())
    });
    match result {
        Ok(report) => {
            println!("{}", report.message);
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

/// Maintenance flags are honoured only as the first argument, so a file name that is passed to the app
/// (always after `--`, or at least never first) can never trigger them.
fn internal_flag<I: IntoIterator<Item = String>>(args: I) -> Option<String> {
    args.into_iter().nth(1).filter(|a| matches!(a.as_str(), "--shell-uninstall" | "--cli-register" | "--cli-unregister"))
}

pub fn run() {
    let flag = internal_flag(std::env::args());
    // Invoked by the uninstaller (before the files are removed): drop the context-menu entries and exit.
    if flag.as_deref() == Some("--shell-uninstall") {
        let _ = archive_shell::uninstall();
        let _ = archive_shell::assoc_remove_all();
        if let Ok(exe) = std::env::current_exe() {
            let _ = archive_shell::cli_path_uninstall(&exe, false);
        }
        return;
    }
    // Invoked by the installers (and CI) right after installation: put the `tzip` command on PATH and exit.
    if let Some(register) = flag.as_deref().and_then(|a| match a {
        "--cli-register" => Some(true),
        "--cli-unregister" => Some(false),
        _ => None,
    }) {
        std::process::exit(run_cli_path(register));
    }
    #[cfg(not(debug_assertions))]
    std::thread::spawn(|| {
        if let Ok(exe) = std::env::current_exe() {
            let _ = archive_shell::cli_path_ensure(&exe);
        }
    });
    let quick_state = Arc::new(QuickState::default());
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
            if let Some(state) = app.try_state::<Arc<QuickState>>() {
                if let Some(action) = parse_args(args.into_iter().skip(1), Some(Path::new(&cwd))) {
                    push_action(app, state.inner(), action);
                }
            }
            focus_main_window(app);
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(Jobs::default())
        .manage(quick_state.clone())
        .setup(move |app| {
            if let Some(action) = parse_args(std::env::args().skip(1), None) {
                quick_state.started_quick.store(action.is_quick(), Ordering::SeqCst);
                push_action(app.handle(), &quick_state, action);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            cancel_job,
            resolve_conflict,
            format_list,
            path_info,
            suggest_output,
            suggest_extract_dir,
            take_quick_actions,
            quit_app,
            shell_get,
            shell_apply,
            shell_remove,
            assoc_get,
            assoc_apply,
            assoc_remove,
            assoc_open_settings,
            open_archive,
            run_create,
            run_extract,
            run_test
        ])
        .run(tauri::generate_context!())
        .expect("failed to start TZip");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maintenance_flags_only_count_as_the_first_argument() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(internal_flag(s(&["tzip-desktop", "--cli-register"])).as_deref(), Some("--cli-register"));
        assert_eq!(internal_flag(s(&["tzip-desktop", "--shell-uninstall"])).as_deref(), Some("--shell-uninstall"));
        assert!(internal_flag(s(&["tzip-desktop", "open", "--", "--shell-uninstall"])).is_none());
        assert!(internal_flag(s(&["tzip-desktop", "--", "--cli-register"])).is_none());
        assert!(internal_flag(s(&["tzip-desktop", "a.zip", "--cli-unregister"])).is_none());
        assert!(internal_flag(s(&["tzip-desktop"])).is_none());
    }

    #[test]
    fn describes_files_dirs_and_missing_paths() {
        let tmp = std::env::temp_dir().join(format!("tzip-desktop-test-{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let f = tmp.join("a.txt");
        std::fs::write(&f, b"hello").unwrap();
        let info = describe_path(&f.display().to_string());
        assert!(!info.is_dir && info.size == Some(5) && info.archive_format.is_none() && info.error.is_none());
        assert!(describe_path(&tmp.display().to_string()).is_dir);
        assert!(describe_path(&tmp.join("missing").display().to_string()).error.is_some());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn suggests_output_names() {
        let p = suggest_output_path(&["/data/Photos".to_string()], ArchiveFormat::TarGz);
        assert!(p.to_string_lossy().ends_with("Photos.tar.gz"), "{p:?}");
        let p = suggest_output_path(&["/data/a/x.txt".to_string(), "/data/a/y.txt".to_string()], ArchiveFormat::Zip);
        assert!(p.to_string_lossy().ends_with("a.zip"), "{p:?}");
        let p = suggest_output_path(&["/data/report.log".to_string()], ArchiveFormat::Gz);
        assert!(p.to_string_lossy().ends_with("report.log.gz"), "{p:?}");
        let p = suggest_output_path(&["/data/Photos".to_string()], ArchiveFormat::Tzip);
        assert!(p.to_string_lossy().ends_with("Photos.tzip"), "{p:?}");
    }

    #[test]
    fn format_list_matches_core() {
        let l = format_list();
        assert_eq!(l.len(), ArchiveFormat::ALL.len());
        assert!(l.iter().any(|f| f.password && f.id == ArchiveFormat::Zip));
        let tzip = l.iter().find(|f| f.id == ArchiveFormat::Tzip).unwrap();
        assert!(tzip.password && tzip.parallel && tzip.multiple_files && tzip.extension == "tzip");
        assert_eq!(l.iter().filter(|f| f.parallel).count(), 1);
    }
}
