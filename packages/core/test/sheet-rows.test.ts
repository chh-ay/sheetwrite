import { afterAll, beforeAll, describe, expect, it } from "bun:test";

import { initSheetwrite } from "../src/index.js";
import { SheetwriteStore } from "../src/store.js";
import type { DocumentOp, Sheet } from "../src/types.js";

let store: SheetwriteStore;
beforeAll(async () => {
  await initSheetwrite();
  const columns = [{ key: "a", header: "A", width: 80 }];
  const sheets = ["s", "other"].map((id) => ({ id, name: id, rowCount: 20, columns }));
  store = new SheetwriteStore({ activeSheet: "s", sheets });
});
afterAll(() => store.dispose());

const sheet = (id = "s"): Sheet => store.getWorkbook().sheets.find((one) => one.id === id)!;
const apply = (...patches: DocumentOp[]) => store.applyTransaction({ patches });

describe("rows of a sheet", () => {
  it("show what the last edit left, and move with their cells", () => {
    apply(
      { op: "setRowMeta", sheet: "s", row: 4, meta: { height: 40 } },
      { op: "setRowMeta", sheet: "s", row: 6, meta: { hidden: true } },
      { op: "setSheetMeta", sheet: "s", patch: { frozenRows: 2 } },
    );
    expect(sheet().rowHeights).toEqual(new Map([[4, 40]]));
    expect(sheet().hiddenRows).toEqual(new Set([6]));

    apply({ op: "addRows", sheet: "s", at: 1, count: 1 });
    expect(sheet().rowHeights).toEqual(new Map([[5, 40]]));
    expect(sheet().hiddenRows).toEqual(new Set([7]));
    expect(sheet().frozenRows).toBe(3);
    apply({ op: "removeRows", sheet: "s", at: 1, count: 1 });
  });

  it("stay hidden in a collapsed group when only their height changes", () => {
    const groups = [{ start: 10, end: 12, collapsed: true }];
    apply({ op: "setSheetMeta", sheet: "s", patch: { rowGroups: groups } });
    apply({ op: "setRowMeta", sheet: "s", row: 11, meta: { height: 30 } });
    expect(sheet().rowGroups).toEqual(groups);
    expect(store.viewRowCount("s")).toBe(20 - 1 - 3);
    expect(sheet().hiddenRows).toEqual(new Set([6]));
  });

  it("refuse more levels of groups than a file can have", () => {
    const levels = Array.from({ length: 8 }, (_, at) => ({
      start: at,
      end: 17 - at,
      collapsed: false,
    }));
    const before = sheet().rowGroups;
    const refused = apply({ op: "setSheetMeta", sheet: "s", patch: { rowGroups: levels } });
    expect(refused.status).not.toBe("applied");
    expect(sheet().rowGroups).toEqual(before!);
  });

  it("open with the most that a file can have when a document has more", () => {
    const open = (rowCount: number, column_count: number, more: object): SheetwriteStore => {
      const columns = Array.from({ length: column_count }, (_, at) => ({
        key: `c${at}`,
        header: "",
        width: 80,
      }));
      const empty = new SheetwriteStore({
        activeSheet: "s",
        sheets: [{ id: "s", name: "s", rowCount, columns }],
      });
      const saved = empty.exportSnapshot();
      empty.dispose();
      Object.assign(saved.sheets[0]!, more);
      return SheetwriteStore.fromSnapshot(saved);
    };
    const wide = open(20, 16_384, { frozenCols: 16_384 });
    expect(wide.getWorkbook().sheets[0]!.frozenCols).toBe(16_383);
    wide.dispose();

    const last_row = 1_048_575;
    const levels = Array.from({ length: 8 }, (_, at) => ({
      start: 10 + at,
      end: 30 - at,
      collapsed: false,
    }));
    const opened = open(last_row + 1, 2, {
      rowMeta: [
        [1, { height: 600 }],
        [2, { height: 546 }],
      ],
      rowGroups: [...levels, { start: last_row - 3, end: last_row, collapsed: true }],
      frozenRows: last_row + 1,
    });
    const [shown] = opened.getWorkbook().sheets;
    expect(shown!.rowHeights).toEqual(
      new Map([
        [1, 546],
        [2, 546],
      ]),
    );
    expect(shown!.rowGroups).toEqual([
      ...levels.slice(0, 7),
      { start: last_row - 3, end: last_row, collapsed: false },
    ]);
    expect(shown!.hiddenRows?.size).toBe(4);
    expect(shown!.frozenRows).toBe(last_row);

    const patch: DocumentOp = { op: "setRowMeta", sheet: "s", row: 5, meta: { height: 2000 } };
    opened.applyTransaction({ patches: [patch] });
    expect(opened.getWorkbook().sheets[0]!.rowHeights?.get(5)).toBe(546);
    opened.dispose();
  });

  it("are there for an app whose framework allows no getters on its objects", () => {
    // The rule of Svelte's `$state` objects.
    const refuse_getters = <Kept extends object>(value: Kept): Kept =>
      new Proxy(value, {
        defineProperty(target, name, descriptor) {
          if (!("value" in descriptor)) throw new TypeError("state_descriptors_fixed");
          return Reflect.defineProperty(target, name, descriptor);
        },
      });
    const state = refuse_getters({
      id: "s",
      name: "s",
      rowCount: 20,
      columns: [{ key: "a", header: "A", width: 80 }],
      hiddenRows: new Set([6]),
      merges: [{ r0: 0, c0: 0, r1: 1, c1: 0 }],
    });

    const own = new SheetwriteStore({ activeSheet: "s", sheets: [state] });
    own.applyTransaction({
      patches: [{ op: "setRowMeta", sheet: "s", row: 4, meta: { height: 40 } }],
    });
    const [shown] = own.getWorkbook().sheets;
    expect(shown!.hiddenRows).toEqual(new Set([6]));
    expect(shown!.rowHeights).toEqual(new Map([[4, 40]]));
    expect(shown!.merges).toHaveLength(1);
    own.dispose();
  });

  it("aren't those of a removed sheet that had the same id", () => {
    apply({ op: "setRowMeta", sheet: "other", row: 3, meta: { height: 50 } });
    expect(sheet("other").rowHeights?.size).toBe(1);

    const { columns } = sheet("other");
    const added = { id: "other", name: "other", order: 1, rowCount: 20, columns, cells: [] };
    apply({ op: "removeSheet", sheet: "other" }, { op: "addSheet", sheet: added });
    expect(sheet("other").rowHeights).toBeUndefined();
  });
});
