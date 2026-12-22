import { afterEach, beforeAll, describe, expect, it } from "bun:test";

import { DocumentController } from "../src/document-controller.js";
import { FillController } from "../src/fill-controller.js";
import { initSheetwrite } from "../src/grid.js";
import { SheetwriteStore } from "../src/store.js";
import type { CellScalar, CellValue, DocumentOp, Range, WorkbookTable } from "../src/types.js";
import { sheet } from "./fixtures.js";

beforeAll(async () => {
  await initSheetwrite();
});

const COLUMNS = "ABCDEFGH";
const ROWS = 10;

function cell(name: string) {
  return { sheet: "s1", row: Number(name.slice(1)) - 1, col: COLUMNS.indexOf(name[0]!) };
}

function range(from: string, to = from): Range {
  const { row, col } = cell(to);
  return { sheet: "s1", start: { row: cell(from).row, col: cell(from).col }, end: { row, col } };
}

function set(name: string, value: CellValue | number): DocumentOp {
  return {
    op: "set",
    addr: cell(name),
    value: typeof value === "number" ? { kind: "literal", value } : value,
  };
}

const EMPTY: CellValue = { kind: "literal", value: null };

/** An array formula entered with Ctrl+Shift+Enter over `rows` rows of one column. */
function enter_array(name: string, src: string, rows: number): DocumentOp {
  const { row, col } = cell(name);
  return {
    op: "setRange",
    range: { sheet: "s1", start: { row, col }, end: { row: row + rows - 1, col } },
    cells: Array.from({ length: rows }, (_, row_offset) => ({
      rowOffset: row_offset,
      colOffset: 0,
      value: row_offset === 0 ? { kind: "formula", src, array: { rows, cols: 1 } } : EMPTY,
    })),
  };
}

function table(from: string, to: string): DocumentOp {
  const cells = range(from, to);
  const definition: WorkbookTable = {
    id: "t",
    name: "T",
    range: cells,
    headerRow: false,
    totalsRow: false,
    columns: [{ id: "c", name: "Column1" }],
  };
  return { op: "addTable", table: definition };
}

function merge(from: string, to: string): DocumentOp {
  const { start, end } = range(from, to);
  return {
    op: "addMerge",
    sheet: "s1",
    merge: { r0: start.row, c0: start.col, r1: end.row, c1: end.col },
  };
}

/** Rows 1 to 4 in reverse, as a descending sort does. */
function reverse_rows(from: string, to: string): DocumentOp {
  const order = Uint32Array.of(3, 2, 1, 0);
  const bytes = String.fromCharCode(...new Uint8Array(order.buffer));
  return {
    op: "permuteRows",
    range: range(from, to),
    encoding: "u32le-base64-v1",
    order: btoa(bytes),
  };
}

const cleanups: (() => void)[] = [];
afterEach(() => {
  for (const cleanup of cleanups.splice(0)) cleanup();
});

/** A1:A4 hold 1 to 4, D1:D4 the array `=A1:A4*2`, and F1 an array in one cell. */
function setup() {
  const columns = [...COLUMNS].map((header) => ({
    key: header,
    header,
    width: 80,
    type: "number" as const,
  }));
  const store = new SheetwriteStore({
    activeSheet: "s1",
    sheets: [{ ...sheet("s1", ROWS), columns }],
  });
  const controller = new DocumentController({
    store,
    readOnly: () => false,
    epoch: () => 0,
    materializeVirtualColumns: (patches) => patches,
    onMutationRejected: () => {},
    onHistoryApplied: () => {},
  });
  cleanups.push(() => {
    controller.destroy();
    store.dispose();
  });

  const filled = store.applyTransaction({
    patches: [
      ...[1, 2, 3, 4].map((value) => set(`A${value}`, value)),
      enter_array("D1", "=A1:A4*2", 4),
      set("F1", { kind: "formula", src: "=TRANSPOSE($A$1:$A$4)", array: { rows: 1, cols: 1 } }),
    ],
  });
  expect(filled.status).toBe("applied");
  return { store, controller };
}

