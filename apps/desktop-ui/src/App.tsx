import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  assocApply,
  assocGet,
  cancelJob,
  formatList,
  onFileDrop,
  onQuickActions,
  pathInfo,
  pickArchive,
  pickFiles,
  pickFolders,
  quitApp,
  resolveConflict,
  reveal,
  startJob,
  suggestExtractDir,
  suggestOutput,
  takeQuickActions,
} from "./api";
import { ArchiveView } from "./components/ArchiveView";
import { AssocDialog } from "./components/AssocDialog";
import { CreateDialog } from "./components/CreateDialog";
import { ExtractDialog } from "./components/ExtractDialog";
import { Icon } from "./components/Icons";
import { ResultDialog, type ResultInfo } from "./components/ResultDialog";
import { ConfirmDialog, ConflictDialog, ErrorDialog, PasswordDialog } from "./components/SmallDialogs";
import { SourcesPanel } from "./components/SourcesPanel";
import { TaskPanel, type Task, type TaskKind } from "./components/TaskPanel";
import { Toolbar } from "./components/Toolbar";
import { ShellDialog } from "./components/ShellDialog";
import { dirNameOf, formatBytes } from "./format";
import { I18nContext, detectLang, makeTranslate, type Lang } from "./i18n";
import {
  DEFAULT_LIMITS,
  isErrorInfo,
  type LaunchAction,
  type ArchiveListing,
  type ConflictInfo,
  type CreateOutcome,
  type CreateRequest,
  type ErrorInfo,
  type ExtractReport,
  type ExtractRequest,
  type FormatInfo,
  type PathInfo,
  type Progress,
  type TestReport,
} from "./types";

type Tab = "create" | "browse";

interface OpenArchive {
  path: string;
  listing: ArchiveListing;
  /** Password that opened the archive (kept in memory while it stays open so it is not asked again). */
  password: string | null;
}

const ASSOC_PROMPT_KEY = "tzip.assocPrompt";
const cancelledError: ErrorInfo = { kind: "cancelled", message: "cancelled" };
const isPasswordError = (e: unknown): e is ErrorInfo => isErrorInfo(e) && (e.kind === "password_required" || e.kind === "invalid_password");

