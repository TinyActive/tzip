import { describe, expect, it } from "vitest";
import { crcHex, dirNameOf, fileNameOf, formatBytes, formatDuration, octal, splitPath, swapExtension } from "./format";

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
});
