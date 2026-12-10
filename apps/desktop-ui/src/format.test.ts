import { describe, expect, it } from "vitest";
import { crcHex, dirNameOf, fileNameOf, formatBytes, formatDuration, octal, splitPath, swapExtension, volumeBytes, VOLUME_PRESETS } from "./format";

describe("format helpers", () => {
  it("formats sizes", () => {
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(1536)).toBe("1.5 KiB");
    expect(formatBytes(5 * 1024 ** 3)).toBe("5.0 GiB");
  });

  it("formats durations", () => {
    expect(formatDuration(65)).toBe("1:05");
    expect(formatDuration(3725)).toBe("1:02:05");
  });

  it("splits archive paths", () => {
    expect(splitPath("a/b/c.txt")).toEqual({ dir: "a/b/", base: "c.txt" });
    expect(splitPath("c.txt")).toEqual({ dir: "", base: "c.txt" });
  });

  it("handles native paths", () => {
    expect(fileNameOf("C:\\Users\\a\\Tài liệu")).toBe("Tài liệu");
    expect(fileNameOf("/home/a/b/")).toBe("b");
    expect(dirNameOf("C:\\Users\\a\\x.zip")).toBe("C:\\Users\\a");
  });

  it("swaps archive extensions", () => {
    expect(swapExtension("C:\\x\\backup.tar.gz", "tar.gz", "zip")).toBe("C:\\x\\backup.zip");
    expect(swapExtension("backup.ZIP", "zip", "tar")).toBe("backup.tar");
    expect(swapExtension("backup", "zip", "tar")).toBe("backup");
  });

  it("formats checksums and modes", () => {
    expect(crcHex(255)).toBe("000000FF");
    expect(crcHex(null)).toBe("");
    expect(octal(0o100644)).toBe("0644");
  });

  it("converts volume sizes", () => {
    expect(volumeBytes("100", "MiB")).toBe(100 * 1024 ** 2);
    expect(volumeBytes("1,5", "GiB")).toBe(1.5 * 1024 ** 3);
    expect(volumeBytes("64", "KiB")).toBe(65536);
    expect(volumeBytes("63", "KiB")).toBeNull();
    expect(volumeBytes("", "MiB")).toBeNull();
    expect(volumeBytes("-2", "MiB")).toBeNull();
    expect(volumeBytes("abc", "MiB")).toBeNull();
    expect(volumeBytes("1e30", "GiB")).toBeNull();
    for (const p of VOLUME_PRESETS) expect(p.bytes).toBeGreaterThanOrEqual(65536);
  });
});