function shown(store: SheetwriteStore): CellScalar[][] {
  const width = store.getWorkbook().sheets[0]!.columns.length;
  return Array.from({ length: 6 }, (_, row) =>
    Array.from({ length: width }, (_, col) => store.getCell({ sheet: "s1", row, col }).resolved),
  );
}

function column(store: SheetwriteStore, letter: string): CellScalar[] {
  return shown(store).map((row) => row[COLUMNS.indexOf(letter)]!);
}

const PART_OF_ARRAY = "You can't change part of an array.";
const IN_TABLE = "Multi-cell array formulas aren't allowed in tables.";

// Recorded from Excel 16.0: `=A1:A4*2` over D1:D4, then one edit.
describe("an edit of an array formula entered with Ctrl+Shift+Enter", () => {
  const refused: [name: string, edit: DocumentOp, message?: string][] = [
    ["typing into its middle", set("D2", 5)],
    ["typing into its first cell", set("D1", 5)],
    ["another formula in its first cell", set("D1", { kind: "formula", src: "=1" })],
    ["clearing its middle", { op: "clearRange", range: range("D2") }],
    ["deleting a row inside it", { op: "removeRows", sheet: "s1", at: 1, count: 1 }],
    ["deleting its first row", { op: "removeRows", sheet: "s1", at: 0, count: 1 }],
    ["deleting rows across its end", { op: "removeRows", sheet: "s1", at: 3, count: 3 }],
    ["inserting a row inside it", { op: "addRows", sheet: "s1", at: 1, count: 1 }],
    [
      "inserting cells inside it",
      { op: "moveCells", range: range("D2", "D9"), to: cell("D3"), shift: true },
    ],
    [
      "deleting cells inside it",
      { op: "moveCells", range: range("D3", "D10"), to: cell("D2"), shift: true },
    ],
    ["cutting one of its cells", { op: "moveCells", range: range("D2"), to: cell("H2") }],
    ["cutting a cell onto it", { op: "moveCells", range: range("B1"), to: cell("D2") }],
    [
      "copying over its middle",
      { op: "setBlock", range: range("D2"), block: { rowCount: 1, colCount: 1, values: [1] } },
    ],
    ["sorting through it", reverse_rows("A1", "D4")],
    ["a smaller array inside it", enter_array("D1", "=A1:A2", 2)],
    ["a table over it", table("D1", "D4"), IN_TABLE],
    ["merging all of it", merge("D1", "D4")],
    ["merging a part of it", merge("D2", "D3")],
    ["merging more than it", merge("D1", "E4")],
  ];

  for (const [name, edit, message = PART_OF_ARRAY] of refused) {
    it(`${name} is refused and changes nothing, with the operations before it`, () => {
      const { store } = setup();
      const before = store.exportSnapshot();

      const outcome = store.applyTransaction({ patches: [set("B1", 7), edit] });

      expect(outcome).toMatchObject({
        status: "rejected",
        issues: [{ operationIndex: 1, message }],
      });
      expect(store.exportSnapshot()).toEqual(before);
    });
  }

  const accepted: [name: string, edit: DocumentOp[], letter: string, values: CellScalar[]][] = [
    [
      "clearing all of it",
      [{ op: "clearRange", range: range("D1", "D4") }],
      "D",
      [null, null, null, null, null, null],
    ],
    [
      "clearing more than it",
      [{ op: "clearRange", range: range("C1", "E5") }],
      "D",
      [null, null, null, null, null, null],
    ],
    [
      "typing over all its cells at once",
      [4, 1, 3, 2].map((row) => set(`D${row}`, row * 10)),
      "D",
      [10, 20, 30, 40, null, null],
    ],
    [
      "deleting all its rows",
      [{ op: "removeRows", sheet: "s1", at: 0, count: 4 }],
      "D",
      [null, null, null, null, null, null],
    ],
    [
      "inserting a row above it",
      [{ op: "addRows", sheet: "s1", at: 0, count: 1 }],
      "D",
      [null, 2, 4, 6, 8, null],
    ],
    [
      "moving rows from below to above it",
      [{ op: "moveRows", sheet: "s1", from: 5, count: 1, to: 0 }],
      "D",
      [null, 2, 4, 6, 8, null],
    ],
    [
      "deleting its column",
      [{ op: "removeColumns", sheet: "s1", at: 3, count: 1 }],
      "D",
      [null, null, null, null, null, null],
    ],
    [
      "inserting cells above it",
      [{ op: "moveCells", range: range("D1", "D9"), to: cell("D2"), shift: true }],
      "D",
      [null, 2, 4, 6, 8, null],
    ],
    [
      "cutting all of it",
      [{ op: "moveCells", range: range("D1", "D4"), to: cell("H2") }],
      "H",
      [null, 2, 4, 6, 8, null],
    ],
    [
      "moving all of it by one row",
      [{ op: "moveCells", range: range("D1", "D4"), to: cell("D2") }],
      "D",
      [null, 2, 4, 6, 8, null],
    ],
    [
      "moving it with its neighbours across a corner",
      [{ op: "moveCells", range: range("D1", "E4"), to: cell("E2") }],
      "E",
      [null, 2, 4, 6, 8, null],
    ],
    [
      "cutting the cells it reads",
      [{ op: "moveCells", range: range("A1", "A4"), to: cell("G1") }],
      "D",
      [2, 4, 6, 8, null, null],
    ],
    ["a larger array over it", [enter_array("D1", "=A1:A5", 5)], "D", [1, 2, 3, 4, 0, null]],
    [
      "sorting an array in one cell",
      [reverse_rows("F1", "F4")],
      "F",
      [null, null, null, 1, null, null],
    ],
    ["typing over an array in one cell", [set("F1", 5)], "F", [5, null, null, null, null, null]],
    [
      "a table over an array in one cell",
      [table("F1", "F2")],
      "F",
      [1, null, null, null, null, null],
    ],
    ["merging an array in one cell", [merge("F1", "G1")], "F", [1, null, null, null, null, null]],
    ["a value beside an array in one cell", [set("G1", 9)], "F", [1, null, null, null, null, null]],
  ];

  for (const [name, patches, letter, values] of accepted) {
    it(`${name} is accepted, also by undo, a reopened file and another person's copy`, () => {
      const { store, controller } = setup();
      const other = setup();
      store.on("change", ({ transaction }) => {
        const outcome = other.controller.applyRemoteOperations(transaction.patches);
        expect(outcome.status).toBe("applied");
      });
      const before = store.exportSnapshot();

      expect(controller.commit(patches, "edit-enter").status).toBe("applied");
      expect(column(store, letter)).toEqual(values);
      const after = store.exportSnapshot();

      const reopened = SheetwriteStore.fromSnapshot(after);
      cleanups.push(() => reopened.dispose());
      expect(shown(reopened)).toEqual(shown(store));
      expect(shown(other.store)).toEqual(shown(store));

      controller.undo();
      expect(store.exportSnapshot()).toEqual(before);
      expect(other.store.exportSnapshot()).toEqual(before);

      controller.redo();
      expect(store.exportSnapshot()).toEqual(after);
      expect(shown(other.store)).toEqual(shown(store));
    });
  }
});

