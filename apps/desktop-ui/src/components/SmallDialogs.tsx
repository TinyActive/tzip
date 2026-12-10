import { useState } from "react";
import { errorMessageKey, useT } from "../i18n";
import { formatBytes } from "../format";
import type { ConflictInfo, ConflictResolution, ErrorInfo } from "../types";
import { Modal } from "./Modal";

export function ErrorDialog({ error, onClose }: { error: ErrorInfo; onClose: () => void }) {
  const t = useT();
  return (
    <Modal
      title={t("error_title")}
      onClose={onClose}
      footer={
        <button type="button" className="btn primary" onClick={onClose} autoFocus>
          {t("ok")}
        </button>
      }
    >
      <p role="alert">{t(errorMessageKey(error.kind))}</p>
      <details>
        <summary>{t("technical_details")}</summary>
        <pre className="tech">{error.message}</pre>
      </details>
    </Modal>
  );
}

export function ConfirmDialog({ title, text, confirmLabel, onConfirm, onClose }: { title: string; text: string; confirmLabel: string; onConfirm: () => void; onClose: () => void }) {
  const t = useT();
  return (
    <Modal
      title={title}
      onClose={onClose}
      footer={
        <>
          <button type="button" className="btn" onClick={onClose} autoFocus>
            {t("cancel")}
          </button>
          <button type="button" className="btn danger" onClick={onConfirm}>
            {confirmLabel}
          </button>
        </>
      }
    >
      <p className="wrap">{text}</p>
    </Modal>
  );
}

export function PasswordDialog({ invalid, onSubmit, onCancel }: { invalid: boolean; onSubmit: (pw: string) => void; onCancel: () => void }) {
  const t = useT();
  const [pw, setPw] = useState("");
  return (
    <Modal
      title={t("password_title")}
      onClose={onCancel}
      footer={
        <>
          <button type="button" className="btn" onClick={onCancel}>
            {t("cancel")}
          </button>
          <button type="button" className="btn primary" disabled={pw === ""} onClick={() => onSubmit(pw)}>
            {t("ok")}
          </button>
        </>
      }
    >
      <form
        className="form"
        onSubmit={(e) => {
          e.preventDefault();
          if (pw) onSubmit(pw);
        }}
      >
        <p>{invalid ? t("password_invalid") : t("password_required")}</p>
        <label className="field">
          <span>{t("password_label")}</span>
          <input type="password" value={pw} autoFocus autoComplete="off" onChange={(e) => setPw(e.target.value)} />
        </label>
        <button type="submit" hidden />
      </form>
    </Modal>
  );
}

export function ConflictDialog({ info, onResolve }: { info: ConflictInfo; onResolve: (r: ConflictResolution) => void }) {
  const t = useT();
  const btn = (r: ConflictResolution, label: string, cls = "btn") => (
    <button type="button" className={cls} onClick={() => onResolve(r)}>
      {label}
    </button>
  );
  return (
    <Modal
      title={t("conflict_title")}
      onClose={() => onResolve("cancel")}
      closable={false}
      wide
      footer={
        <>
          {btn("cancel", t("cancel_task"))}
          <span className="grow" />
          {btn("skip", t("conflict_skip"))}
          {btn("rename", t("conflict_rename"))}
          {btn("overwrite", t("conflict_overwrite"), "btn primary")}
        </>
      }
    >
      <p className="wrap">{t("conflict_text", { name: info.entry })}</p>
      <p className="muted small wrap">{info.target}</p>
      <p>
        {t("conflict_existing")}: {formatBytes(info.existing_size)}
        {info.new_size !== null && (
          <>
            {" · "}
            {t("conflict_new")}: {formatBytes(info.new_size)}
          </>
        )}
      </p>
      <div className="row wrap-row">
        {btn("skip_all", t("conflict_skip_all"))}
        {btn("rename_all", t("conflict_rename_all"))}
        {btn("overwrite_all", t("conflict_overwrite_all"))}
      </div>
    </Modal>
  );
}
