import { afterEach, beforeAll, describe, expect, it, mock, spyOn } from "bun:test";

import { engineGeneration, loadEngineFamilies } from "../src/engine.js";
import { initSheetwrite } from "../src/grid.js";
import { PageTurns } from "../src/page-turns.js";
import { SheetwriteStore } from "../src/store.js";
import { StoreDataEngine } from "../src/store/data-engine.js";
import type { DocumentOp } from "../src/types/document.js";
import {
  area,
  AROUND_THE_CELLS,
  at,
  column,
  COLUMNS,
  deleteColumns,
  deleteRows,
  documentState,
  formula,
  openDocument,
} from "./full-document.js";

/** In each of the four tests, which a slow machine ends in time. */
const STORIES = 10;
const EDITS_IN_STORY = 25;
const SHEETS = ["a", "b", "c"];

beforeAll(async () => {
  await initSheetwrite();
  await loadEngineFamilies(["memory"]);
});

afterEach(() => mock.restore());

/** Repeatable whole numbers below a limit. */
function random_numbers(seed: number): (limit: number) => number {
  let state = seed + 1;
  return (limit) => {
    state = (Math.imul(state, 1_664_525) + 1_013_904_223) >>> 0;
    return Math.floor((state / 2 ** 32) * limit);
  };
}

function random_edit(below: (limit: number) => number, step: number): DocumentOp[] {
  const sheet = SHEETS[below(SHEETS.length)]!;
  const [row, col] = [below(8), below(COLUMNS)];
  const number = { kind: "literal", value: step } as const;
  const edits: DocumentOp[][] = [
    [{ op: "set", addr: at(sheet, row, col), value: number }],
    [{ op: "set", addr: at(sheet, row, col), value: { kind: "literal", value: `text ${step}` } }],
    [formula(at(sheet, row, col), `=SUM(One!A1:B${row + 1})+${step}`)],
    [formula(at(sheet, 0, col), `=A${row + 2}&"${step}"`)],
    [{ op: "clearRange", range: area(sheet, row, 0, row + 2, col) }],
    [{ op: "addRows", sheet, at: row, count: 1 + below(3) }],
    [deleteRows(sheet, row)],
    [{ op: "moveRows", sheet, from: row, count: 1, to: below(8) }],
    [{ op: "addColumns", sheet, at: col, columns: [column(`new${step}`)] }],
    [deleteColumns(sheet, col)],
    [{ op: "removeSheet", sheet: SHEETS[1 + below(2)]! }],
    [
      { op: "set", addr: at("a", row, col), value: number },
      { op: "setNote", addr: at("a", row, col), text: `note ${step}` },
      { op: "addRows", sheet: "a", at: 0, count: 1 },
    ],
  ];
  return edits[below(edits.length)]!;
}

/** Edits and undoes in both workbooks alike. */
function pair_of_workbooks(below: (limit: number) => number) {
  const stopping = openDocument();
  const twin = openDocument();
  let step = 0;

  const edit_both = (): void => {
    step += 1;
    if (below(6) === 0) {
      for (const { controller } of [stopping, twin]) controller.undo();
      return;
    }

    const edit = random_edit(below, step);
    expect(stopping.edit(...edit)).toBe(twin.edit(...edit));
  };

  for (const { edit } of [stopping, twin]) edit(...AROUND_THE_CELLS);
  return { stopping, twin, edit_both };
}

/** Stops the engine in the middle of `run`; its store can't be read afterwards. */
function stop_during(run: () => void): void {
  const real = StoreDataEngine.prototype.applyPatches;
  const stop = spyOn(StoreDataEngine.prototype, "applyPatches").mockImplementation(function (
    this: StoreDataEngine,
    ...given
  ) {
    // Half a change is in its memory by now.
    Reflect.apply(real, this, given);
    throw new WebAssembly.RuntimeError("unreachable");
  });
  expect(run).toThrow();
  stop.mockRestore();
}

const lost_edit = (store: SheetwriteStore) => () =>
  store.applyTransaction({
    patches: [{ op: "addRows", sheet: "a", at: 0, count: 2 }, formula(at("a", 0, 0), "=1+1")],
  });

const page_of = (values: readonly number[]) => ({
  start: 0,
  columns: [{ start: 0, end: 1, keys: ["a0"] }],
  rows: values.map((value) => ({ a0: value })),
});

