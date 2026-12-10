const paths = {
  file: "M6 2h8l4 4v16H6V2zm8 0v4h4",
  folder: "M3 6h7l2 2h9v11H3V6z",
  link: "M10 14a4 4 0 0 0 6 0l3-3a4 4 0 0 0-6-6l-1 1M14 10a4 4 0 0 0-6 0l-3 3a4 4 0 0 0 6 6l1-1",
  plus: "M12 5v14M5 12h14",
  folderPlus: "M3 6h7l2 2h9v11H3V6zM12 11v6M9 14h6",
  archive: "M4 4h16v4H4V4zm1 4h14v12H5V8zm4 4h6",
  open: "M3 7h7l2 2h9v10H3V7zm0 4h18",
  extract: "M12 3v12m0 0-4-4m4 4 4-4M4 19h16",
  check: "M5 13l4 4L19 7",
  close: "M6 6l12 12M18 6 6 18",
  info: "M12 8v.01M11 12h1v5h1M12 22a10 10 0 1 1 0-20 10 10 0 0 1 0 20z",
  lock: "M7 11V8a5 5 0 0 1 10 0v3M5 11h14v10H5V11z",
  warn: "M12 3 2 21h20L12 3zm0 7v5m0 3v.01",
  search: "M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zm9 16-4-4",
  up: "M7 14l5-5 5 5",
  down: "M7 10l5 5 5-5",
  menu: "M4 6h16M4 12h16M4 18h10",
} as const;

export type IconName = keyof typeof paths;

export function Icon({ name, size = 18 }: { name: IconName; size?: number }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.8"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
    >
      <path d={paths[name]} />
    </svg>
  );
}
