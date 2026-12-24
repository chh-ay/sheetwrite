// Find and formulas while engine modules arrive in the order that `ARRIVAL_ORDER`
// names. A loaded module stays, so `own-process.test.ts` runs this file once per
// order, each time with `SHEETWRITE_ENGINE_FAMILIES=lazy`.
import { expect, it } from "bun:test";

import { families } from "@sheetwrite/wasm";

import { isEngineFamilyLoaded } from "../src/engine.js";
import {
  type CellScalar,
  type DocumentOp,
  type EngineFamily,
  initSheetwrite,
  SheetwriteStore,
} from "../src/index.js";
import { SearchController } from "../src/search-controller.js";
import { makeWorkbook } from "./fixtures.js";

const ORDER = (process.env.ARRIVAL_ORDER ?? "").split(",") as EngineFamily[];
const LOADING = "#GETTING_DATA";

/** Formulas of column B and Excel's results. */
const FORMULAS: readonly [string, CellScalar][] = [
  ['=PROPER("ada")', "Ada"],
  ["=WEEKNUM(DATE(2026,1,15))", 3],
  ['=REPT("x",WEEKNUM(DATE(2026,1,15)))', "xxx"],
];
/** Queries that look in the shown values, and the cells of column A they find. */
const SEARCHES: readonly [string, number[]][] = [
  ["1", [1]],
  ["jan", [0]],
  ["50%", [2]],
];

/** Loads `family` before returning, so that no other one arrives before it. */
function load_now(family: EngineFamily): void {
  const loader = families as unknown as { preloadSync(names: readonly string[]): void };
  loader.preloadSync([family]);
}

/** A grid's Find over `store`, with its find bar open; `answers` gets the rows of each answer. */
function open_find(store: SheetwriteStore, answers: number[][]): SearchController {
  const noop = () => {};
  const find = new SearchController({
    store,
    loadable: store,
    activeSheet: () => "s1",
    activateSheet: noop,
    sheet: () => store.getWorkbook().sheets[0]!,
    toViewRow: (row) => row,
    viewportAnchor: () => ({ row: 0, col: 0 }),
    scrollToCell: noop,
    selectCell: noop,
    setActiveCell: noop,
    selectionScope: () => null,
    scheduleRender: noop,
    emit: (result) => answers.push([...result.matches].map(({ row }) => row)),
    readOnly: () => true,
    commit: noop,
    schedulePrefill: () => noop,
  });
  find.openSession();
  return find;
}

/** A date shown as its month, a 1 and a half shown as 50%, beside the formulas. */
function make_store(): SheetwriteStore {
  const store = new SheetwriteStore(makeWorkbook(FORMULAS.length));
  const number = (row: number, value: number, format?: string): DocumentOp => ({
    op: "set",
    addr: { sheet: "s1", row, col: 0 },
    value: { kind: "literal", value },
    ...(format === undefined ? {} : { style: { numberFormat: { code: format } } }),
  });
  const formulas = FORMULAS.map(([src], row): DocumentOp => ({
    op: "set",
    addr: { sheet: "s1", row, col: 1 },
    value: { kind: "formula", src },
  }));

  const { status } = store.applyTransaction({
    patches: [number(0, 46_037, "mmmm"), number(1, 1), number(2, 0.5, "0%"), ...formulas],
  });
  expect(status).toBe("applied");
  return store;
}

it(`finds and calculates the same while ${ORDER.join(", then ")} arrives`, async () => {
  await initSheetwrite();
  expect(ORDER.filter(isEngineFamilyLoaded)).toEqual([]);

  const store = make_store();
  const waiting = SEARCHES.map(([query, rows]) => {
    const answers: number[][] = [];
    const find = open_find(store, answers);
    find.search(query, { lookIn: "values", columns: [0] });
    return { query, rows, answers, find };
  });
  const formula_results = (): CellScalar[] =>
    FORMULAS.map((_, row) => store.getCell({ sheet: "s1", row, col: 1 }).resolved);

  try {
    expect(formula_results()).toEqual(FORMULAS.map(() => LOADING));

    for (const family of ORDER) {
      load_now(family);

      // The open searches and a new one find the same cells at every step.
      for (const { query, rows, answers } of waiting) {
        expect(answers.filter((found) => found.join() !== rows.join())).toEqual([]);

        const fresh: number[][] = [];
        open_find(store, fresh).search(query, { lookIn: "values", columns: [0] });
        expect(fresh).toEqual([rows]);
      }

      const wrong = formula_results().filter(
        (value, row) => value !== LOADING && value !== FORMULAS[row]![1],
      );
      expect(wrong).toEqual([]);
    }

    expect(formula_results()).toEqual(FORMULAS.map(([, result]) => result));
  } finally {
    for (const { find } of waiting) find.destroy();
    store.dispose();
  }
});
