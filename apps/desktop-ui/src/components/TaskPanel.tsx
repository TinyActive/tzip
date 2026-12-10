import { formatBytes, formatDuration } from "../format";
import { useT, type Key } from "../i18n";
import type { Progress } from "../types";

export type TaskKind = "list" | "create" | "extract" | "test";

export interface Task {
  jobId: number;
  kind: TaskKind;
  progress: Progress | null;
  cancelling: boolean;
}

const titles: Record<TaskKind, Key> = {
  list: "task_list",
  create: "task_create",
  extract: "task_extract",
  test: "task_test",
};

export function TaskPanel({ task, onCancel }: { task: Task; onCancel: () => void }) {
  const t = useT();
  const p = task.progress;
  const fraction = p?.fraction ?? null;
  const percent = fraction !== null ? Math.round(fraction * 100) : null;
  return (
    <section className="task" aria-live="polite">
      <div className="task-head">
        <strong>{p?.phase === "scanning" ? t("scanning") : p?.phase === "verifying" ? t("verifying") : t(titles[task.kind])}</strong>
        <button type="button" className="btn" onClick={onCancel} disabled={task.cancelling}>
          {task.cancelling ? t("cancelling") : t("cancel_task")}
        </button>
      </div>
      <div
        className={`bar${percent === null ? " indeterminate" : ""}`}
        role="progressbar"
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={percent ?? undefined}
        aria-label={t(titles[task.kind])}
      >
        <div className="bar-fill" style={percent !== null ? { width: `${percent}%` } : undefined} />
      </div>
      <div className="task-meta">
        <span className="task-file" title={p?.current ?? ""}>
          {p?.current ?? ""}
        </span>
        {p && (
          <span className="task-stats">
            {percent !== null && <span>{percent}%</span>}
            {p.bytes_done > 0 && (
              <span>
                {formatBytes(p.bytes_done)}
                {p.bytes_total !== null ? ` / ${formatBytes(p.bytes_total)}` : ""}
              </span>
            )}
            {p.entries_total !== null ? <span>{t("files_count", { done: p.entries_done, total: p.entries_total })}</span> : p.entries_done > 0 && <span>{t("files_count_unknown", { done: p.entries_done })}</span>}
            {p.speed_bps > 0 && (
              <span>
                {t("speed")}: {formatBytes(p.speed_bps)}/s
              </span>
            )}
            {p.eta_secs !== null && p.eta_secs > 0 && (
              <span>
                {t("eta")}: {formatDuration(p.eta_secs)}
              </span>
            )}
          </span>
        )}
      </div>
    </section>
  );
}
