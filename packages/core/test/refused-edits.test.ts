import { beforeAll, describe, expect, it, spyOn } from "bun:test";

import { createGrid, initSheetwrite, SheetwriteStore } from "../src/index.js";
import { storeEngine } from "../src/store/engine-registry.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { DocumentOp, Range } from "../src/types.js";

const ROWS = 32;
const KEYS = ["a", "b", "c"];

beforeAll(async () => {
  await initSheetwrite();
});

function area(r0: number, c0: number, r1: number, c1: number): Range {
  return { sheet: "s", start: { row: r0, col: c0 }, end: { row: r1, col: c1 } };
}

function store_near_limit(limit: number): SheetwriteStore {
  const columns = KEYS.map((key) => ({ key, header: key, width: 80, type: "general" as const }));
  const store = new SheetwriteStore(
    {
      activeSheet: "s",
      sheets: [
        { id: "s", name: "S", rowCount: ROWS, columns },
        { id: "other", name: "Other", rowCount: 4, columns },
      ],
    },
    undefined,
    { storage: "paged", dirtyCellLimit: limit },
  );
  for (const [sheet, count] of [
    ["s", ROWS],
    ["other", 4],
  ] as const) {
    const rows = Array.from({ length: count }, (_, row) => ({ a: `n${row}`, b: row, c: null }));
    store.loadPage(sheet, 0, [{ start: 0, end: 3, keys: KEYS }], rows);
  }
  return store;
}

function state(store: SheetwriteStore) {
  return store.getWorkbook().sheets.map(({ id, rowCount: row_count, columns, merges }) => ({
    id,
    merges: merges ?? [],
    unsaved: store.getPagedStats(id)?.dirtyCells,
    cells: Array.from({ length: row_count }, (_, row) =>
      columns.map((_column, col) => {
        const { resolved, style } = store.getCell({ sheet: id, row, col });
        return [resolved, style?.bold === true, store.getCellLoadState({ sheet: id, row, col })];
      }),
    ),
  }));
}

const remove_rows: DocumentOp = { op: "removeRows", sheet: "s", at: 14, count: 3 };
const typed: DocumentOp = {
  op: "set",
  addr: { sheet: "s", row: 1, col: 1 },
  value: { kind: "literal", value: "typed" },
};
/** Refused by the engine, since a merge spans rows 9 and 10. */
const split_merge: DocumentOp = { op: "moveRows", sheet: "s", from: 10, count: 1, to: 11 };

describe("an edit that is refused near the limit of unsaved cells", () => {
  it.each<[name: string, patches: DocumentOp[]]>([
    [
      "rows move after others are removed",
      [remove_rows, { op: "moveRows", sheet: "s", from: 11, count: 1, to: 20 }],
    ],
    [
      "columns move after a cell is typed",
      [typed, { op: "moveColumns", sheet: "s", from: 0, count: 1, to: 2 }],
    ],
    ["a merge is in the way of moved rows", [remove_rows, split_merge]],
    [
      "a cell that waited to be saved is cleared first",
      [{ op: "clearRange", range: area(3, 0, 3, 1) }, typed, split_merge],
    ],
    ["a sheet is removed first", [{ op: "removeSheet", sheet: "other" }, split_merge]],
  ])("leaves everything as it was: %s", (_name, patches) => {
    const store = store_near_limit(8);
    const prepare: DocumentOp[] = [
      { op: "addMerge", sheet: "s", merge: { r0: 9, c0: 2, r1: 10, c1: 2 } },
      { op: "setRangeStyle", range: area(3, 0, 3, 1), style: { bold: true } },
    ];
    expect(store.applyTransaction({ patches: prepare }).status).toBe("applied");
    const before = state(store);
    const events: unknown[] = [];
    store.on("change", (event) => events.push(event));

    expect(store.applyTransaction({ patches }).status).toBe("rejected");

    expect(state(store)).toEqual(before);
    expect(events).toEqual([]);
    store.dispose();
  });

  it("applies what fits exactly, and a cut onto its own place", () => {
    const store = store_near_limit(6);
    const cut: DocumentOp = {
      op: "moveCells",
      range: area(2, 0, 2, 2),
      to: { sheet: "s", row: 20, col: 0 },
      shift: true,
    };
    expect(store.applyTransaction({ patches: [cut] }).status).toBe("applied");
    expect(store.getPagedStats("s")?.dirtyCells).toBe(6);

    const nowhere: DocumentOp = {
      op: "moveCells",
      range: area(5, 0, 8, 2),
      to: { sheet: "s", row: 5, col: 0 },
    };
    expect(store.applyTransaction({ patches: [nowhere] }).status).not.toBe("rejected");
    store.dispose();
  });
});

it("stops only the grid whose edit can be neither finished nor taken back", async () => {
  const restore_canvas = installCanvasTestStubs();
  const events: string[] = [];
  const open_grid = (name: string) => {
    const columns = KEYS.map((key) => ({ key, header: key, width: 80, type: "general" as const }));
    const workbook = {
      activeSheet: "s",
      sheets: [{ id: "s", name: "S", rowCount: ROWS, columns }],
    };
    const grid = createGrid(document.createElement("div"), { workbook });
    grid.on("engine-failed", ({ error }) => events.push(`${name}: ${error.message}`));
    return grid;
  };
  const [broken, sound] = [open_grid("broken"), open_grid("sound")];
  const merge: DocumentOp = {
    op: "addMerge",
    sheet: "s",
    merge: { r0: 9, c0: 0, r1: 10, c1: 1 },
  };
  broken.applyTransaction({ patches: [merge] });
  const engine = storeEngine(broken.store);
  if (!engine) throw new Error("the store has no engine");
  const apply = engine.applyPatches.bind(engine);
  spyOn(engine, "applyPatches").mockImplementation((patches, options) => {
    if (options.origin === "undo") throw new Error("no way back");
    return apply(patches, options);
  });

  const failed = expect.objectContaining({ code: "engine-failed" });
  expect(() => broken.applyTransaction({ patches: [remove_rows, split_merge] })).toThrow(failed);
  await Promise.resolve();

  expect(() => broken.store.applyTransaction({ patches: [typed] })).toThrow(failed);
  expect(events).toEqual([expect.stringContaining("broken: Sheetwrite: this workbook stopped")]);
  expect(sound.applyTransaction({ patches: [typed] }).status).toBe("applied");
  for (const grid of [broken, sound]) grid.destroy();
  restore_canvas();
});
