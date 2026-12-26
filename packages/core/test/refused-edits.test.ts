import { beforeAll, describe, expect, it, spyOn } from "bun:test";

import { buildGrid } from "../src/grid-start.js";
import { initSheetwrite, SheetwriteStore } from "../src/index.js";
import { storeEngine } from "../src/store/engine-registry.js";
import { installCanvasTestStubs } from "../src/testing.js";
import { transactionStorageRevision } from "../src/transaction-admission.js";
import type { DocumentOp, MutationIssue, Range } from "../src/types.js";

const ROWS = 32;
const KEYS = ["a", "b", "c"];

beforeAll(async () => {
  await initSheetwrite();
});

function area(r0: number, c0: number, r1: number, c1: number): Range {
  return { sheet: "s", start: { row: r0, col: c0 }, end: { row: r1, col: c1 } };
}

function store_near_limit(limit: number): SheetwriteStore {
  const columns = KEYS.map((key) => ({ key, header: key, width: 80 }));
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
    store.loadPage(sheet, { start: 0, columns: [{ start: 0, end: 3, keys: KEYS }], rows });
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
        return [
          resolved,
          style?.font?.bold === true,
          store.getCellLoadState({ sheet: id, row, col }),
        ];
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
const table_on_merge: DocumentOp = {
  op: "addTable",
  table: {
    id: "t",
    name: "Sales",
    range: area(8, 2, 11, 2),
    headerRow: true,
    totalsRow: false,
    columns: [{ id: "c", name: "Units" }],
  },
};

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
    ["a table is put on merged cells", [typed, table_on_merge]],
    [
      "rows are added at a wrong end",
      [typed, { op: "addRows", sheet: "s", at: 3, count: 1, atEnd: true }],
    ],
  ])("leaves everything as it was: %s", (_name, patches) => {
    const store = store_near_limit(8);
    const prepare: DocumentOp[] = [
      { op: "addMerge", sheet: "s", merge: { r0: 9, c0: 2, r1: 10, c1: 2 } },
      { op: "setRangeStyle", range: area(3, 0, 3, 1), style: { font: { bold: true } } },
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

describe("a grid with as many unsaved cells as it can hold", () => {
  const LIMIT = 6;
  const paste = (row: number): DocumentOp => ({
    op: "setBlock",
    range: area(row, 0, row + 1, 2),
    block: { rowCount: 2, colCount: 3, values: ["u", "v", "w", "x", "y", "z"] },
  });
  const steps: Array<[name: string, operation: DocumentOp]> = [
    ["a paste", paste(1)],
    ["a cut", { op: "moveCells", range: area(1, 0, 1, 0), to: { sheet: "s", row: 4, col: 0 } }],
    ["a format", { op: "setRangeStyle", range: area(1, 0, 1, 2), style: { font: { bold: true } } }],
    ["moved rows", { op: "moveRows", sheet: "s", from: 1, count: 1, to: 2 }],
  ];

  const shown = (store: SheetwriteStore) =>
    state(store)[0]!.cells.map((row) => row.map(([value, is_bold]) => [value, is_bold]));

  function full_grid() {
    const restore_canvas = installCanvasTestStubs();
    const columns = KEYS.map((key) => ({ key, header: key, width: 80 }));
    const host = document.createElement("div");
    const grid = buildGrid(host, {
      workbook: {
        activeSheet: "s",
        sheets: [{ id: "s", name: "S", rowCount: ROWS, columns }],
      },
      datasource: {
        capabilities: { columns: "windowed" },
        getRows: () => new Promise(() => {}),
      },
      datasourceStorage: { mode: "paged", dirtyCellLimit: LIMIT },
    });
    const { store } = grid;
    if (!(store instanceof SheetwriteStore)) throw new Error("the grid made another store");
    const rows = Array.from({ length: ROWS }, (_, row) => ({ a: `n${row}`, b: row, c: null }));
    store.loadPage("s", { start: 0, columns: [{ start: 0, end: 3, keys: KEYS }], rows });

    const to_save: Array<() => void> = [];
    store.on("change", ({ transaction }) => {
      const revision = transactionStorageRevision(transaction);
      to_save.push(() => store.acknowledgeOperations(transaction.patches, revision));
    });
    const issues: MutationIssue[] = [];
    grid.on("mutation-rejected", (event) => issues.push(...event.issues));
    return {
      grid,
      store,
      host,
      issues,
      save: () => {
        for (const confirm of to_save.splice(0)) confirm();
      },
      unsaved: () => store.getPagedStats("s")?.dirtyCells,
      close: () => {
        grid.destroy();
        restore_canvas();
      },
    };
  }

  it.each(steps)("undoes and redoes %s", (_name, operation) => {
    const { grid, store, issues, save, unsaved, close } = full_grid();
    const before = shown(store);
    expect(grid.applyTransaction({ patches: [operation] }).status).toBe("applied");
    save();
    const after = shown(store);
    expect(grid.applyTransaction({ patches: [paste(20)] }).status).toBe("applied");
    expect(unsaved()).toBe(LIMIT);
    const full = shown(store);

    grid.undo();
    expect(shown(store)).toEqual(after);
    grid.undo();
    expect(shown(store)).toEqual(before);
    grid.redo();
    grid.redo();
    expect(shown(store)).toEqual(full);
    expect(issues).toEqual([]);

    save();
    expect(unsaved()).toBe(0);
    close();
  });

  it("takes edits that add no unsaved cell while undo keeps it above its limit", () => {
    const { grid, save, unsaved, close } = full_grid();
    grid.applyTransaction({ patches: [paste(1)] });
    save();
    grid.applyTransaction({ patches: [paste(20)] });
    grid.undo();
    grid.undo();
    expect(unsaved()).toBe(2 * LIMIT);

    const status = (operation: DocumentOp) =>
      grid.applyTransaction({ patches: [operation] }).status;
    expect(status(typed)).toBe("applied");
    expect(status(paste(20))).toBe("applied");
    expect(status({ op: "removeRows", sheet: "s", at: 20, count: 1 })).toBe("applied");
    expect(status({ op: "clearRange", range: area(8, 0, 8, 0) })).toBe("rejected");
    close();
  });

  it("refuses another edit with a notice, and takes it once the others are saved", () => {
    const { grid, host, issues, save, unsaved, close } = full_grid();
    grid.applyTransaction({ patches: [paste(1)] });
    grid.setSelection({ kind: "range", range: area(8, 0, 8, 1) });

    grid.actions.clearContents();
    expect(issues).toMatchObject([
      { kind: "resource-limit", resource: "paged-dirty-cells", max: LIMIT },
    ]);
    expect(host.querySelector(".sheetwrite-notices")?.textContent).toContain(
      "A sheet can hold 6 changed cells that aren't saved yet, and this would be more. Save your changes, then try again.",
    );

    save();
    grid.actions.clearContents();
    expect(unsaved()).toBe(2);
    close();
  });
});

it("stops only the grid whose edit can be neither finished nor taken back", async () => {
  const restore_canvas = installCanvasTestStubs();
  const events: string[] = [];
  const open_grid = (name: string) => {
    const columns = KEYS.map((key) => ({ key, header: key, width: 80 }));
    const workbook = {
      activeSheet: "s",
      sheets: [{ id: "s", name: "S", rowCount: ROWS, columns }],
    };
    const grid = buildGrid(document.createElement("div"), { workbook });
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