describe("entering an array formula", () => {
  it("over several cells of a table is refused, in one cell it is not", () => {
    const { store } = setup();
    store.applyTransaction({ patches: [table("G1", "G4")] });

    expect(store.applyTransaction({ patches: [enter_array("G2", "=A1:A2", 2)] })).toMatchObject({
      status: "rejected",
      issues: [{ message: IN_TABLE }],
    });

    expect(store.applyTransaction({ patches: [enter_array("G2", "=A3:A4", 1)] }).status).toBe(
      "applied",
    );
    expect(column(store, "G")).toEqual([null, 3, null, null, null, null]);
  });

  it("over merged cells is refused", () => {
    const { store } = setup();
    store.applyTransaction({ patches: [merge("G1", "G2")] });

    expect(store.applyTransaction({ patches: [enter_array("G1", "=A1:A3", 3)] })).toMatchObject({
      status: "rejected",
      issues: [{ message: "Array formulas aren't valid in merged cells." }],
    });
  });

  it("needs all cells of its area, so that undo puts back what was there", () => {
    const { store } = setup();
    const first: CellValue = { kind: "formula", src: "=A1:A2", array: { rows: 2, cols: 1 } };

    for (const patches of [[set("G1", first)], [set("G1", first), set("G2", 5)]]) {
      expect(store.applyTransaction({ patches }).status).toBe("rejected");
    }
    expect(store.applyTransaction({ patches: [set("G1", first), set("G2", EMPTY)] }).status).toBe(
      "applied",
    );
    expect(column(store, "G")).toEqual([1, 2, null, null, null, null]);
  });
});

