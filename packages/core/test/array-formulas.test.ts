import { afterEach, beforeAll, describe, expect, it } from "bun:test";

import { DocumentController } from "../src/document-controller.js";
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
