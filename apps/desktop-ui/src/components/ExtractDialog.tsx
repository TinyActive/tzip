import { useEffect, useMemo, useState } from "react";
import { pickDirectory, suggestExtractDir } from "../api";
import { dirNameOf, formatBytes } from "../format";
import { useT } from "../i18n";
import { DEFAULT_LIMITS, type ArchiveListing, type ExtractRequest, type OverwritePolicy } from "../types";
import { Modal } from "./Modal";

interface Props {
  archivePath: string;
  listing: ArchiveListing;
  selectedPaths: string[];
  onClose: () => void;
  onStart: (req: ExtractRequest) => void;
}

const GIB = 1024 ** 3;

function coveredBy(path: string, selected: ReadonlySet<string>): boolean {
  if (selected.has(path)) return true;
  for (let i = path.indexOf("/"); i >= 0; i = path.indexOf("/", i + 1)) {
    if (selected.has(path.slice(0, i))) return true;
  }
  return false;
}

export function ExtractDialog({ archivePath, listing, selectedPaths, onClose, onStart }: Props) {
  const t = useT();
  const [dest, setDest] = useState("");
  const [destMode, setDestMode] = useState<"same_name" | "same_dir" | "other">("same_name");
  const [scope, setScope] = useState<"all" | "selected">(selectedPaths.length > 0 ? "selected" : "all");
  const [policy, setPolicy] = useState<OverwritePolicy>("ask");
  const [timestamps, setTimestamps] = useState(true);
  const [permissions, setPermissions] = useState(false);
  const [limits, setLimits] = useState({
    total: DEFAULT_LIMITS.max_total_size / GIB,
    entry: DEFAULT_LIMITS.max_entry_size / GIB,
    entries: DEFAULT_LIMITS.max_entries,
    ratio: DEFAULT_LIMITS.max_ratio,
  });

  useEffect(() => {
    let live = true;
    void suggestExtractDir(archivePath).then((p) => live && setDest((d) => d || p));
    return () => {
      live = false;
    };
  }, [archivePath]);

  const chooseMode = async (mode: typeof destMode) => {
    setDestMode(mode);
    if (mode === "same_name") setDest(await suggestExtractDir(archivePath));
    else if (mode === "same_dir") setDest(dirNameOf(archivePath));
    else {
      const p = await pickDirectory(dirNameOf(archivePath));
      if (p) setDest(p);
    }
  };

  const preview = useMemo(() => {
    const sel = new Set(selectedPaths);
    const names: string[] = [];
    let count = 0;
    let bytes = 0;
    for (const e of listing.entries) {
      if (e.unsafe_reason || e.kind === "symlink" || e.kind === "hard_link" || e.kind === "other") continue;
      if (scope === "selected" && !coveredBy(e.path, sel)) continue;
      count++;
      if (e.kind === "file") bytes += e.size;
      if (names.length < 6) names.push(e.path);
    }
    return { count, bytes, names };
  }, [listing, scope, selectedPaths]);

  const canStart = dest.trim() !== "" && preview.count > 0;

  const submit = () => {
    if (!canStart) return;
    onStart({
      output_dir: dest.trim(),
      select_exact: scope === "selected" ? selectedPaths : [],
      overwrite: policy,
      restore_timestamps: timestamps,
      restore_permissions: permissions,
      limits: {
        ...DEFAULT_LIMITS,
        max_total_size: Math.round(limits.total * GIB),
        max_entry_size: Math.round(limits.entry * GIB),
        max_entries: Math.round(limits.entries),
        max_ratio: Math.round(limits.ratio),
      },
    });
  };

  const num = (v: string) => (Number.isFinite(Number(v)) && Number(v) >= 0 ? Number(v) : 0);

  return (
    <Modal
      title={t("extract_title")}
      onClose={onClose}
      footer={
        <>
          <button type="button" className="btn" onClick={onClose}>
            {t("cancel")}
          </button>
          <button type="button" className="btn primary" disabled={!canStart} onClick={submit}>
            {t("start")}
          </button>
        </>
      }
    >
      <form
        className="form"
        onSubmit={(e) => {
          e.preventDefault();
          submit();
        }}
      >
        {listing.unsafe_entry_count > 0 && (
          <div className="banner warn" role="alert">
            {t("unsafe_banner", { n: listing.unsafe_entry_count })}
          </div>
        )}
        <fieldset className="field">
          <legend>{t("field_dest")}</legend>
          {(["same_name", "same_dir", "other"] as const).map((m) => (
            <label key={m} className="radio">
              <input type="radio" name="dest-mode" checked={destMode === m} onChange={() => void chooseMode(m)} />
              <span>{t(`dest_${m}` as const)}</span>
            </label>
          ))}
          <input
            type="text"
            value={dest}
            spellCheck={false}
            aria-label={t("field_dest")}
            onChange={(e) => {
              setDest(e.target.value);
              setDestMode("other");
            }}
          />
        </fieldset>

        <fieldset className="field">
          <legend>{t("field_scope")}</legend>
          <label className="radio">
            <input type="radio" name="scope" checked={scope === "all"} onChange={() => setScope("all")} />
            <span>{t("scope_all")}</span>
          </label>
          <label className="radio">
            <input type="radio" name="scope" checked={scope === "selected"} disabled={selectedPaths.length === 0} onChange={() => setScope("selected")} />
            <span>{t("scope_selected", { n: selectedPaths.length })}</span>
          </label>
        </fieldset>

        <div className="preview" aria-live="polite">
          <div>{t("preview_extract", { n: preview.count, size: formatBytes(preview.bytes) })}</div>
          <ul>
            {preview.names.map((n) => (
              <li key={n}>{n}</li>
            ))}
            {preview.count > preview.names.length && <li className="muted">{t("preview_more", { n: preview.count - preview.names.length })}</li>}
          </ul>
        </div>

        <label className="field">
          <span>{t("field_conflict")}</span>
          <select value={policy} onChange={(e) => setPolicy(e.target.value as OverwritePolicy)}>
            {(["ask", "skip", "rename", "overwrite"] as const).map((p) => (
              <option key={p} value={p}>
                {t(`policy_${p}` as const)}
              </option>
            ))}
          </select>
          {policy === "overwrite" && <small className="error-text">{t("overwrite_warning")}</small>}
        </label>

        <label className="check-field">
          <input type="checkbox" checked={timestamps} onChange={(e) => setTimestamps(e.target.checked)} />
          <span>{t("opt_timestamps")}</span>
        </label>
        <label className="check-field">
          <input type="checkbox" checked={permissions} onChange={(e) => setPermissions(e.target.checked)} />
          <span>{t("opt_permissions")}</span>
        </label>

        <details className="advanced">
          <summary>{t("advanced")}</summary>
          <div className="grid2">
            <label className="field">
              <span>{t("limit_total")}</span>
              <input type="number" min={0} step="any" value={limits.total} onChange={(e) => setLimits({ ...limits, total: num(e.target.value) })} />
            </label>
            <label className="field">
              <span>{t("limit_entry")}</span>
              <input type="number" min={0} step="any" value={limits.entry} onChange={(e) => setLimits({ ...limits, entry: num(e.target.value) })} />
            </label>
            <label className="field">
              <span>{t("limit_entries")}</span>
              <input type="number" min={1} value={limits.entries} onChange={(e) => setLimits({ ...limits, entries: num(e.target.value) })} />
            </label>
            <label className="field">
              <span>{t("limit_ratio")}</span>
              <input type="number" min={0} value={limits.ratio} onChange={(e) => setLimits({ ...limits, ratio: num(e.target.value) })} />
            </label>
          </div>
        </details>
        <button type="submit" hidden />
      </form>
    </Modal>
  );
}
