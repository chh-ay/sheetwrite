import { beforeAll, expect, test } from "bun:test";

import { DocumentController } from "../src/document-controller.js";
import { initSheetwrite, SheetwriteStore } from "../src/index.js";
import type { Range } from "../src/types/coordinates.js";
import type { DocumentOp, NamedRangeSnapshot } from "../src/types/document.js";

beforeAll(async () => {
  await initSheetwrite();
});

const range = (sheet: string, rows: [number, number], cols: [number, number]): Range => ({
  sheet,
  start: { row: rows[0], col: cols[0] },
  end: { row: rows[1], col: cols[1] },
});

const cases: [string, string, Range, { sheet: string; row: number; col: number }][] = [
  [
    "a range that lost its last row",
    "=MATCH($C8,B1:B10)",
    range("a", [9, 10], [0, 1]),
    { sheet: "a", row: 2, col: 4 },
  ],
  [
    "a range that only the way back shortens",
    "=SUM(A3:B4)",
    range("a", [3, 5], [0, 1]),
    { sheet: "a", row: 6, col: 2 },
  ],
  [
    "a range whose first rows were pasted over",
    "=SUM(C3:C9)",
    range("b", [0, 1], [0, 0]),
    { sheet: "a", row: 2, col: 2 },
  ],
];

function open_document() {
  const sheet = (id: string, name: string) => ({
    id,
    name,
    rowCount: 14,
    columns: [..."abcdefgh"].map((key) => ({
      key,
      header: key,
      width: 80,
      type: "general" as const,
    })),
  });
  const store = new SheetwriteStore({
    activeSheet: "a",
    sheets: [sheet("a", "Data"), sheet("b", "Other")],
  });
  const controller = new DocumentController({
    store,
    readOnly: () => false,
    epoch: () => 0,
    materializeVirtualColumns: (patches) => patches,
    onMutationRejected: () => {},
    onHistoryApplied: () => {},
  });

  return { store, controller };
}

test.each(cases)("undo of a cut restores %s", (_name, src, block, to) => {
  const { store, controller } = open_document();
  const addr = { sheet: "a", row: 1, col: 5 };
  controller.commit([{ op: "set", addr, value: { kind: "formula", src } }], "api");

  expect(controller.commit([{ op: "moveCells", range: block, to }], "api").status).toBe("applied");
  controller.undo();
  expect(store.getFormula(addr)).toBe(src);

  controller.destroy();
  store.dispose();
});

const names: NamedRangeSnapshot[] = [
  { name: "Total", formula: "=SUM(Data!$B$1:$B$9)" },
  { name: "Block", range: range("a", [0, 8], [1, 1]) },
  { name: "Total", scope: "b", formula: "=SUM(Data!$B$1:$B$9)*2" },
];

const moves: [string, DocumentOp][] = [
  [
    "a cut to another sheet",
    { op: "moveCells", range: range("a", [0, 0], [1, 1]), to: { sheet: "b", row: 3, col: 3 } },
  ],
  ["moved rows", { op: "moveRows", sheet: "a", from: 8, count: 1, to: 11 }],
];

test.each(moves)("undo of %s restores names and a formula", (_name, move) => {
  const { store, controller } = open_document();
  const addr = { sheet: "b", row: 0, col: 0 };
  controller.commit(
    [
      ...names.map((name): DocumentOp => ({ op: "setNamedRange", namedRange: name })),
      { op: "set", addr, value: { kind: "formula", src: "=SUM(Data!B1:B9)" } },
    ],
    "api",
  );
  const before = store.exportSnapshot();

  expect(controller.commit([move], "api").status).toBe("applied");
  expect(store.exportSnapshot()).not.toEqual(before);
  controller.undo();
  expect(store.exportSnapshot()).toEqual(before);

  controller.destroy();
  store.dispose();
});

test("a cut into a spill is undone, and the formula spills again", () => {
  const { store, controller } = open_document();
  const at = (row: number, col: number) => ({ sheet: "a", row, col });
  const column = () => [0, 1, 2].map((row) => store.getCell(at(row, 0)).resolved);
  controller.commit(
    [
      { op: "set", addr: at(0, 0), value: { kind: "formula", src: "=SEQUENCE(3)" } },
      { op: "set", addr: at(6, 3), value: { kind: "literal", value: 7 } },
    ],
    "api",
  );

  const cut: DocumentOp = { op: "moveCells", range: range("a", [6, 6], [3, 3]), to: at(1, 0) };
  controller.commit([cut], "api");
  expect(column()).toEqual(["#SPILL!", 7, null]);

  controller.undo();
  expect(column()).toEqual([1, 2, 3]);
  expect(store.getCell(at(6, 3)).resolved).toBe(7);

  controller.destroy();
  store.dispose();
});

test("a name whose cell a cut is pasted over reads #REF! in the document too, until undo", () => {
  const { store, controller } = open_document();
  const rate: NamedRangeSnapshot = { name: "Rate", range: range("a", [3, 3], [1, 1]) };
  controller.commit([{ op: "setNamedRange", namedRange: rate }], "api");

  const cut = range("b", [6, 7], [1, 1]);
  controller.commit([{ op: "moveCells", range: cut, to: { sheet: "a", row: 3, col: 1 } }], "api");
  expect(store.getWorkbook().namedRanges).toEqual([{ name: "Rate", formula: "=#REF!" }]);

  controller.undo();
  expect(store.getWorkbook().namedRanges).toEqual([rate]);
  controller.destroy();
  store.dispose();
});
