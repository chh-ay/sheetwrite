import { afterEach, beforeAll, describe, expect, it } from "bun:test";

import { releaseEngineMemory } from "../src/engine-memory.js";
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
function make_store(
  cell_formats: readonly [string, string] = CELL_FORMATS[0],
  rows = ROWS,
): SheetwriteStore {
  const words = ["apple", "n/a", "Item 12", "15%", "1/15"];
  const columns = {
    name: Array.from({ length: rows }, (_, row) => words[row % words.length]!),
    share: Array.from({ length: rows }, (_, row) =>
      row % 97 === 0 ? "n/a" : ((row * 37) % 1000) / 1000,
    ),
    amount: Array.from({ length: rows }, (_, row) => (row * 7919) / 100),
    plain: Array.from({ length: rows }, (_, row) => row * 3),
  };
  const workbook: Workbook = {
    activeSheet: SHEET,
    sheets: [
      {
        id: SHEET,
        name: "Find",
        rowCount: rows,
        columns: [
          { key: "name", header: "Name" },
          { key: "share", header: "Share", numberFormat: "0.0%" },
          { key: "amount", header: "Amount", numberFormat: "$#,##0.00" },
          { key: "plain", header: "Plain" },
        ],
      },
    ],
  } as Workbook;
  const store = new SheetwriteStore(workbook, { rowCount: rows, columns });
  stores.push(store);
  store.applyTransaction({
    patches: [
      style_patch(5, 3, cell_formats[0]),
      style_patch(Math.min(9_000, rows - 1), 3, cell_formats[1]),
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
    style: { numberFormat: { code: number_format } },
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
   * Goal: writing the texts loses no match. Method: a number longer than 255
   * characters keeps no text; search for one before and after the texts are
   * written, and compare with a cell-by-cell scan.
   */
  it.each([
    ["1E+300", [2, 1e300], ["1", "10"]],
    ["1E-300", [2, 1e-300], ["1", "0.0"]],
  ] as const)("finds %s after the texts are written", (_name, numbers, queries) => {
    const store = new SheetwriteStore(
      {
        activeSheet: SHEET,
        sheets: [
          {
            id: SHEET,
            name: "Find",
            rowCount: numbers.length,
            columns: [{ key: "n", header: "N" }],
          },
        ],
      } as Workbook,
      { rowCount: numbers.length, columns: { n: [...numbers] } },
    );
    stores.push(store);

    const searches = (controller: SearchController) =>
      (["formulas", "values"] as const).flatMap((look_in) =>
        queries.map((query) => controller.search(query, { lookIn: look_in }).matches),
      );
    const reference = searches(controller_of(store, false).controller);

    const { controller, prefill } = controller_of(store);
    controller.openSession();
    expect(searches(controller)).toEqual(reference);

    prefill();
    expect(searches(controller)).toEqual(reference);
    controller.closeSession();
  });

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
    // The edits are in the first rows, so a small sheet tells as much as a large one.
    const reference = make_store(undefined, 1_000);
    reference.applyTransaction({ patches: edits });
    const cold = every_search(controller_of(reference, false).controller, "values");

    const store = make_store(undefined, 1_000);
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

/** Changes some numbers of `store`, so that its cells differ from another store's. */
function change_numbers(store: SheetwriteStore): SheetwriteStore {
  const patches = Array.from({ length: 40 }, (_, row): DocumentOp => {
    const value = { kind: "literal", value: row * 12.5 } as const;
    return { op: "set", addr: { sheet: SHEET, row: row + 1, col: 2 }, value };
  });
  store.applyTransaction({ patches });
  return store;
}

describe("Find with two grids", () => {
  const look_in = "values";
  /** A few rows show the same faults, and the reference search reads each cell in JavaScript. */
  const small_store = (cell_formats?: readonly [string, string]) => make_store(cell_formats, 300);
  const cold_search = (store: SheetwriteStore) =>
    every_search(controller_of(store, false).controller, look_in);

  it("keeps each store's number formats while both are searched in turn", () => {
    const first = controller_of(small_store(CELL_FORMATS[0])).controller;
    const second = controller_of(change_numbers(small_store(CELL_FORMATS[1]))).controller;
    const cold = [
      cold_search(small_store(CELL_FORMATS[0])),
      cold_search(change_numbers(small_store(CELL_FORMATS[1]))),
    ];

    for (let turn = 0; turn < 2; turn++) {
      expect(every_search(first, look_in)).toEqual(cold[0]!);
      expect(every_search(second, look_in)).toEqual(cold[1]!);
    }
  });

  it("writes each store's texts from its own cells", () => {
    const first = controller_of(small_store());
    const second = controller_of(change_numbers(small_store()));
    const cold = [cold_search(small_store()), cold_search(change_numbers(small_store()))];
    for (const { controller } of [first, second]) {
      controller.search("", { lookIn: look_in });
      controller.openSession();
    }

    first.prefill();
    expect(every_search(second.controller, look_in)).toEqual(cold[1]!);

    second.prefill();
    first.controller.closeSession();
    expect(every_search(second.controller, look_in)).toEqual(cold[1]!);
    expect(every_search(first.controller, look_in)).toEqual(cold[0]!);
  });

  it("finds formatted numbers after another grid on the same store closes Find", () => {
    const store = small_store();
    const [open, closing] = [controller_of(store), controller_of(store)];
    const cold = cold_search(small_store());
    for (const { controller, prefill } of [open, closing]) {
      controller.search("", { lookIn: look_in });
      controller.openSession();
      prefill();
      expect(every_search(controller, look_in)).toEqual(cold);
    }

    closing.controller.closeSession();
    expect(every_search(open.controller, look_in)).toEqual(cold);
  });

  it("finds formatted numbers after the engine moves to fresh memory", async () => {
    const { controller } = controller_of(small_store());
    const cold = cold_search(small_store());
    expect(every_search(controller, look_in)).toEqual(cold);

    await releaseEngineMemory();

    expect(every_search(controller, look_in)).toEqual(cold);
  });
});
