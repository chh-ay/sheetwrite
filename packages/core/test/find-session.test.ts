import { afterEach, beforeAll, describe, expect, it } from "bun:test";

import { initSheetwrite } from "../src/grid.js";
import { SearchController, type SearchControllerDeps } from "../src/search-controller.js";
import { SheetwriteStore } from "../src/store.js";
import type { Workbook } from "../src/types.js";
import type { CellAddress } from "../src/types/coordinates.js";
import type { DocumentOp } from "../src/types/document.js";
import type { SearchOptions } from "../src/types/grid.js";

const SHEET = "s1";
/** Four columns past one of the engine's 65,536-cell build chunks, so a sheet is built in two steps. */
const ROWS = 20_000;
const stores: SheetwriteStore[] = [];

beforeAll(async () => {
  await initSheetwrite();
});

afterEach(() => {
  for (const store of stores.splice(0)) store.dispose();
});

/** Formats two single cells carry: a date makes any character showable, percents only digits and signs. */
const CELL_FORMATS = [
  ["m/d/yyyy", "0%"],
  ["0%", "0.00%"],
] as const;

/**
 * A sheet with words, numbers in a percent and an amount column format,
 * `cell_formats` on two single cells, words in the percent column, and a
 * formula in the amount column.
 */
function make_store(cell_formats: readonly [string, string] = CELL_FORMATS[0]): SheetwriteStore {
  const words = ["apple", "n/a", "Item 12", "15%", "1/15"];
  const columns = {
    name: Array.from({ length: ROWS }, (_, row) => words[row % words.length]!),
    share: Array.from({ length: ROWS }, (_, row) =>
      row % 97 === 0 ? "n/a" : ((row * 37) % 1000) / 1000,
    ),
    amount: Array.from({ length: ROWS }, (_, row) => (row * 7919) / 100),
    plain: Array.from({ length: ROWS }, (_, row) => row * 3),
  };
  const workbook: Workbook = {
    activeSheet: SHEET,
    sheets: [
      {
        id: SHEET,
        name: "Find",
        rowCount: ROWS,
        columns: [
          { key: "name", header: "Name", type: "text" },
          { key: "share", header: "Share", type: "general", numberFormat: "0.0%" },
          { key: "amount", header: "Amount", type: "general", numberFormat: "$#,##0.00" },
          { key: "plain", header: "Plain", type: "general" },
        ],
      },
    ],
  } as Workbook;
  const store = new SheetwriteStore(workbook, { rowCount: ROWS, columns });
  stores.push(store);
  store.applyTransaction({
    patches: [
      style_patch(5, 3, cell_formats[0]),
      style_patch(9_000, 3, cell_formats[1]),
      {
        op: "set",
        addr: { sheet: SHEET, row: 4, col: 2 },
        value: { kind: "formula", src: "=D5*2" },
      },
    ],
  });
  return store;
}

function style_patch(row: number, col: number, number_format: string): DocumentOp {
  const addr = { row, col };
  return {
    op: "setRangeStyle",
    range: { sheet: SHEET, start: addr, end: addr },
    style: { numberFormat: number_format },
  };
}

/**
 * A controller over `store`; its prefill steps wait in `steps` until a test
 * runs them. Without `engine`, it scans the sheet in JavaScript, as for a
 * store other than SheetwriteStore, cell by cell: the reference.
 */
function controller_of(store: SheetwriteStore, engine = true) {
  const steps: ((budget_ms: number) => void)[] = [];
  const noop = () => {};
  const deps: SearchControllerDeps = {
    store,
    loadable: engine ? store : null,
    activeSheet: () => SHEET,
    activateSheet: noop,
    sheet: (id) => store.getWorkbook().sheets.find((sheet) => sheet.id === (id ?? SHEET))!,
    toViewRow: (row) => row,
    viewportAnchor: () => ({ row: 0, col: 0 }),
    scrollToCell: noop,
    selectCell: noop,
    setActiveCell: noop,
    selectionScope: () => null,
    scheduleRender: noop,
    emit: noop,
    readOnly: () => true,
    commit: noop,
    schedulePrefill: (step) => {
      steps.push(step);
      return () => steps.splice(steps.indexOf(step), 1);
    },
  };
  const controller = new SearchController(deps);
  /** Runs `count` prefill steps, one chunk each, or every step when omitted. */
  const prefill = (count = Number.POSITIVE_INFINITY) => {
    for (let run = 0; run < count && steps.length > 0; run++) steps.shift()!(0);
  };
  return { controller, prefill, pending: () => steps.length };
}

