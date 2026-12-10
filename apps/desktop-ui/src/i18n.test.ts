import { describe, expect, it } from "vitest";
import { errorMessageKey, makeTranslate } from "./i18n";
import type { ErrorKind } from "./types";

const kinds: ErrorKind[] = [
  "io",
  "unknown_format",
  "unsupported",
  "corrupt",
  "password_required",
  "invalid_password",
  "cancelled",
  "output_exists",
  "unsafe_path",
  "limit_exceeded",
  "invalid_input",
  "duplicate_entry",
];

describe("i18n", () => {
  it("interpolates variables in both languages", () => {
    expect(makeTranslate("vi")("sources_count", { n: 3 })).toBe("3 mục nguồn");
    expect(makeTranslate("en")("sources_count", { n: 3 })).toBe("3 source items");
  });

  it("has a message for every backend error kind", () => {
    for (const lang of ["vi", "en"] as const) {
      const t = makeTranslate(lang);
      for (const kind of kinds) {
        const msg = t(errorMessageKey(kind));
        expect(msg, `${lang}:${kind}`).toBeTruthy();
        expect(msg).not.toBe(undefined);
      }
    }
  });

  it("translates the two languages differently", () => {
    expect(makeTranslate("vi")("toolbar_extract")).not.toBe(makeTranslate("en")("toolbar_extract"));
  });
});
