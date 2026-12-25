import { describe, expect, it } from "bun:test";

import { validateSheetName } from "../src/sheet-name.js";

describe("worksheet name contract", () => {
  it("refuses a name that another sheet has in other letter case", () => {
    expect(validateSheetName("résumé", ["RÉSUMÉ"])).toEqual({
      ok: false,
      code: "duplicate",
      name: "résumé",
      key: "résumé",
    });
  });

  it("reports stable SpreadsheetML lexical failure codes", () => {
    expect(validateSheetName("   ")).toMatchObject({ ok: false, code: "blank" });
    expect(validateSheetName("a".repeat(32))).toMatchObject({ ok: false, code: "too-long" });
    expect(validateSheetName("😀".repeat(16))).toMatchObject({ ok: false, code: "too-long" });
    expect(validateSheetName("'Sales")).toMatchObject({ ok: false, code: "edge-apostrophe" });
    expect(validateSheetName("Sales'")).toMatchObject({ ok: false, code: "edge-apostrophe" });
    for (const candidate of ["a/b", "a\\b", "a*b", "a?b", "a:b", "a[b", "a]b", "a\u0001b"]) {
      expect(validateSheetName(candidate)).toMatchObject({
        ok: false,
        code: "forbidden-character",
      });
    }
  });

  it("refuses History, which Excel reserves, in any case", () => {
    for (const candidate of ["History", "HISTORY", "history"]) {
      expect(validateSheetName(candidate)).toMatchObject({ ok: false, code: "reserved" });
    }
    expect(validateSheetName("History 2024")).toMatchObject({ ok: true });
  });
});
