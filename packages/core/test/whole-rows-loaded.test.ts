import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import { GridImpl, initSheetwrite } from "../src/grid.js";
import { SheetwriteStore } from "../src/store.js";
import { storeEngine } from "../src/store/engine-registry.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { MutationIssue } from "../src/types.js";
import { makeColumnarData, makeWorkbook, mountHost } from "./fixtures.js";

const ROWS = 12;
const KEYS = ["a", "b"];

beforeAll(async () => {
  await initSheetwrite();
});

let restore_stubs: () => void;
beforeEach(() => {
  restore_stubs = installCanvasTestStubs();
});
afterEach(() => {
  restore_stubs();
});

/** All rows are loaded. The screen shows more columns than the sheet has. */
function loaded_grid(storage: "paged" | "dense") {
  const columns = KEYS.map((key) => ({ key, header: key, width: 80 }));
  const workbook = {
    activeSheet: "s",
    sheets: [{ id: "s", name: "S", rowCount: ROWS, columns }],
  };
  const store = new SheetwriteStore(workbook, undefined, { storage, chunkRows: 4 });
  storeEngine(store)?.loads.awaitPages();
  store.loadPage("s", {
    start: 0,
    columns: [{ start: 0, end: KEYS.length, keys: KEYS }],
    rows: Array.from({ length: ROWS }, (_, row) => ({ a: row + 1, b: `t${row + 1}` })),
  });
  const grid = new GridImpl(mountHost(), { workbook }, store);
  const issues: MutationIssue[] = [];
  grid.on("mutation-rejected", (refusal) => issues.push(...refusal.issues));
  grid.setSelection({
    kind: "range",
    range: { sheet: "s", start: { row: 2, col: 0 }, end: { row: 5, col: 7 } },
  });
  const column_a = () =>
    Array.from(
      { length: 4 },
      (_, row) => store.getCell({ sheet: "s", row: row + 2, col: 0 }).resolved,
    );
  return { grid, store, issues, column_a };
}

const ACTIONS: Array<[name: string, run: (grid: GridImpl) => unknown]> = [
  ["sort", (grid) => grid.actions.sort(false)],
  ["copy", (grid) => grid.actions.copy()],
  ["cut", (grid) => grid.actions.cut()],
  ["clear contents", (grid) => grid.actions.clearContents()],
  ["clear all", (grid) => grid.actions.clearAll()],
  ["bold", (grid) => grid.actions.toggleBold()],
  ["number format", (grid) => grid.actions.setNumberFormat("0.00")],
  ["merge", (grid) => grid.actions.merge()],
  ["autosum", (grid) => grid.actions.autoSum()],
  ["insert rows", (grid) => grid.actions.insertRowAbove()],
  ["delete rows", (grid) => grid.actions.deleteRow()],
  ["move rows", (grid) => grid.actions.moveRowUp()],
  ["fit rows", (grid) => grid.actions.autoFitRows()],
  ["make a table", (grid) => grid.actions.createTable()],
];

describe.each(["paged", "dense"] as const)("whole rows of a loaded %s sheet", (storage) => {
  it.each(ACTIONS)("%s doesn't wait for columns that don't exist", async (_name, run) => {
    const { grid, store, issues } = loaded_grid(storage);
    await run(grid);
    expect(issues.filter(({ kind }) => kind === "incomplete-data")).toEqual([]);
    grid.destroy();
    store.dispose();
  });

  it("are sorted", () => {
    const { grid, store, column_a } = loaded_grid(storage);
    grid.actions.sort(false);
    expect(column_a()).toEqual([6, 5, 4, 3]);
    grid.destroy();
    store.dispose();
  });
});

it.each([
  ["rows", { row: 1, col: 0 }, { row: 4, col: 7 }],
  ["columns", { row: 0, col: 0 }, { row: 40, col: 1 }],
])("whole %s are sorted in a workbook without a data source", (_name, start, end) => {
  const workbook = makeWorkbook(5);
  const store = new SheetwriteStore(workbook, makeColumnarData(5));
  const grid = new GridImpl(mountHost(), { workbook }, store);
  const names = () =>
    Array.from({ length: 5 }, (_, row) => store.getCell({ sheet: "s1", row, col: 0 }).resolved);
  const before = names();
  grid.setSelection({ kind: "range", range: { sheet: "s1", start, end } });
  grid.actions.sort(false);

  const sorted = before.slice(start.row).reverse();
  expect(names()).toEqual([...before.slice(0, start.row), ...sorted]);
  grid.destroy();
  store.dispose();
});
