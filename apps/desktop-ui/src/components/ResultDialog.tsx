import type { ReactNode } from "react";
import { formatBytes, formatDuration } from "../format";
import { errorMessageKey, useT } from "../i18n";
import type { CreateOutcome, ExtractReport, FailedItem, SkippedItem, TestReport } from "../types";
import { Modal } from "./Modal";

export type ResultInfo =
  | { kind: "create"; report: CreateOutcome }
  | { kind: "extract"; report: ExtractReport }
  | { kind: "test"; report: TestReport };

interface Props {
  result: ResultInfo;
  onClose: () => void;
  onReveal: (path: string) => void;
}

const MAX_LIST = 300;

function SkippedList({ title, items }: { title: string; items: SkippedItem[] }) {
  if (items.length === 0) return null;
  return (
    <details className="result-list" open={items.length <= 5}>
      <summary>{title}</summary>
      <ul>
        {items.slice(0, MAX_LIST).map((s, i) => (
          <li key={i}>
            <code>{s.path}</code> <span className="muted">{s.reason}</span>
          </li>
        ))}
        {items.length > MAX_LIST && <li className="muted">… {items.length - MAX_LIST}</li>}
      </ul>
    </details>
  );
}

function FailedList({ title, items }: { title: string; items: FailedItem[] }) {
  const t = useT();
  if (items.length === 0) return null;
  return (
    <details className="result-list" open>
      <summary>{title}</summary>
      <ul>
        {items.slice(0, MAX_LIST).map((f, i) => (
          <li key={i}>
            <code>{f.path}</code> <span className="error-text">{t(errorMessageKey(f.error.kind))}</span>
            <div className="muted small">{f.error.message}</div>
          </li>
        ))}
        {items.length > MAX_LIST && <li className="muted">… {items.length - MAX_LIST}</li>}
      </ul>
    </details>
  );
}

export function ResultDialog({ result, onClose, onReveal }: Props) {
  const t = useT();
  let title: string;
  let body: ReactNode;
  let revealPath: string | null = null;

  if (result.kind === "create") {
    const r = result.report;
    title = t("result_created");
    revealPath = r.output;
    body = (
      <>
        <p>
          <code className="wrap">{r.output}</code>
        </p>
        <p>
          {r.kind === "archive" && <>{t("result_files", { files: r.files, dirs: r.directories })} · </>}
          {t("result_ratio", { from: formatBytes(r.bytes_in), to: formatBytes(r.bytes_out) })} · {formatDuration(r.duration_secs)}
          {r.kind === "archive" && r.threads_used > 1 && <> · {t("result_threads", { n: r.threads_used })}</>}
          {r.kind === "archive" && r.verified && <> · {t("result_verified")}</>}
          {r.kind === "archive" && r.volumes.length > 1 && <> · {t("result_volumes", { n: r.volumes.length })}</>}
        </p>
        {r.kind === "archive" && <SkippedList title={t("result_skipped", { n: r.skipped.length })} items={r.skipped} />}
        {r.kind === "archive" && r.warnings.length > 0 && (
          <SkippedList title={t("result_warnings", { n: r.warnings.length })} items={r.warnings.map((w) => ({ path: w, reason: "" }))} />
        )}
      </>
    );
  } else if (result.kind === "extract") {
    const r = result.report;
    title = r.failed.length > 0 ? t("result_extracted_errors") : t("result_extracted");
    revealPath = r.output_dir;
    body = (
      <>
        <p>
          <code className="wrap">{r.output_dir}</code>
        </p>
        <p>
          {t("result_files", { files: r.files, dirs: r.directories })} · {formatBytes(r.bytes)} · {formatDuration(r.duration_secs)}
        </p>
        <FailedList title={t("result_failed", { n: r.failed.length })} items={r.failed} />
        <SkippedList title={t("result_skipped", { n: r.skipped.length })} items={r.skipped} />
      </>
    );
  } else {
    const r = result.report;
    title = r.issues.length === 0 ? t("result_test_ok") : t("result_test_bad");
    body = (
      <>
        <p>
          {t("result_files", { files: r.files, dirs: r.directories })} · {formatBytes(r.bytes)} · {formatDuration(r.duration_secs)}
        </p>
        <FailedList title={t("result_failed", { n: r.issues.length })} items={r.issues} />
        <SkippedList title={t("result_unsafe", { n: r.unsafe_entries.length })} items={r.unsafe_entries} />
      </>
    );
  }

  return (
    <Modal
      title={title}
      onClose={onClose}
      wide
      footer={
        <>
          {revealPath && (
            <button type="button" className="btn" onClick={() => onReveal(revealPath)}>
              {t("show_in_folder")}
            </button>
          )}
          <button type="button" className="btn primary" onClick={onClose} autoFocus>
            {t("close")}
          </button>
        </>
      }
    >
      {body}
    </Modal>
  );
}
