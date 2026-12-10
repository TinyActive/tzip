import { Channel, invoke } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open, save } from "@tauri-apps/plugin-dialog";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { listen } from "@tauri-apps/api/event";
import type { AssocInfo, AssocOutcome, ConflictResolution, FormatId, FormatInfo, JobEvent, PathInfo, QuickBatch, ShellInfo, ShellSettings } from "./types";

export interface JobHandle<T> {
  id: number;
  promise: Promise<T>;
}

let nextJobId = 1;

export function startJob<T>(command: string, args: Record<string, unknown>, onEvent: (e: JobEvent) => void): JobHandle<T> {
  const id = nextJobId++;
  const events = new Channel<JobEvent>();
  events.onmessage = onEvent;
  return { id, promise: invoke<T>(command, { jobId: id, ...args, events }) };
}

export const cancelJob = (jobId: number) => invoke<void>("cancel_job", { jobId });
export const resolveConflict = (jobId: number, resolution: ConflictResolution) => invoke<void>("resolve_conflict", { jobId, resolution });
export const formatList = () => invoke<FormatInfo[]>("format_list");
export const pathInfo = (paths: string[]) => invoke<PathInfo[]>("path_info", { paths });
export const suggestOutput = (sources: string[], format: FormatId) => invoke<string>("suggest_output", { sources, format });
export const suggestExtractDir = (archive: string) => invoke<string>("suggest_extract_dir", { archive });
export const takeQuickActions = () => invoke<QuickBatch>("take_quick_actions");
export const quitApp = () => invoke<void>("quit_app");
export const shellGet = () => invoke<ShellInfo>("shell_get");
export const shellApply = (settings: ShellSettings) => invoke<ShellInfo>("shell_apply", { settings });
export const shellRemove = () => invoke<ShellInfo>("shell_remove");
export const assocGet = () => invoke<AssocInfo>("assoc_get");
export const assocApply = (exts: string[]) => invoke<AssocOutcome>("assoc_apply", { exts });
export const assocRemove = (exts: string[]) => invoke<AssocInfo>("assoc_remove", { exts });
export const assocOpenSettings = () => invoke<void>("assoc_open_settings");
export const onQuickActions = (cb: () => void): Promise<() => void> => listen("quick-actions", cb);

export async function pickFiles(): Promise<string[]> {
  const r = await open({ multiple: true, directory: false });
  return Array.isArray(r) ? r : r ? [r] : [];
}

export async function pickFolders(): Promise<string[]> {
  const r = await open({ multiple: true, directory: true });
  return Array.isArray(r) ? r : r ? [r] : [];
}

export async function pickArchive(): Promise<string | null> {
  const r = await open({
    multiple: false,
    directory: false,
    filters: [
      { name: "Archives", extensions: ["zip", "tzip", "tar", "gz", "tgz", "bz2", "tbz2", "xz", "txz", "zst", "tzst", "001", "z01"] },
      { name: "*", extensions: ["*"] },
    ],
  });
  return typeof r === "string" ? r : null;
}

export async function pickDirectory(defaultPath?: string): Promise<string | null> {
  const r = await open({ multiple: false, directory: true, defaultPath });
  return typeof r === "string" ? r : null;
}

export async function pickSavePath(defaultPath: string, extension: string): Promise<string | null> {
  return save({ defaultPath, filters: [{ name: extension, extensions: [extension.split(".").pop() ?? extension] }] });
}

export const reveal = (path: string) => revealItemInDir(path);

export type DropEvent =
  | { type: "enter" }
  | { type: "over" }
  | { type: "leave" }
  | { type: "drop"; paths: string[] };

export function onFileDrop(cb: (e: DropEvent) => void): Promise<() => void> {
  return getCurrentWebview().onDragDropEvent((event) => {
    const p = event.payload;
    if (p.type === "drop") cb({ type: "drop", paths: p.paths });
    else if (p.type === "leave") cb({ type: "leave" });
    else cb({ type: p.type });
  });
}
