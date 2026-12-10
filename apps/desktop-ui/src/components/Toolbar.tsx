import { Icon, type IconName } from "./Icons";
import { useT } from "../i18n";
import type { Lang } from "../i18n";

interface Props {
  busy: boolean;
  canCreate: boolean;
  hasArchive: boolean;
  lang: Lang;
  onAddFiles: () => void;
  onAddFolder: () => void;
  onCreate: () => void;
  onOpen: () => void;
  onExtract: () => void;
  onTest: () => void;
  onShell: () => void;
  onAssoc: () => void;
  onLang: (l: Lang) => void;
}

export function Toolbar(p: Props) {
  const t = useT();
  const btn = (icon: IconName, label: string, onClick: () => void, disabled: boolean, shortcut?: string, primary = false, secondary = false) => (
    <button
      type="button"
      className={`tool-btn${primary ? " primary" : ""}${secondary ? " secondary" : ""}`}
      onClick={onClick}
      disabled={disabled}
      title={shortcut ? `${label} (${shortcut})` : label}
      aria-label={label}
    >
      <Icon name={icon} />
      <span className="lbl">{label}</span>
    </button>
  );
  return (
    <div className="toolbar" role="toolbar" aria-label="TZip">
      <span className="brand">
        <img src="/logo-wide.png" alt="TZip" width={60} height={28} draggable={false} />
      </span>
      <span className="sep" />
      {btn("plus", t("toolbar_add_files"), p.onAddFiles, false)}
      {btn("folderPlus", t("toolbar_add_folder"), p.onAddFolder, false)}
      {btn("archive", t("toolbar_create"), p.onCreate, p.busy || !p.canCreate, "Ctrl+Shift+N", true)}
      <span className="sep" />
      {btn("open", t("toolbar_open"), p.onOpen, p.busy, "Ctrl+O")}
      {btn("extract", t("toolbar_extract"), p.onExtract, p.busy || !p.hasArchive, "Ctrl+E")}
      {btn("check", t("toolbar_test"), p.onTest, p.busy || !p.hasArchive, "Ctrl+T")}
      <span className="grow" />
      {btn("link", t("toolbar_assoc"), p.onAssoc, false, undefined, false, true)}
      {btn("menu", t("toolbar_shell"), p.onShell, false, undefined, false, true)}
      <label className="lang">
        <span className="sr-only">{t("toolbar_language")}</span>
        <select value={p.lang} onChange={(e) => p.onLang(e.target.value as Lang)} aria-label={t("toolbar_language")}>
          <option value="vi">Tiếng Việt</option>
          <option value="en">English</option>
        </select>
      </label>
    </div>
  );
}
