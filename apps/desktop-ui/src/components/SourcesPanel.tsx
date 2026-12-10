import { useT } from "../i18n";
import { dirNameOf, formatBytes } from "../format";
import type { PathInfo } from "../types";
import { Icon } from "./Icons";

interface Props {
  sources: PathInfo[];
  onRemove: (path: string) => void;
  onClear: () => void;
  onAddFiles: () => void;
  onAddFolder: () => void;
}

export function SourcesPanel({ sources, onRemove, onClear, onAddFiles, onAddFolder }: Props) {
  const t = useT();
  if (sources.length === 0) {
    return (
      <div className="empty">
        <div className="dropzone">
          <Icon name="archive" size={44} />
          <h2>{t("drop_title")}</h2>
          <p>{t("drop_hint")}</p>
          <div className="row">
            <button type="button" className="btn" onClick={onAddFiles}>
              <Icon name="plus" /> {t("toolbar_add_files")}
            </button>
            <button type="button" className="btn" onClick={onAddFolder}>
              <Icon name="folderPlus" /> {t("toolbar_add_folder")}
            </button>
          </div>
        </div>
      </div>
    );
  }
  return (
    <div className="panel">
      <div className="panel-head">
        <strong>{t("sources_count", { n: sources.length })}</strong>
        <button type="button" className="link-btn" onClick={onClear}>
          {t("clear_all")}
        </button>
      </div>
      <ul className="source-list">
        {sources.map((s) => (
          <li key={s.path} className="source-row">
            <span className="source-icon">
              <Icon name={s.is_symlink ? "link" : s.is_dir ? "folder" : "file"} />
            </span>
            <span className="source-main">
              <span className="source-name">{s.name}</span>
              <span className="source-path" title={s.path}>
                {dirNameOf(s.path)}
              </span>
              {s.is_symlink && <span className="badge warn">{t("symlink_warning")}</span>}
            </span>
            <span className="source-size">{s.size !== null ? formatBytes(s.size) : t("type_dir")}</span>
            <button type="button" className="icon-btn" aria-label={`${t("remove")}: ${s.name}`} title={t("remove")} onClick={() => onRemove(s.path)}>
              <Icon name="close" size={16} />
            </button>
          </li>
        ))}
      </ul>
    </div>
  );
}