/** Every public call of the store that changes the engine without a transaction. */
const OTHER_CHANGES: Record<string, (store: SheetwriteStore) => unknown> = {
  acknowledgeOperations: (store) => store.acknowledgeOperations([]),
  ensureColumns: (store) => {
    const { columns } = store.getWorkbook().sheets[0]!;
    store.ensureColumns("a", [...columns, column("added")]);
    // This needs the new column.
    store.applyTransaction({ patches: [formula(at("a", 5, columns.length - 1), "=1+1")] });
  },
  loadPage: (store) => {
    store.loadPage("a", page_of([11, 12, 13]));
    store.loadPage("a", page_of([21, 22, 23]), ({ row }) => row === 1);
  },
  recalculateVolatile: (store) => {
    store.recalculateVolatile(new Date(2030, 1, 1));
    store.recalculateVolatile(new Date(2031, 4, 5));
  },
  removeSheetFormulaIdentity: (store) => store.removeSheetFormulaIdentity("b"),
  renameSheetFormulaIdentity: (store) => store.renameSheetFormulaIdentity("b", "Renamed"),
};

/** The calls that only read, apply a transaction, or belong to the store and not to its workbook. */
const NO_OTHER_CHANGES = `
  aggregate answerNotLoaded applyTransaction areColumnsFullyLoaded captureRangeHistory cellValues
  circularReferences clearView columnFilters dataEdge dataRowAt dispose distinctValues exportSnapshot filterBy
  getCalculatedColumns getCell getCellLoadState getClipboardWindow getDashboard getDataWindow
  getFormula getFormulaMatrixResourcePeak getHierarchies getMeasureStatus getMeasures getPagedStats
  getPivotFields getPivotResult getPivots getRangeMutationAllocationStats getRelationshipStatus
  getRelationships getSpillAnchor getStoredTableStatus getVisibleWindow getWorkbook groupRows
  hasView hiddenRows hideRows isPaged isRangeFullyLoaded keepDocument on queryCapability
  removeCalculatedColumn removeDashboardItem removeDateTable removeHierarchy removeMeasure
  removePivot removeRelationship replaceSnapshot resetFormulaMatrixResourcePeak
  resetRangeMutationAllocationStats restart rowGroups searchCells searchCellsFlat
  setCalculatedColumn setColumnFilter setDashboardItem setDateTable setDetailedChangeCapture
  setGroupCollapsed setHierarchy setMeasure setPivot setProtectionResolver setRelationship
  setViewSort showRows sortRange takeOver ungroupRows viewRowCount viewRowOf
`
  .trim()
  .split(/\s+/);

it("a new call of the store says whether a restart must make it again", () => {
  const calls = Object.entries(Object.getOwnPropertyDescriptors(SheetwriteStore.prototype))
    .filter(([name, { value }]) => typeof value === "function" && /^[a-z][a-zA-Z]*$/.test(name))
    .map(([name]) => name)
    .filter((name) => name !== "constructor");
  expect(calls.sort()).toEqual([...Object.keys(OTHER_CHANGES), ...NO_OTHER_CHANGES].sort());
});

it.each(Object.entries(OTHER_CHANGES))("a restart makes %s again", async (_name, change) => {
  const { store } = openDocument();
  const write = (...patches: DocumentOp[]) =>
    expect(store.applyTransaction({ patches }).status).toBe("applied");
  write(formula(at("c", 0, 0), '=Two!A1&"x"'), formula(at("c", 1, 0), "=TODAY()"));
  write(formula(at("c", 2, 0), "=SUM(One!A1:A3)"));
  await store.keepDocument();

  change(store);
  const shown = () => [
    ...documentState(store),
    ...[0, 1, 2].map((row) => store.getCellLoadState(at("a", row, 0))),
  ];
  const expected = shown();
  stop_during(lost_edit(store));

  expect(await store.restart(store.currentEpoch)).toEqual([]);
  expect(shown()).toEqual(expected);
  store.dispose();
});

/** As Vue's `reactive`: every object that is read from it is a proxy, too. */
function reactive<Value extends object>(target: Value): Value {
  return new Proxy(target, {
    get(...read) {
      const value: unknown = Reflect.get(...read);
      return typeof value === "object" && value !== null ? reactive(value) : value;
    },
  });
}

it("rows and columns from an app's reactive state come back too", async () => {
  const { store } = openDocument();
  await store.keepDocument();
  const { columns } = store.getWorkbook().sheets[0]!;
  store.ensureColumns("a", reactive([...columns, column("added")]));
  const bold = { value: { kind: "literal", value: 3 }, style: { font: { bold: true } } } as const;
  const page = page_of([1, 2]);
  store.loadPage("a", reactive({ ...page, rows: [...page.rows, { a0: bold }] }));
  const expected = documentState(store);
  stop_during(lost_edit(store));

  expect(await store.restart(store.currentEpoch)).toEqual([]);
  expect(documentState(store)).toEqual(expected);
  store.dispose();
});

