import { afterEach, beforeAll, describe, expect, it, setSystemTime } from "bun:test";

import { initSheetwrite } from "../src/index.js";
import { SheetwriteStore } from "../src/store.js";

const SHEET = "s";

beforeAll(async () => {
  await initSheetwrite();
});

describe("TODAY and NOW show the user's wall clock", () => {
  const zone_before = process.env.TZ;
  afterEach(() => {
    setSystemTime();
    if (zone_before === undefined) delete process.env.TZ;
    else process.env.TZ = zone_before;
  });

  // 46,023 is 2026-01-01 and 46,204 is 2026-07-01. In each case UTC has another day.
  it.each([
    ["America/New_York", "2026-01-02T03:30:00Z", 46_023, 22.5],
    ["America/New_York", "2026-07-02T02:30:00Z", 46_204, 22.5],
    ["Asia/Tokyo", "2026-06-30T20:00:00Z", 46_204, 5],
  ])("%s at %s", (zone, instant, day, hours) => {
    process.env.TZ = zone;
    setSystemTime(new Date(instant));

    const store = new SheetwriteStore({
      activeSheet: SHEET,
      sheets: [
        {
          id: SHEET,
          name: "Data",
          rowCount: 1,
          columns: ["a", "b"].map((key) => ({ key, header: key, width: 80, type: "general" })),
        },
      ],
    });
    const shown = () =>
      [0, 1].map((col) => Number(store.getCell({ sheet: SHEET, row: 0, col }).resolved));

    store.applyTransaction({
      patches: ["=TODAY()", "=NOW()"].map((src, col) => ({
        op: "set" as const,
        addr: { sheet: SHEET, row: 0, col },
        value: { kind: "formula" as const, src },
      })),
    });
    const after_edit = shown();
    expect(after_edit[0]).toBe(day);
    expect(after_edit[1]).toBeCloseTo(day + hours / 24, 8);

    // The store's own clock, and a fixed instant, show the same.
    store.recalculateVolatile();
    expect(shown()).toEqual(after_edit);
    store.recalculateVolatile(new Date(instant));
    expect(shown()).toEqual(after_edit);

    store.dispose();
  });
});