/** Queries typed a letter at a time, so later ones narrow earlier ones. */
const TYPED = ["1", "12", "12.", "12.5", "%", "5%", "$1", "$1,", "a", "ap", "n/", "e"];
const OTHERS: [string, SearchOptions][] = [
  ["15%", { wholeCell: true }],
  ["N/A", { matchCase: true }],
  ["1*%", {}],
  ["1/15", {}],
  ["1/15/1900", {}],
  ["0.15", {}],
  ["3", { columns: [1, 3] }],
];

function every_search(
  controller: SearchController,
  look_in: "formulas" | "values",
): CellAddress[][] {
  const results = TYPED.map((query) => controller.search(query, { lookIn: look_in }).matches);
  for (const [query, opts] of OTHERS) {
    results.push(controller.search(query, { ...opts, lookIn: look_in }).matches);
  }
  return results;
}

describe("Find session texts", () => {
  /**
   * Goal: a search finds the same cells whatever the find session has
   * written. Method: run every query through the cell-by-cell JavaScript
   * scan, then through the engine without a session (each search writes what
   * it needs and keeps nothing), and in a session before the prefill, part
   * way through it and after it, for both Look in settings.
   */
  it.each(CELL_FORMATS)(
    "finds the same cells cold, part built and warm (%s, %s)",
    (date, percent) => {
      const formats = [date, percent] as const;
      for (const look_in of ["formulas", "values"] as const) {
        const cold = every_search(controller_of(make_store(formats), false).controller, look_in);
        expect(cold.some((matches) => matches.length > 0)).toBe(true);
        expect(every_search(controller_of(make_store(formats)).controller, look_in)).toEqual(cold);

        const { controller, prefill, pending } = controller_of(make_store(formats));
        controller.search("", { lookIn: look_in });
        controller.openSession();
        expect(every_search(controller, look_in)).toEqual(cold);
        controller.closeSession();

        controller.openSession();
        prefill(1);
        expect(pending()).toBe(1);
        expect(every_search(controller, look_in)).toEqual(cold);

        prefill();
        expect(pending()).toBe(0);
        expect(every_search(controller, look_in)).toEqual(cold);
        controller.closeSession();
      }
    },
    // It takes 4 of Bun's 5 seconds in CI's coverage job.
    30_000,
  );

  /**
   * Goal: an edit or a format change during a session drops the texts it
   * changes. Method: write the texts, change a cell's value and a cell's
   * format, and compare each search with a store that never had a session.
   */
  it("drops the texts an edit or a format changes", () => {
    const edits: DocumentOp[] = [
      {
        op: "set",
        addr: { sheet: SHEET, row: 7, col: 1 },
        value: { kind: "literal", value: 0.125 },
      },
      style_patch(8, 2, "0.000%"),
      style_patch(10, 0, "0.0%"),
    ];
    const reference = make_store();
    reference.applyTransaction({ patches: edits });
    const cold = every_search(controller_of(reference, false).controller, "values");

    const store = make_store();
    const { controller, prefill } = controller_of(store);
    controller.search("", { lookIn: "values" });
    controller.openSession();
    prefill();
    every_search(controller, "values");
    store.applyTransaction({ patches: edits });
    controller.refreshAfterChange(edits, SHEET, true);
    expect(every_search(controller, "values")).toEqual(cold);
    prefill();
    expect(every_search(controller, "values")).toEqual(cold);
  });
});