it.each([
  ["throws", new Error("refused"), 0],
  ["stops the engine", new WebAssembly.RuntimeError("unreachable"), 1],
])("a call that %s in the new engine costs only itself", async (_how, error, more_stops) => {
  const { store } = openDocument();
  await store.keepDocument();
  expect(() => store.renameSheetFormulaIdentity("missing", "New")).toThrow();
  const write = (row: number) =>
    store.applyTransaction({ patches: [formula(at("a", row, 0), "=1+1")] });
  write(0);
  store.recalculateVolatile(new Date(2031, 4, 5));
  write(1);
  stop_during(lost_edit(store));

  spyOn(StoreDataEngine.prototype, "recomputeVolatile").mockImplementation(() => {
    throw error;
  });
  const report_error = spyOn(globalThis, "reportError").mockImplementation(() => {});
  const generation = engineGeneration();

  expect(await store.restart(store.currentEpoch)).toEqual([]);
  expect(engineGeneration() - generation).toBe(more_stops);
  expect([0, 1].map((row) => store.getCell(at("a", row, 0)).resolved)).toEqual([2, 2]);
  expect(report_error).toHaveBeenCalledTimes(1);
  store.dispose();
});

it("a step that a restart couldn't make doesn't spoil the next restart", async () => {
  const { store } = openDocument();
  await store.keepDocument();
  const { cells: _cells, ...sheet } = store.exportSnapshot().sheets[0]!;
  const added = { ...sheet, id: "new", name: "New", cells: [] };
  const add_sheet = { op: "addSheet", sheet: added, index: 3 } as unknown as DocumentOp;
  expect(store.applyTransaction({ patches: [add_sheet] }).status).toBe("applied");
  store.ensureColumns("new", [...sheet.columns, column("added")]);
  stop_during(lost_edit(store));

  const real = StoreDataEngine.prototype.applyPatches;
  const refuse = spyOn(StoreDataEngine.prototype, "applyPatches").mockImplementation(function (
    this: StoreDataEngine,
    ...given
  ) {
    if (JSON.stringify(given[0]).includes("addSheet")) throw new Error("refused");
    return Reflect.apply(real, this, given);
  });
  spyOn(globalThis, "reportError").mockImplementation(() => {});
  expect(await store.restart(store.currentEpoch)).toHaveLength(1);
  refuse.mockRestore();

  store.applyTransaction({ patches: [formula(at("a", 0, 0), "=2+2")] });
  stop_during(lost_edit(store));
  expect(await store.restart(store.currentEpoch)).toEqual([]);
  expect(store.getCell(at("a", 0, 0)).resolved).toBe(4);
  store.dispose();
});

describe("a workbook made again after its engine stopped", () => {
  it.each([1, 2, 3, 4])("is the same as one that never stopped, part %i of 4", async (part) => {
    let interrupted = 0;
    let finished = 0;

    for (let seed = (part - 1) * STORIES; seed < part * STORIES; seed++) {
      const below = random_numbers(seed);
      const { stopping, twin, edit_both } = pair_of_workbooks(below);
      const { store } = stopping;
      await store.keepDocument();

      // By this clock every piece ends a turn, and somebody edits in some of the pauses.
      let now = 0;
      spyOn(performance, "now").mockImplementation(() => (now += 10));
      spyOn(PageTurns.prototype, "pause").mockImplementation(async () => {
        if (below(5) === 0) edit_both();
      });

      const stops_after = 1 + below(EDITS_IN_STORY);
      for (let count = 0; count < stops_after; count++) {
        edit_both();
        if (below(4) > 0) continue;

        const kept_before = Reflect.get(store, "kept");
        await store.keepDocument();
        if (Reflect.get(store, "kept") === kept_before) interrupted += 1;
        else finished += 1;
      }
      mock.restore();

      // The twin has the same engine, so it answers before that stops.
      const expected = documentState(twin.store);
      const next = random_edit(below, 1_000);
      const next_status = twin.store.applyTransaction({ patches: next }).status;
      const expected_next = documentState(twin.store);

      stop_during(lost_edit(store));
      expect(await store.restart(store.currentEpoch)).toEqual([]);
      expect(documentState(store), `story ${seed}`).toEqual(expected);

      expect(store.applyTransaction({ patches: next }).status).toBe(next_status);
      expect(documentState(store), `one edit after story ${seed}`).toEqual(expected_next);
      store.dispose();
    }

    // Both ways through a copy were tried.
    expect(interrupted).toBeGreaterThan(2);
    expect(finished).toBeGreaterThan(2);
  });
});
