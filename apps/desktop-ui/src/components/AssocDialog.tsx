import { useEffect, useMemo, useState } from "react";
import { assocApply, assocGet, assocOpenSettings, assocRemove } from "../api";
import { useT } from "../i18n";
import { isErrorInfo, type AssocEntry, type AssocInfo, type ErrorInfo } from "../types";
import { Modal } from "./Modal";

interface Props {
  onClose: () => void;
  onToast: (message: string) => void;
  onError: (e: ErrorInfo) => void;
}

export function AssocDialog({ onClose, onToast, onError }: Props) {
  const t = useT();
  const [info, setInfo] = useState<AssocInfo | null>(null);
  const [wanted, setWanted] = useState<ReadonlySet<string>>(new Set());
  const [blocked, setBlocked] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let live = true;
    void assocGet().then((i) => {
      if (!live) return;
      setInfo(i);
      setWanted(new Set(i.entries.filter((e) => e.state === "ours" || e.ext === ".tzip").map((e) => e.ext)));
    });
    return () => {
      live = false;
    };
  }, []);

  const entries = useMemo(() => info?.entries ?? [], [info]);
  const toAdd = useMemo(() => entries.filter((e) => wanted.has(e.ext) && e.state !== "ours").map((e) => e.ext), [entries, wanted]);
  const toRemove = useMemo(() => entries.filter((e) => !wanted.has(e.ext) && e.state === "ours").map((e) => e.ext), [entries, wanted]);

  const toggle = (ext: string, on: boolean) =>
    setWanted((cur) => {
      const next = new Set(cur);
      if (on) next.add(ext);
      else next.delete(ext);
      return next;
    });

  const apply = async () => {
    setBusy(true);
    try {
      let latest = info;
      if (toRemove.length > 0) latest = await assocRemove(toRemove);
      let stuck: string[] = [];
      if (toAdd.length > 0) {
        const out = await assocApply(toAdd);
        latest = out.info;
        stuck = out.blocked;
      }
      if (latest) setInfo(latest);
      setBlocked(stuck);
      onToast(t("assoc_applied"));
      if (stuck.length === 0) onClose();
    } catch (e) {
      onError(isErrorInfo(e) ? e : { kind: "io", message: String(e) });
    } finally {
      setBusy(false);
    }
  };

  const stateText = (e: AssocEntry) =>
    e.state === "ours" ? t("assoc_state_ours") : e.state === "other" ? t("assoc_state_other", { name: e.other ?? "?" }) : t("assoc_state_none");

  const supported = info?.supported ?? true;

  return (
    <Modal
      title={t("assoc_title")}
      onClose={onClose}
      footer={
        <>
          <button type="button" className="btn" onClick={onClose}>
            {t("close")}
          </button>
          <span className="grow" />
          <button type="button" className="btn primary" disabled={busy || !supported || (toAdd.length === 0 && toRemove.length === 0)} onClick={() => void apply()}>
            {t("assoc_apply")}
          </button>
        </>
      }
    >
      {!info ? (
        <p>{t("loading")}</p>
      ) : !supported ? (
        <div className="banner warn">{t("assoc_unsupported")}</div>
      ) : (
        <div className="form">
          <p>{t("assoc_intro")}</p>
          <div className="row">
            <button type="button" className="btn" disabled={busy} onClick={() => setWanted(new Set([".tzip"]))}>
              {t("assoc_preset_tzip")}
            </button>
            <button type="button" className="btn" disabled={busy} onClick={() => setWanted(new Set(entries.map((e) => e.ext)))}>
              {t("assoc_preset_all")}
            </button>
          </div>
          <fieldset className="field">
            {entries.map((e) => (
              <label key={e.ext} className="check-field">
                <input type="checkbox" checked={wanted.has(e.ext)} disabled={busy} onChange={(ev) => toggle(e.ext, ev.target.checked)} />
                <span>
                  <strong>{e.ext}</strong> <small className={`muted${e.state === "other" ? " warn-text" : ""}`}>{stateText(e)}</small>
                </span>
              </label>
            ))}
          </fieldset>
          {blocked.length > 0 && (
            <div className="banner warn">
              <span>{t("assoc_blocked", { list: blocked.join(", ") })}</span>
              <span className="grow" />
              <button type="button" className="btn" onClick={() => void assocOpenSettings()}>
                {t("assoc_open_settings")}
              </button>
            </div>
          )}
        </div>
      )}
    </Modal>
  );
}