export default function App() {
  const [lang, setLangState] = useState<Lang>(detectLang);
  const t = useMemo(() => makeTranslate(lang), [lang]);
  const [formats, setFormats] = useState<FormatInfo[]>([]);
  const [tab, setTab] = useState<Tab>("create");
  const [sources, setSources] = useState<PathInfo[]>([]);
  const [archive, setArchive] = useState<OpenArchive | null>(null);
  const [selected, setSelected] = useState<ReadonlySet<number>>(new Set());
  const [task, setTask] = useState<Task | null>(null);
  const [dialog, setDialog] = useState<"create" | "extract" | "shell" | "assoc" | null>(null);
  const [assocPrompt, setAssocPrompt] = useState(false);
  const [result, setResult] = useState<ResultInfo | null>(null);
  const [error, setError] = useState<ErrorInfo | null>(null);
  const [conflict, setConflict] = useState<{ jobId: number; info: ConflictInfo } | null>(null);
  const [pwPrompt, setPwPrompt] = useState<{ invalid: boolean; resolve: (pw: string | null) => void } | null>(null);
  const [overwriteConfirm, setOverwriteConfirm] = useState<{ path: string; run: () => void } | null>(null);
  const [dragging, setDragging] = useState(false);
  const [toast, setToast] = useState<string | null>(null);
  const busy = task !== null;

  const setLang = (l: Lang) => {
    localStorage.setItem("tzip.lang", l);
    setLangState(l);
    document.documentElement.lang = l;
  };

  useEffect(() => {
    document.documentElement.lang = lang;
    document.title = "TZip";
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    if (!toast) return;
    const id = window.setTimeout(() => setToast(null), 4000);
    return () => window.clearTimeout(id);
  }, [toast]);

  const startTask = useCallback(<T,>(kind: TaskKind, command: string, args: Record<string, unknown>): Promise<T> => {
    const handle = startJob<T>(command, args, (e) => {
      if (e.type === "progress") setTask((cur) => (cur ? { ...cur, progress: e as unknown as Progress } : cur));
      else setConflict({ jobId: handle.id, info: e });
    });
    setTask({ jobId: handle.id, kind, progress: null, cancelling: false });
    return handle.promise.finally(() => {
      setTask(null);
      setConflict(null);
    });
  }, []);

  const guard = useCallback(
    async (fn: () => Promise<void>): Promise<boolean> => {
      try {
        await fn();
        return true;
      } catch (e) {
        if (isErrorInfo(e) && e.kind === "cancelled") setToast(t("toast_cancelled"));
        else setError(isErrorInfo(e) ? e : { kind: "io", message: String(e) });
        return false;
      }
    },
    [t],
  );

  const askPassword = (invalid: boolean) => new Promise<string | null>((resolve) => setPwPrompt({ invalid, resolve }));

  const withPassword = async <T,>(fn: (pw: string | null) => Promise<T>, initial: string | null = null): Promise<T> => {
    let pw: string | null = initial;
    for (;;) {
      try {
        return await fn(pw);
      } catch (e) {
        if (!isPasswordError(e)) throw e;
        const next = await askPassword(e.kind === "invalid_password");
        if (next === null) throw cancelledError;
        pw = next;
      }
    }
  };

  const openArchive = useCallback(
    (path: string) =>
      guard(async () => {
        let used: string | null = null;
        const listing = await withPassword((pw) => {
          used = pw;
          return startTask<ArchiveListing>("list", "open_archive", { path, password: pw });
        });
        setArchive({ path, listing, password: used });
        setSelected(new Set());
        setTab("browse");
      }),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [guard, startTask],
  );

  const addPaths = useCallback(
    async (paths: string[], allowOpen: boolean) => {
      if (paths.length === 0) return;
      const infos = await pathInfo(paths);
      for (const i of infos.filter((x) => x.error)) setToast(t("toast_missing", { name: i.name }));
      const good = infos.filter((i) => !i.error);
      const only = good[0];
      if (allowOpen && good.length === 1 && only && only.archive_format && sources.length === 0) {
        void openArchive(only.path);
        return;
      }
      setSources((cur) => {
        const known = new Set(cur.map((s) => s.path));
        return [...cur, ...good.filter((g) => !known.has(g.path))];
      });
      setTab("create");
    },
    [openArchive, sources.length, t],
  );

  const addFiles = async () => addPaths(await pickFiles(), false);
  const addFolder = async () => addPaths(await pickFolders(), false);
  const chooseArchive = useCallback(async () => {
    const p = await pickArchive();
    if (p) await openArchive(p);
  }, [openArchive]);

  const addPathsRef = useRef(addPaths);
  addPathsRef.current = addPaths;

  useEffect(() => {
    void formatList().then(setFormats);
    void assocGet().then((i) => {
      const tzip = i.entries.find((e) => e.ext === ".tzip");
      if (i.supported && tzip && tzip.state !== "ours" && localStorage.getItem(ASSOC_PROMPT_KEY) !== "done") setAssocPrompt(true);
    });
    let unlisten: (() => void) | undefined;
    let unlistenQuick: (() => void) | undefined;
    let disposed = false;
    void drainQuickRef.current();
    void onQuickActions(() => void drainQuickRef.current()).then((u) => {
      if (disposed) u();
      else unlistenQuick = u;
    });
    void onFileDrop((e) => {
      if (e.type === "enter" || e.type === "over") setDragging(true);
      else if (e.type === "leave") setDragging(false);
      else {
        setDragging(false);
        void addPathsRef.current(e.paths, true);
      }
    }).then((u) => {
      if (disposed) u();
      else unlisten = u;
    });
    return () => {
      disposed = true;
      unlisten?.();
      unlistenQuick?.();
    };
  }, []);

  const doCreate = useCallback(
    (req: CreateRequest): Promise<boolean> =>
      guard(async () => {
        setDialog(null);
        try {
          const report = await startTask<CreateOutcome>("create", "run_create", { options: { ...req, on_unreadable: "skip" } });
          setResult({ kind: "create", report });
        } catch (e) {
          if (isErrorInfo(e) && e.kind === "output_exists" && !req.overwrite) {
            setOverwriteConfirm({ path: req.output, run: () => void doCreate({ ...req, overwrite: true }) });
          } else throw e;
        }
      }),
    [guard, startTask],
  );

  const extractAt = (archivePath: string, req: ExtractRequest, initialPw: string | null = null) =>
    withPassword(
      (pw) =>
        startTask<ExtractReport>("extract", "run_extract", {
          archive: archivePath,
          options: { ...req, select: [], password: pw },
        }),
      initialPw,
    );

  const doExtract = (req: ExtractRequest) =>
    guard(async () => {
      if (!archive) return;
      setDialog(null);
      setResult({ kind: "extract", report: await extractAt(archive.path, req, archive.password) });
    });

  const testAt = (archivePath: string) =>
    guard(async () => {
      const report = await withPassword((pw) => startTask<TestReport>("test", "run_test", { archive: archivePath, password: pw }));
      setResult({ kind: "test", report });
    });

  /** Runs one context-menu action. Resolves to true when it finished cleanly and nothing is left for the user to review. */
  const runQuickAction = async (a: LaunchAction): Promise<boolean> => {
    const first = a.paths[0];
    if (!first) return false;
    switch (a.action) {
      case "open":
        await openArchive(first);
        return false;
      case "extract-to":
        if (await openArchive(first)) setDialog("extract");
        return false;
      case "test":
        await testAt(first);
        return false;
      case "compress-dialog":
        await addPaths(a.paths, false);
        setDialog("create");
        return false;
      case "compress": {
        const format = a.format ?? "zip";
        const output = await suggestOutput(a.paths, format);
        let clean = false;
        await guard(async () => {
          const report = await startTask<CreateOutcome>("create", "run_create", {
            options: { format, output, sources: a.paths, level: "normal", include_root_dir: true, overwrite: false, password: null, on_unreadable: "skip" },
          });
          if (report.kind === "archive" && report.skipped.length > 0) setResult({ kind: "create", report });
          else {
            setToast(t("quick_created", { path: report.output }));
            clean = true;
          }
        });
        return clean;
      }
      default: {
        let clean = true;
        for (const p of a.paths) {
          const dir = a.action === "extract-here" ? dirNameOf(p) : await suggestExtractDir(p);
          const ok = await guard(async () => {
            const report = await extractAt(p, {
              output_dir: dir,
              select_exact: [],
              overwrite: "ask",
              restore_timestamps: true,
              restore_permissions: false,
              limits: DEFAULT_LIMITS,
            });
            if (report.failed.length > 0 || report.skipped.length > 0) {
              setResult({ kind: "extract", report });
              clean = false;
            } else setToast(t("quick_extracted", { path: report.output_dir }));
          });
          if (!ok) clean = false;
        }
        return clean;
      }
    }
  };

  const runQuickRef = useRef(runQuickAction);
  runQuickRef.current = runQuickAction;
  const quickRef = useRef({ quick: false, pending: 0, clean: true });
  const quickChain = useRef<Promise<void>>(Promise.resolve());

  const drainQuick = async () => {
    const batch = await takeQuickActions();
    const q = quickRef.current;
    if (batch.quick) q.quick = true;
    for (const action of batch.actions) {
      q.pending++;
      quickChain.current = quickChain.current.then(async () => {
        if (!(await runQuickRef.current(action))) q.clean = false;
        q.pending--;
        if (q.pending === 0 && q.quick && q.clean) window.setTimeout(() => void quitApp(), 900);
      });
    }
  };
  const drainQuickRef = useRef(drainQuick);
  drainQuickRef.current = drainQuick;

  const doTest = useCallback(
    () =>
      guard(async () => {
        if (!archive) return;
        const report = await withPassword((pw) => startTask<TestReport>("test", "run_test", { archive: archive.path, password: pw }), archive.password);
        setResult({ kind: "test", report });
      }),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [archive, guard, startTask],
  );

  const dismissAssocPrompt = () => {
    localStorage.setItem(ASSOC_PROMPT_KEY, "done");
    setAssocPrompt(false);
  };

  const setTzipDefault = () =>
    guard(async () => {
      const out = await assocApply([".tzip"]);
      if (out.blocked.length > 0) {
        setDialog("assoc");
        return;
      }
      setToast(t("assoc_done_tzip"));
      dismissAssocPrompt();
    });

  const cancelTask = () => {
    if (!task) return;
    setTask({ ...task, cancelling: true });
    void cancelJob(task.jobId);
  };

  const resolve = (r: Parameters<typeof resolveConflict>[1]) => {
    if (conflict) void resolveConflict(conflict.jobId, r);
    setConflict(null);
  };

  const openCreateDialog = useCallback(() => {
    if (sources.length > 0) setDialog("create");
  }, [sources.length]);
  const openExtractDialog = useCallback(() => {
    if (archive) setDialog("extract");
  }, [archive]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey) || busy || dialog || result || error) return;
      const k = e.key.toLowerCase();
      if (k === "o" && !e.shiftKey) {
        e.preventDefault();
        void chooseArchive();
      } else if (k === "e") {
        e.preventDefault();
        openExtractDialog();
      } else if (k === "t") {
        e.preventDefault();
        void doTest();
      } else if (k === "n" && e.shiftKey) {
        e.preventDefault();
        openCreateDialog();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [busy, dialog, result, error, chooseArchive, openExtractDialog, openCreateDialog, doTest]);

  const selectedPaths = useMemo(() => {
    if (!archive || selected.size === 0 || selected.size === archive.listing.entries.length) return [];
    const out: string[] = [];
    for (const i of selected) {
      const e = archive.listing.entries[i];
      if (e) out.push(e.path);
    }
    return out;
  }, [archive, selected]);

  const sourcesSize = sources.reduce((a, s) => a + (s.size ?? 0), 0);
  const status =
    tab === "browse" && archive
      ? `${t("status_items", { n: archive.listing.entries.length, size: formatBytes(archive.listing.total_size) })}${selected.size > 0 ? ` · ${t("status_selected", { n: selected.size })}` : ""}`
      : sources.length > 0
        ? t("status_items", { n: sources.length, size: formatBytes(sourcesSize) })
        : t("status_none");

  return (
    <I18nContext.Provider value={t}>
      <div className="app">
        <Toolbar
          busy={busy}
          canCreate={sources.length > 0}
          hasArchive={archive !== null}
          lang={lang}
          onAddFiles={() => void addFiles()}
          onAddFolder={() => void addFolder()}
          onCreate={openCreateDialog}
          onOpen={() => void chooseArchive()}
          onExtract={openExtractDialog}
          onTest={() => void doTest()}
          onShell={() => setDialog("shell")}
          onAssoc={() => setDialog("assoc")}
          onLang={setLang}
        />
        {assocPrompt && !task && (
          <div className="banner info" role="status">
            <span>{t("assoc_prompt")}</span>
            <span className="grow" />
            <button type="button" className="btn primary" onClick={() => void setTzipDefault()}>
              {t("assoc_prompt_yes")}
            </button>
            <button type="button" className="btn" onClick={() => setDialog("assoc")}>
              {t("assoc_prompt_more")}
            </button>
            <button type="button" className="btn" onClick={dismissAssocPrompt}>
              {t("assoc_prompt_no")}
            </button>
          </div>
        )}
        <div className="tabs" role="tablist">
          <button type="button" role="tab" aria-selected={tab === "create"} className={tab === "create" ? "active" : ""} onClick={() => setTab("create")}>
            {t("tab_create")}
            {sources.length > 0 && <span className="count">{sources.length}</span>}
          </button>
          <button type="button" role="tab" aria-selected={tab === "browse"} className={tab === "browse" ? "active" : ""} onClick={() => setTab("browse")}>
            {t("tab_browse")}
            {archive && <span className="count">{archive.listing.entries.length}</span>}
          </button>
        </div>
        <main className="main">
          {tab === "create" ? (
            <SourcesPanel
              sources={sources}
              onRemove={(p) => setSources((cur) => cur.filter((s) => s.path !== p))}
              onClear={() => setSources([])}
              onAddFiles={() => void addFiles()}
              onAddFolder={() => void addFolder()}
            />
          ) : archive ? (
            <ArchiveView
              archivePath={archive.path}
              listing={archive.listing}
              selected={selected}
              onSelectedChange={setSelected}
              onClose={() => {
                setArchive(null);
                setSelected(new Set());
              }}
            />
          ) : (
            <div className="empty">
              <div className="dropzone">
                <span className="logo">
                  <img src="/logo-wide.png" alt="TZip" width={220} height={102} draggable={false} />
                </span>
                <h2>{t("no_archive_title")}</h2>
                <p>{t("no_archive_hint")}</p>
                <button type="button" className="btn primary" onClick={() => void chooseArchive()}>
                  <Icon name="open" /> {t("toolbar_open")}
                </button>
              </div>
            </div>
          )}
        </main>
        {task && <TaskPanel task={task} onCancel={cancelTask} />}
        <footer className="status">
          <span>{status}</span>
          <span className="muted">{t("app_tagline")}</span>
        </footer>
        {toast && (
          <div className="toast" role="status">
            {toast}
          </div>
        )}
        {dragging && <div className="drop-overlay">{t("drop_overlay")}</div>}

        {dialog === "assoc" && (
          <AssocDialog
            onClose={() => {
              setDialog(null);
              void assocGet().then((i) => {
                if (i.entries.find((e) => e.ext === ".tzip")?.state === "ours") dismissAssocPrompt();
              });
            }}
            onToast={setToast}
            onError={setError}
          />
        )}
        {dialog === "shell" && <ShellDialog lang={lang} onClose={() => setDialog(null)} onToast={setToast} onError={setError} />}
        {dialog === "create" && <CreateDialog sources={sources} formats={formats} onClose={() => setDialog(null)} onStart={(r) => void doCreate(r)} />}
        {dialog === "extract" && archive && (
          <ExtractDialog archivePath={archive.path} listing={archive.listing} selectedPaths={selectedPaths} onClose={() => setDialog(null)} onStart={(r) => void doExtract(r)} />
        )}
        {conflict && <ConflictDialog info={conflict.info} onResolve={resolve} />}
        {pwPrompt && (
          <PasswordDialog
            invalid={pwPrompt.invalid}
            onSubmit={(pw) => {
              pwPrompt.resolve(pw);
              setPwPrompt(null);
            }}
            onCancel={() => {
              pwPrompt.resolve(null);
              setPwPrompt(null);
            }}
          />
        )}
        {overwriteConfirm && (
          <ConfirmDialog
            title={t("confirm_overwrite_title")}
            text={t("confirm_overwrite_text", { path: overwriteConfirm.path })}
            confirmLabel={t("replace")}
            onClose={() => setOverwriteConfirm(null)}
            onConfirm={() => {
              const run = overwriteConfirm.run;
              setOverwriteConfirm(null);
              run();
            }}
          />
        )}
        {result && <ResultDialog result={result} onClose={() => setResult(null)} onReveal={(p) => void reveal(p)} />}
        {error && <ErrorDialog error={error} onClose={() => setError(null)} />}
      </div>
    </I18nContext.Provider>
  );
}