// Recorded from Excel 16.0, where a fill repeats an array and cuts the last copy at its end.
describe("filling from an array formula", () => {
  const rect = (from: string, to: string) => {
    const { start, end } = range(from, to);
    return { r0: start.row, c0: start.col, r1: end.row, c1: end.col };
  };
  const cases: [name: string, from: string[], to: string[], arrays: Record<string, unknown>][] = [
    ["to the right", ["D1", "D4"], ["D1", "E4"], { E1: ["=B1:B4*2", 4] }],
    ["down by its whole height", ["D1", "D4"], ["D1", "D8"], { D5: ["=A5:A8*2", 4] }],
    ["down by half its height", ["D1", "D4"], ["D1", "D6"], { D5: ["=A5:A8*2", 2] }],
    ["a part of it to the right", ["D2", "D3"], ["D2", "E3"], { E2: ["=B2:B5*2", 2] }],
    [
      "one cell to the right",
      ["F1", "F1"],
      ["F1", "H1"],
      { G1: ["=TRANSPOSE(B1:B4)", 1], H1: ["=TRANSPOSE(C1:C4)", 1] },
    ],
  ];

  function fill_controller() {
    const { store, controller } = setup();
    const fill = new FillController({
      store,
      loadable: store,
      activeSheet: () => "s1",
      sheet: () => store.getWorkbook().sheets[0]!,
      toDataRow: (row) => row,
      rowSpan: (first, last) => ({ first, last }),
      readOnly: () => false,
      commit: (patches, reason) => controller.commit(patches, reason),
      refuseUnloaded: () => {},
      undo: () => controller.undo(),
      customLists: () => [],
    });
    return { store, fill };
  }

  function arrays(store: SheetwriteStore): Record<string, unknown> {
    const cells = store.exportSnapshot().sheets[0]!.cells.flatMap((block) => block.cells);
    return Object.fromEntries(
      cells.flatMap(({ value, ...at }) =>
        value.kind === "formula" && value.array
          ? [[`${COLUMNS[at.colOffset]}${at.rowOffset + 1}`, [value.src, value.array.rows]]]
          : [],
      ),
    );
  }

  for (const [name, from, to, expected] of cases) {
    it(name, () => {
      const { store, fill } = fill_controller();
      // `$` keeps the reference where it is, so F1 gets a relative one here.
      const src = "=TRANSPOSE(A1:A4)";
      store.applyTransaction({
        patches: [set("F1", { kind: "formula", src, array: { rows: 1, cols: 1 } })],
      });
      const before = arrays(store);

      expect(fill.fill(rect(from[0]!, from[1]!), rect(to[0]!, to[1]!))).toBe(true);

      expect(arrays(store)).toEqual({ ...before, ...expected });
    });
  }

  it("into a part of it is refused", () => {
    const { store, fill } = fill_controller();
    const before = store.exportSnapshot();

    expect(fill.fill(rect("C2", "C2"), rect("C2", "D2"))).toBe(false);

    expect(store.exportSnapshot()).toEqual(before);
  });
});
