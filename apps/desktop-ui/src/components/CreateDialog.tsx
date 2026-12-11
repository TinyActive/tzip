import { useEffect, useMemo, useRef, useState } from "react";
import { pickSavePath, suggestOutput } from "../api";
import { swapExtension, VOLUME_PRESETS, volumeBytes, type SizeUnit } from "../format";
import { useT } from "../i18n";
import type { CreateRequest, FormatId, FormatInfo, Level, PathInfo, VolumeStyle } from "../types";
import { Modal } from "./Modal";

interface Props {
  sources: PathInfo[];
  formats: FormatInfo[];
  onClose: () => void;
  onStart: (req: CreateRequest) => void;
}

export function CreateDialog({ sources, formats, onClose, onStart }: Props) {
  const t = useT();
  const singleOk = sources.length === 1 && !(sources[0]?.is_dir ?? true);
  const [format, setFormat] = useState<FormatId>("tzip");
  const [level, setLevel] = useState<Level>("normal");
  const [output, setOutput] = useState("");
  const [includeRoot, setIncludeRoot] = useState(true);
  const [password, setPassword] = useState("");
  const [password2, setPassword2] = useState("");
  const [threads, setThreads] = useState("");
  const [verify, setVerify] = useState(true);
  const [volume, setVolume] = useState("none");
  const [volumeValue, setVolumeValue] = useState("100");
  const [volumeUnit, setVolumeUnit] = useState<SizeUnit>("MiB");
  const [volumeStyle, setVolumeStyle] = useState<VolumeStyle>("numbered");
  const edited = useRef(false);
  const prevFormat = useRef<FormatId>("tzip");

  const info = formats.find((f) => f.id === format);
  const hasDir = sources.some((s) => s.is_dir);
  const sourcePaths = useMemo(() => sources.map((s) => s.path), [sources]);

  useEffect(() => {
    let live = true;
    if (!edited.current) {
      void suggestOutput(sourcePaths, format).then((p) => live && setOutput(p));
    } else {
      const prev = formats.find((f) => f.id === prevFormat.current);
      if (prev && info) setOutput((o) => swapExtension(o, prev.extension, info.extension));
    }
    prevFormat.current = format;
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [format, sourcePaths]);

  useEffect(() => {
    if (info && !info.store_level && level === "store") setLevel("normal");
  }, [info, level]);

  useEffect(() => {
    if (info) setVerify(info.parallel);
  }, [info]);

  const mismatch = !!info?.password && password !== password2;
  const splitting = !!info?.multiple_files && volume !== "none";
  const volumeSize = !splitting ? null : volume === "custom" ? volumeBytes(volumeValue, volumeUnit) : (VOLUME_PRESETS.find((p) => p.id === volume)?.bytes ?? null);
  const volumeInvalid = splitting && volumeSize === null;
  const canStart = output.trim() !== "" && !mismatch && !volumeInvalid && !!info && (info.multiple_files || singleOk);

  const browse = async () => {
    const p = await pickSavePath(output, info?.extension ?? "zip");
    if (p) {
      edited.current = true;
      setOutput(p);
    }
  };

  const submit = () => {
    if (!canStart) return;
    onStart({
      format,
      output: output.trim(),
      sources: sourcePaths,
      level,
      include_root_dir: includeRoot,
      overwrite: false,
      password: info?.password && password ? password : null,
      threads: info?.parallel && /^\d+$/.test(threads.trim()) ? Math.min(64, Number(threads.trim())) : 0,
      verify: info?.multiple_files ? verify : false,
      volume_size: volumeSize,
      volume_style: volumeSize !== null && format === "zip" ? volumeStyle : "numbered",
    });
  };

  const multi = formats.filter((f) => f.multiple_files);
  const single = formats.filter((f) => !f.multiple_files);
  const levels: Level[] = ["store", "fast", "normal", "high", "maximum"];

  return (
    <Modal
      title={t("create_title")}
      onClose={onClose}
      footer={
        <>
          <button type="button" className="btn" onClick={onClose}>
            {t("cancel")}
          </button>
          <button type="button" className="btn primary" onClick={submit} disabled={!canStart}>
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
        <label className="field">
          <span>{t("field_format")}</span>
          <select value={format} onChange={(e) => setFormat(e.target.value as FormatId)}>
            <optgroup label={t("group_multi")}>
              {multi.map((f) => (
                <option key={f.id} value={f.id}>
                  .{f.extension}
                </option>
              ))}
            </optgroup>
            <optgroup label={t("group_single")}>
              {single.map((f) => (
                <option key={f.id} value={f.id} disabled={!singleOk}>
                  .{f.extension}
                </option>
              ))}
            </optgroup>
          </select>
          {!singleOk && <small className="muted">{t("single_only_hint")}</small>}
        </label>

        <label className="field">
          <span>{t("field_level")}</span>
          <select value={level} onChange={(e) => setLevel(e.target.value as Level)}>
            {levels.map((l) => (
              <option key={l} value={l} disabled={l === "store" && !info?.store_level}>
                {t(`level_${l}` as const)}
              </option>
            ))}
          </select>
        </label>

        <div className="field">
          <label htmlFor="create-output">{t("field_output")}</label>
          <div className="row stretch">
            <input
              id="create-output"
              type="text"
              value={output}
              spellCheck={false}
              onChange={(e) => {
                edited.current = true;
                setOutput(e.target.value);
              }}
            />
            <button type="button" className="btn" onClick={() => void browse()}>
              {t("browse_btn")}
            </button>
          </div>
        </div>

        {hasDir && info?.multiple_files && (
          <label className="check-field">
            <input type="checkbox" checked={includeRoot} onChange={(e) => setIncludeRoot(e.target.checked)} />
            <span>
              {t("opt_root_dir")}
              <small className="muted block">{t("opt_root_dir_hint")}</small>
            </span>
          </label>
        )}

        {info?.parallel && (
          <label className="field">
            <span>{t("opt_threads")}</span>
            <input
              type="number"
              min={1}
              max={64}
              inputMode="numeric"
              placeholder={t("opt_threads_auto")}
              value={threads}
              onChange={(e) => setThreads(e.target.value)}
            />
            <small className="muted">{t("opt_threads_hint")}</small>
          </label>
        )}

        {info?.multiple_files && (
          <label className="check-field">
            <input type="checkbox" checked={verify} onChange={(e) => setVerify(e.target.checked)} />
            <span>
              {t("opt_verify")}
              <small className="muted block">{t("opt_verify_hint")}</small>
            </span>
          </label>
        )}

        {info?.multiple_files && (
          <div className="field">
            <label htmlFor="create-volume">{t("opt_volume")}</label>
            <select id="create-volume" value={volume} onChange={(e) => setVolume(e.target.value)}>
              <option value="none">{t("volume_none")}</option>
              {VOLUME_PRESETS.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.label}
                </option>
              ))}
              <option value="custom">{t("volume_custom")}</option>
            </select>
            {volume === "custom" && (
              <div className="row stretch">
                <input
                  type="text"
                  inputMode="decimal"
                  aria-label={t("volume_size_label")}
                  value={volumeValue}
                  onChange={(e) => setVolumeValue(e.target.value)}
                />
                <select aria-label={t("volume_size_label")} value={volumeUnit} onChange={(e) => setVolumeUnit(e.target.value as SizeUnit)}>
                  <option value="KiB">KiB</option>
                  <option value="MiB">MiB</option>
                  <option value="GiB">GiB</option>
                </select>
              </div>
            )}
            {volumeInvalid && <small className="error-text">{t("volume_size_invalid")}</small>}
            {splitting && format === "zip" && (
              <select aria-label={t("volume_style")} value={volumeStyle} onChange={(e) => setVolumeStyle(e.target.value as VolumeStyle)}>
                <option value="numbered">{t("volume_style_numbered")}</option>
                <option value="zip_span">{t("volume_style_zip")}</option>
              </select>
            )}
            <small className="muted">{t("opt_volume_hint")}</small>
          </div>
        )}
        {info?.password && (
          <>
            <label className="field">
              <span>{t("field_password")}</span>
              <input type="password" value={password} autoComplete="new-password" onChange={(e) => setPassword(e.target.value)} />
              <small className="muted">{t(info.parallel ? "password_hint_tzip" : "password_hint")}</small>
            </label>
            {password && (
              <label className="field">
                <span>{t("field_password2")}</span>
                <input type="password" value={password2} autoComplete="new-password" onChange={(e) => setPassword2(e.target.value)} />
                {mismatch && <small className="error-text">{t("password_mismatch")}</small>}
              </label>
            )}
          </>
        )}
        <button type="submit" hidden />
      </form>
    </Modal>
  );
}
