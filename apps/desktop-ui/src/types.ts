export type FormatId = "zip" | "tzip" | "tar" | "tar_gz" | "tar_bz2" | "tar_xz" | "tar_zst" | "gz" | "bz2" | "xz" | "zst";
export type VolumeStyle = "numbered" | "zip_span";
export type Level = "store" | "fast" | "normal" | "high" | "maximum";
export type OverwritePolicy = "skip" | "overwrite" | "rename" | "ask";

export type ErrorKind =
  | "io"
  | "unknown_format"
  | "unsupported"
  | "corrupt"
  | "password_required"
  | "invalid_password"
  | "cancelled"
  | "output_exists"
  | "unsafe_path"
  | "limit_exceeded"
  | "invalid_input"
  | "duplicate_entry"
  | "missing_volume";

export interface ErrorInfo {
  kind: ErrorKind;
  message: string;
}

export interface FormatInfo {
  id: FormatId;
  name: string;
  extension: string;
  multiple_files: boolean;
  store_level: boolean;
  password: boolean;
  parallel: boolean;
}

export interface PathInfo {
  path: string;
  name: string;
  is_dir: boolean;
  is_symlink: boolean;
  size: number | null;
  archive_format: FormatId | null;
  error: string | null;
}

export type EntryKind = "file" | "dir" | "symlink" | "hard_link" | "other";

export interface ArchiveEntry {
  path: string;
  kind: EntryKind;
  size: number;
  compressed_size: number | null;
  modified: number | null;
  mode: number | null;
  crc32: number | null;
  encrypted: boolean;
  link_target: string | null;
  unsafe_reason: string | null;
}

export interface ArchiveListing {
  format: FormatId;
  archive_size: number;
  entries: ArchiveEntry[];
  file_count: number;
  dir_count: number;
  total_size: number;
  total_compressed_size: number | null;
  unsafe_entry_count: number;
  encrypted: boolean;
  volume_count: number;
}

export interface Progress {
  operation: "create" | "list" | "extract" | "test" | "compress" | "decompress";
  phase: "scanning" | "running" | "verifying" | "finished";
  current: string | null;
  entries_done: number;
  entries_total: number | null;
  bytes_done: number;
  bytes_total: number | null;
  fraction: number | null;
  speed_bps: number;
  eta_secs: number | null;
  elapsed_secs: number;
}

export interface SkippedItem {
  path: string;
  reason: string;
}

export interface FailedItem {
  path: string;
  error: ErrorInfo;
}

export interface CreateReport {
  kind: "archive";
  format: FormatId;
  output: string;
  volumes: string[];
  files: number;
  directories: number;
  bytes_in: number;
  bytes_out: number;
  skipped: SkippedItem[];
  warnings: string[];
  threads_used: number;
  verified: boolean;
  duration_secs: number;
}

export interface StreamReport {
  kind: "stream";
  format: FormatId;
  input: string;
  output: string;
  bytes_in: number;
  bytes_out: number;
  duration_secs: number;
}

export type CreateOutcome = CreateReport | StreamReport;

export interface ExtractReport {
  format: FormatId;
  output_dir: string;
  files: number;
  directories: number;
  bytes: number;
  skipped: SkippedItem[];
  failed: FailedItem[];
  duration_secs: number;
}

export interface TestReport {
  format: FormatId;
  files: number;
  directories: number;
  bytes: number;
  issues: FailedItem[];
  unsafe_entries: SkippedItem[];
  duration_secs: number;
}

export interface SafetyLimits {
  max_total_size: number;
  max_entry_size: number;
  max_entries: number;
  max_depth: number;
  max_ratio: number;
  ratio_min_bytes: number;
}

export const DEFAULT_LIMITS: SafetyLimits = {
  max_total_size: 128 * 1024 ** 3,
  max_entry_size: 64 * 1024 ** 3,
  max_entries: 500_000,
  max_depth: 128,
  max_ratio: 1000,
  ratio_min_bytes: 256 * 1024 ** 2,
};

export interface CreateRequest {
  format: FormatId;
  output: string;
  sources: string[];
  level: Level;
  include_root_dir: boolean;
  overwrite: boolean;
  password: string | null;
  threads?: number;
  verify?: boolean;
  volume_size?: number | null;
  volume_style?: VolumeStyle;
}

export interface ExtractRequest {
  output_dir: string;
  select_exact: string[];
  overwrite: OverwritePolicy;
  restore_timestamps: boolean;
  restore_permissions: boolean;
  limits: SafetyLimits;
}

export type ConflictResolution = "skip" | "overwrite" | "rename" | "skip_all" | "overwrite_all" | "rename_all" | "cancel";

export interface ConflictInfo {
  entry: string;
  target: string;
  existing_size: number;
  new_size: number | null;
}

export type JobEvent = ({ type: "progress" } & Progress) | ({ type: "conflict" } & ConflictInfo);

export function isErrorInfo(e: unknown): e is ErrorInfo {
  return typeof e === "object" && e !== null && "kind" in e && "message" in e;
}

export type ShellItemId =
  | "compress_tzip"
  | "compress_zip"
  | "compress_tar_gz"
  | "compress_tar_xz"
  | "compress_tar_zst"
  | "compress_dialog"
  | "extract_here"
  | "extract_folder"
  | "extract_to"
  | "test"
  | "open";

export const SHELL_COMPRESS_ITEMS: ShellItemId[] = ["compress_tzip", "compress_zip", "compress_tar_gz", "compress_tar_xz", "compress_tar_zst", "compress_dialog"];
export const SHELL_EXTRACT_ITEMS: ShellItemId[] = ["extract_here", "extract_folder", "extract_to", "test", "open"];

export interface ShellSettings {
  items: ShellItemId[];
  cascade: boolean;
  lang: "vi" | "en";
}

export interface ShellInfo {
  status: { supported: boolean; installed: boolean; platform: string; note: string };
  settings: ShellSettings;
  app_path: string;
}

export type AssocState = "ours" | "other" | "none";

export interface AssocEntry {
  ext: string;
  state: AssocState;
  other: string | null;
}

export interface AssocInfo {
  supported: boolean;
  entries: AssocEntry[];
}

export interface AssocOutcome {
  info: AssocInfo;
  blocked: string[];
}

export interface LaunchAction {
  action: "open" | "compress" | "compress-dialog" | "extract-here" | "extract-folder" | "extract-to" | "test";
  format: FormatId | null;
  paths: string[];
}

export interface QuickBatch {
  quick: boolean;
  actions: LaunchAction[];
}