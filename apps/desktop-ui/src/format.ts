export function formatBytes(n: number): string {
  if (!Number.isFinite(n) || n < 0) return "";
  const units = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
  let v = n;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return i === 0 ? `${n} B` : `${v.toFixed(v >= 100 ? 0 : 1)} ${units[i]}`;
}

export function formatDuration(secs: number): string {
  const s = Math.max(0, Math.round(secs));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const sec = s % 60;
  const pad = (x: number) => String(x).padStart(2, "0");
  return h > 0 ? `${h}:${pad(m)}:${pad(sec)}` : `${m}:${pad(sec)}`;
}

export function formatDate(unixSecs: number | null): string {
  if (unixSecs === null) return "";
  const d = new Date(unixSecs * 1000);
  if (Number.isNaN(d.getTime())) return "";
  const pad = (x: number) => String(x).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

export function splitPath(path: string): { dir: string; base: string } {
  const i = path.lastIndexOf("/");
  return i < 0 ? { dir: "", base: path } : { dir: path.slice(0, i + 1), base: path.slice(i + 1) };
}

export function fileNameOf(path: string): string {
  const parts = path.split(/[\\/]/).filter(Boolean);
  return parts[parts.length - 1] ?? path;
}

export function dirNameOf(path: string): string {
  const i = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  return i <= 0 ? path : path.slice(0, i);
}

export function swapExtension(path: string, from: string, to: string): string {
  const suffix = `.${from}`.toLowerCase();
  return path.toLowerCase().endsWith(suffix) ? `${path.slice(0, path.length - suffix.length)}.${to}` : path;
}

export function crcHex(crc: number | null): string {
  return crc === null ? "" : crc.toString(16).padStart(8, "0").toUpperCase();
}

export function octal(mode: number | null): string {
  return mode === null ? "" : (mode & 0o7777).toString(8).padStart(4, "0");
}

export const MIN_VOLUME_BYTES = 64 * 1024;

export type SizeUnit = "KiB" | "MiB" | "GiB";

const UNIT_BYTES: Record<SizeUnit, number> = { KiB: 1024, MiB: 1024 ** 2, GiB: 1024 ** 3 };

export interface VolumePreset {
  id: string;
  bytes: number;
  label: string;
}

export const VOLUME_PRESETS: VolumePreset[] = [
  { id: "floppy", bytes: 1440 * 1024, label: "1.44 MB (floppy)" },
  { id: "mb100", bytes: 100 * 1024 ** 2, label: "100 MB" },
  { id: "cd650", bytes: 650 * 1024 ** 2, label: "650 MB (CD)" },
  { id: "cd700", bytes: 700 * 1024 ** 2, label: "700 MB (CD)" },
  { id: "dvd", bytes: 4480 * 1024 ** 2, label: "4480 MB (DVD)" },
  { id: "fat32", bytes: 4 * 1024 ** 3 - 1, label: "4 GB - 1 B (FAT32)" },
];

export function volumeBytes(value: string, unit: SizeUnit): number | null {
  const n = Number(value.trim().replace(",", "."));
  if (!Number.isFinite(n) || n <= 0) return null;
  const bytes = Math.floor(n * UNIT_BYTES[unit]);
  return bytes >= MIN_VOLUME_BYTES && bytes <= Number.MAX_SAFE_INTEGER ? bytes : null;
}