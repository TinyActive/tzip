import { useEffect, useState } from "react";
import { shellApply, shellGet, shellRemove } from "../api";
import { useT, type Key, type Lang } from "../i18n";
import { SHELL_COMPRESS_ITEMS, SHELL_EXTRACT_ITEMS, isErrorInfo, type ErrorInfo, type ShellInfo, type ShellItemId, type ShellSettings } from "../types";
import { Modal } from "./Modal";

interface Props {
  lang: Lang;
  onClose: () => void;
  onToast: (message: string) => void;
  onError: (e: ErrorInfo) => void;
}

const noteKey = (platform: string): Key => (platform === "windows" ? "shell_note_windows" : platform === "macos" ? "shell_note_macos" : "shell_note_linux");

export function ShellDialog({ lang, onClose, onToast, onError }: Props) {
  const t = useT();
  const [info, setInfo] = useState<ShellInfo | null>(null);
  const [settings, setSettings] = useState<ShellSettings | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let live = true;
    void shellGet().then((i) => {
      if (!live) return;
      setInfo(i);
      setSettings(i.settings);
    });
    return () => {
      live = false;
    };
  }, []);

  const toggle = (id: ShellItemId, on: boolean) =>
    setSettings((s) => (s ? { ...s, items: on ? [...new Set([...s.items, id])] : s.items.filter((x) => x !== id) } : s));

  const run = async (fn: () => Promise<ShellInfo>, doneKey: Key) => {
    setBusy(true);
    try {
      const i = await fn();
      setInfo(i);
      onToast(t(doneKey));
    } catch (e) {
      onError(isErrorInfo(e) ? e : { kind: "io", message: String(e) });
    } finally {
      setBusy(false);
    }
  };

  const group = (titleKey: Key, ids: ShellItemId[]) =>
    settings && (
      <fieldset className="field">
        <legend>{t(titleKey)}</legend>
        {ids.map((id) => (
          <label key={id} className="check-field">
            <input type="checkbox" checked={settings.items.includes(id)} onChange={(e) => toggle(id, e.target.checked)} disabled={busy} />
            <span>{t(`shell_item_${id}` as Key)}</span>
          </label>
        ))}
      </fieldset>
    );

  const supported = info?.status.supported ?? true;

  return (
    <Modal
      title={t("shell_title")}
      onClose={onClose}
      wide
      footer={
        <>
          <button type="button" className="btn" onClick={onClose}>
            {t("close")}
          </button>
          <span className="grow" />
          <button type="button" className="btn" disabled={busy || !info?.status.installed} onClick={() => void run(shellRemove, "shell_removed")}>
            {t("shell_remove")}
          </button>
          <button
            type="button"
            className="btn primary"
            disabled={busy || !supported || !settings || settings.items.length === 0}
            onClick={() => settings && void run(() => shellApply({ ...settings, lang }), "shell_applied")}
          >
            {t("shell_apply")}
          </button>
        </>
      }
    >
      {!info || !settings ? (
        <p>{t("loading")}</p>
      ) : (
        <div className="form">
          <p>{t("shell_intro")}</p>
          <p>
            <span className={`badge${info.status.installed ? "" : " warn"}`}>{info.status.installed ? t("shell_status_on") : t("shell_status_off")}</span>
          </p>
          {!supported && <div className="banner warn">{t("shell_unsupported")}</div>}
          {group("shell_group_compress", SHELL_COMPRESS_ITEMS)}
          {group("shell_group_extract", SHELL_EXTRACT_ITEMS)}
          <label className="check-field">
            <input type="checkbox" checked={settings.cascade} disabled={busy} onChange={(e) => setSettings({ ...settings, cascade: e.target.checked })} />
            <span>{t("shell_cascade")}</span>
          </label>
          <small className="muted">{t(noteKey(info.status.platform))}</small>
          <small className="muted wrap">{t("shell_path_hint", { path: info.app_path })}</small>
        </div>
      )}
    </Modal>
  );
}
