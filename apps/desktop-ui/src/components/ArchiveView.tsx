import { useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent, type MouseEvent } from "react";
import { useT } from "../i18n";
import { crcHex, fileNameOf, formatBytes, formatDate, octal, splitPath } from "../format";
import type { ArchiveEntry, ArchiveListing } from "../types";
import { Icon } from "./Icons";

const ROW_H = 30;
const OVERSCAN = 8;

type SortKey = "archive" | "path" | "size" | "packed" | "modified" | "kind";

interface Props {
  archivePath: string;
  listing: ArchiveListing;
  selected: ReadonlySet<number>;
  onSelectedChange: (s: Set<number>) => void;
  onClose: () => void;
}

function kindLabelKey(e: ArchiveEntry) {
  switch (e.kind) {
    case "dir":
      return "type_dir" as const;
    case "file":
      return "type_file" as const;
    case "symlink":
      return "type_symlink" as const;
    case "hard_link":
      return "type_hard_link" as const;
    default:
      return "type_other" as const;
  }
}

export function ArchiveView({ archivePath, listing, selected, onSelectedChange, onClose }: Props) {
  const t = useT();
  const { entries } = listing;
  const [query, setQuery] = useState("");
  const [sort, setSort] = useState<{ key: SortKey; dir: 1 | -1 }>({ key: "archive", dir: 1 });
  const [focusPos, setFocusPos] = useState<number | null>(null);
  const [anchor, setAnchor] = useState<number | null>(null);
  const [detail, setDetail] = useState<number | null>(null);
  const [scrollTop, setScrollTop] = useState(0);
  const [height, setHeight] = useState(400);
  const scroller = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const el = scroller.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setHeight(el.clientHeight));
    ro.observe(el);
    setHeight(el.clientHeight);
    return () => ro.disconnect();
  }, []);

  const order = useMemo(() => {
    const q = query.trim().toLowerCase();
    const idx: number[] = [];
    for (let i = 0; i < entries.length; i++) {
      const e = entries[i];
      if (e && (q === "" || e.path.toLowerCase().includes(q))) idx.push(i);
    }
    if (sort.key !== "archive") {
      const get = (i: number): string | number => {
        const e = entries[i] as ArchiveEntry;
        switch (sort.key) {
          case "size":
            return e.size;
          case "packed":
            return e.compressed_size ?? -1;
          case "modified":
            return e.modified ?? -1;
          case "kind":
            return e.kind;
          default:
            return e.path.toLowerCase();
        }
      };
      idx.sort((a, b) => {
        const x = get(a);
        const y = get(b);
        return (x < y ? -1 : x > y ? 1 : 0) * sort.dir;
      });
    }
    return idx;
  }, [entries, query, sort]);

  const toggleSort = (key: SortKey) => setSort((s) => (s.key === key ? { key, dir: (s.dir * -1) as 1 | -1 } : { key, dir: 1 }));

  const select = useCallback(
    (pos: number, mods: { ctrl: boolean; shift: boolean }) => {
      const idx = order[pos];
      if (idx === undefined) return;
      let next: Set<number>;
      if (mods.shift && anchor !== null) {
        next = mods.ctrl ? new Set(selected) : new Set();
        const [a, b] = anchor < pos ? [anchor, pos] : [pos, anchor];
        for (let p = a; p <= b; p++) {
          const i = order[p];
          if (i !== undefined) next.add(i);
        }
      } else if (mods.ctrl) {
        next = new Set(selected);
        if (next.has(idx)) next.delete(idx);
        else next.add(idx);
        setAnchor(pos);
      } else {
        next = new Set([idx]);
        setAnchor(pos);
      }
      setFocusPos(pos);
      setDetail(idx);
      onSelectedChange(next);
    },
    [order, anchor, selected, onSelectedChange],
  );

  const ensureVisible = (pos: number) => {
    const el = scroller.current;
    if (!el) return;
    const top = pos * ROW_H;
    if (top < el.scrollTop) el.scrollTop = top;
    else if (top + ROW_H > el.scrollTop + el.clientHeight) el.scrollTop = top + ROW_H - el.clientHeight;
  };

  const onKeyDown = (ev: KeyboardEvent<HTMLDivElement>) => {
    const mods = { ctrl: ev.ctrlKey || ev.metaKey, shift: ev.shiftKey };
    const cur = focusPos ?? -1;
    const move = (pos: number) => {
      const p = Math.max(0, Math.min(order.length - 1, pos));
      ev.preventDefault();
      if (mods.shift) select(p, { ctrl: false, shift: true });
      else select(p, { ctrl: false, shift: false });
      ensureVisible(p);
    };
    if (ev.key === "ArrowDown") move(cur + 1);
    else if (ev.key === "ArrowUp") move(cur - 1);
    else if (ev.key === "PageDown") move(cur + Math.floor(height / ROW_H));
    else if (ev.key === "PageUp") move(cur - Math.floor(height / ROW_H));
    else if (ev.key === "Home") move(0);
    else if (ev.key === "End") move(order.length - 1);
    else if (ev.key === " " && cur >= 0) {
      ev.preventDefault();
      select(cur, { ctrl: true, shift: false });
    } else if ((ev.key === "a" || ev.key === "A") && mods.ctrl) {
      ev.preventDefault();
      onSelectedChange(new Set(order));
    }
  };

  const first = Math.max(0, Math.floor(scrollTop / ROW_H) - OVERSCAN);
  const last = Math.min(order.length, Math.ceil((scrollTop + height) / ROW_H) + OVERSCAN);
  const rows = [];
  for (let pos = first; pos < last; pos++) {
    const idx = order[pos] as number;
    const e = entries[idx] as ArchiveEntry;
    const { dir, base } = splitPath(e.path);
    const isSel = selected.has(idx);
    rows.push(
      <div
        key={idx}
        id={`row-${pos}`}
        role="option"
        aria-selected={isSel}
        className={`arow${isSel ? " selected" : ""}${focusPos === pos ? " focused" : ""}${e.unsafe_reason ? " unsafe" : ""}`}
        style={{ transform: `translateY(${pos * ROW_H}px)` }}
        onClick={(ev: MouseEvent) => select(pos, { ctrl: ev.ctrlKey || ev.metaKey, shift: ev.shiftKey })}
        onDoubleClick={() => setDetail(idx)}
      >
        <span className="acell check">
          <input
            type="checkbox"
            tabIndex={-1}
            checked={isSel}
            aria-label={e.path}
            onClick={(ev) => ev.stopPropagation()}
            onChange={() => select(pos, { ctrl: true, shift: false })}
          />
        </span>
        <span className="acell name" title={e.path}>
          <Icon name={e.kind === "dir" ? "folder" : e.kind === "file" ? "file" : "link"} size={16} />
          <span className="dir">{dir}</span>
          <span className="base">{base}</span>
          {e.encrypted && <Icon name="lock" size={13} />}
          {e.unsafe_reason && <Icon name="warn" size={13} />}
        </span>
        <span className="acell num">{e.kind === "file" ? formatBytes(e.size) : ""}</span>
        <span className="acell num">{e.compressed_size !== null && e.kind === "file" ? formatBytes(e.compressed_size) : ""}</span>
        <span className="acell">{formatDate(e.modified)}</span>
        <span className="acell">{t(kindLabelKey(e))}</span>
      </div>,
    );
  }

  const header = (key: SortKey, label: string, cls = "") => (
    <button type="button" className={`ahead ${cls}`} onClick={() => toggleSort(key)} aria-sort={sort.key === key ? (sort.dir === 1 ? "ascending" : "descending") : "none"}>
      {label}
      {sort.key === key && <Icon name={sort.dir === 1 ? "up" : "down"} size={12} />}
    </button>
  );

  const detailEntry = detail !== null ? entries[detail] : undefined;
  const allSelected = order.length > 0 && order.every((i) => selected.has(i));

  return (
    <div className="archive-view">
      <div className="archive-head">
        <div className="archive-title">
          <strong title={archivePath}>{fileNameOf(archivePath)}</strong>
          <span className="badge">{listing.format.replace("_", ".").toUpperCase()}</span>
          {listing.encrypted && (
            <span className="badge">
              <Icon name="lock" size={12} /> {t("encrypted_badge")}
            </span>
          )}
          <span className="muted">
            {t("result_files", { files: listing.file_count, dirs: listing.dir_count })} · {formatBytes(listing.total_size)} · {formatBytes(listing.archive_size)}
            {listing.volume_count > 1 && <> · {t("result_volumes", { n: listing.volume_count })}</>}
          </span>
        </div>
        <div className="row">
          <label className="search">
            <Icon name="search" size={16} />
            <input type="search" value={query} placeholder={t("search_placeholder")} onChange={(e) => setQuery(e.target.value)} aria-label={t("search_placeholder")} />
          </label>
          <button type="button" className="btn" onClick={() => onSelectedChange(allSelected ? new Set() : new Set(order))}>
            {t("select_all")}
          </button>
          <button type="button" className="btn" onClick={onClose}>
            {t("close_archive")}
          </button>
        </div>
      </div>
      {listing.unsafe_entry_count > 0 && (
        <div className="banner warn" role="alert">
          <Icon name="warn" /> {t("unsafe_banner", { n: listing.unsafe_entry_count })}
        </div>
      )}
      <div className="archive-body">
        <div className="agrid">
          <div className="arow aheadrow" role="row">
            <span className="acell check" />
            {header("path", t("col_name"), "name")}
            {header("size", t("col_size"), "num")}
            {header("packed", t("col_packed"), "num")}
            {header("modified", t("col_modified"))}
            {header("kind", t("col_type"))}
          </div>
          <div
            ref={scroller}
            className="ascroll"
            role="listbox"
            aria-multiselectable="true"
            aria-label={fileNameOf(archivePath)}
            aria-activedescendant={focusPos !== null ? `row-${focusPos}` : undefined}
            tabIndex={0}
            onKeyDown={onKeyDown}
            onScroll={(e) => setScrollTop(e.currentTarget.scrollTop)}
          >
            <div style={{ height: order.length * ROW_H, position: "relative" }}>{rows}</div>
            {order.length === 0 && <div className="empty-inline">{t("empty_filter")}</div>}
          </div>
        </div>
        {detailEntry && (
          <aside className="detail" aria-label={t("details")}>
            <h3>{t("details")}</h3>
            <dl>
              <dt>{t("detail_path")}</dt>
              <dd className="wrap">{detailEntry.path}</dd>
              <dt>{t("detail_kind")}</dt>
              <dd>{t(kindLabelKey(detailEntry))}</dd>
              {detailEntry.kind === "file" && (
                <>
                  <dt>{t("detail_size")}</dt>
                  <dd>{formatBytes(detailEntry.size)}</dd>
                </>
              )}
              {detailEntry.compressed_size !== null && detailEntry.kind === "file" && (
                <>
                  <dt>{t("detail_packed")}</dt>
                  <dd>{formatBytes(detailEntry.compressed_size)}</dd>
                </>
              )}
              {detailEntry.crc32 !== null && detailEntry.kind === "file" && (
                <>
                  <dt>{t("detail_crc")}</dt>
                  <dd>{crcHex(detailEntry.crc32)}</dd>
                </>
              )}
              {detailEntry.mode !== null && (
                <>
                  <dt>{t("detail_mode")}</dt>
                  <dd>{octal(detailEntry.mode)}</dd>
                </>
              )}
              {detailEntry.modified !== null && (
                <>
                  <dt>{t("detail_modified")}</dt>
                  <dd>{formatDate(detailEntry.modified)}</dd>
                </>
              )}
              <dt>{t("detail_encrypted")}</dt>
              <dd>{detailEntry.encrypted ? t("yes") : t("no")}</dd>
              {detailEntry.link_target && (
                <>
                  <dt>{t("detail_link")}</dt>
                  <dd className="wrap">{detailEntry.link_target}</dd>
                </>
              )}
              {detailEntry.unsafe_reason && (
                <>
                  <dt>{t("detail_unsafe")}</dt>
                  <dd className="wrap warn-text">{detailEntry.unsafe_reason}</dd>
                </>
              )}
            </dl>
          </aside>
        )}
      </div>
    </div>
  );
}
