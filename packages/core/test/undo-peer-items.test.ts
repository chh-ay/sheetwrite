import { beforeAll, describe, expect, test } from "bun:test";

import { DocumentController } from "../src/document-controller.js";
import { initSheetwrite, SheetwriteStore } from "../src/index.js";
import type { DocumentOp } from "../src/types/document.js";

beforeAll(async () => {
  await initSheetwrite();
});

const SHEET = "a";
const COLUMNS = [..."abcd"];

function open_document() {
  const store = new SheetwriteStore({
    activeSheet: SHEET,
    sheets: [
      {
        id: SHEET,
        name: "Data",
        rowCount: 12,
        columns: COLUMNS.map((key) => ({ key, header: key, width: 80, type: "general" as const })),
      },
    ],
  });
  const controller = new DocumentController({
    store,
    readOnly: () => false,
    epoch: () => 0,
    materializeVirtualColumns: (patches) => patches,
    onMutationRejected: () => {},
    onHistoryApplied: () => {},
  });
  const sheet = () => store.getWorkbook().sheets[0]!;

  return {
    commit: (operation: DocumentOp) =>
      expect(controller.commit([operation], "api").status).toBe("applied"),
    peer: (operation: DocumentOp) =>
      expect(controller.applyRemoteOperations([operation]).status).toBe("applied"),
    undo: () => controller.undo(),
    redo: () => controller.redo(),
    notes: () => (sheet().notes ?? []).map(({ addr, text }) => [addr.row, text]),
    merges: () => (sheet().merges ?? []).map(({ r0, r1 }) => [r0, r1]),
    heights: () => [...(sheet().rowHeights ?? [])],
    hidden: () => [...(sheet().hiddenRows ?? [])],
    filtered: () => {
      const { start, end } = sheet().autoFilter!.range;
      return [start.row, end.row];
    },
    formula: (row: number) => store.getFormula({ sheet: SHEET, row, col: 0 }),
    total: () => store.getWorkbook().namedRanges?.[0]?.range?.start.row,
    close: () => {
      controller.destroy();
      store.dispose();
    },
  };
}

type Document = ReturnType<typeof open_document>;

const note = (row: number, text: string): DocumentOp => ({
  op: "setNote",
  addr: { sheet: SHEET, row, col: 0 },
  text,
});
const formula = (row: number, src: string): DocumentOp => ({
  op: "set",
  addr: { sheet: SHEET, row, col: 0 },
  value: { kind: "formula", src },
});
const merge = (r0: number, r1: number): DocumentOp => ({
  op: "addMerge",
  sheet: SHEET,
  merge: { r0, c0: 0, r1, c1: 1 },
});
const height = (row: number, value: number): DocumentOp => ({
  op: "setRowMeta",
  sheet: SHEET,
  row,
  meta: { height: value },
});
const total = (row: number): DocumentOp => ({
  op: "setNamedRange",
  namedRange: {
    name: "Total",
    range: { sheet: SHEET, start: { row, col: 0 }, end: { row, col: 0 } },
  },
});
const remove_rows = (at: number, count = 1): DocumentOp => ({
  op: "removeRows",
  sheet: SHEET,
  at,
  count,
});
const add_rows = (at: number, count: number): DocumentOp => ({
  op: "addRows",
  sheet: SHEET,
  at,
  count,
});

const items: [
  string,
  (row: number) => DocumentOp,
  (row: number) => DocumentOp,
  (document: Document) => unknown,
][] = [
  ["a note", (row) => note(row, "mine"), (row) => note(row, "theirs"), (it) => it.notes()],
  ["a row height", (row) => height(row, 40), (row) => height(row, 60), (it) => it.heights()],
  ["a merge", (row) => merge(row, row), (row) => merge(row, row + 1), (it) => it.merges()],
  ["a name", total, total, (it) => it.total()],
];

// `mine` lies on row 6 (index 5), which I delete. Undo brings row 6 back.
describe.each(items)("undo of a deleted row with %s", (_name, mine, theirs, read) => {
  test("brings it back when no peer changed anything", () => {
    const document = open_document();
    document.commit(mine(5));
    const before = read(document);
    document.commit(remove_rows(5));

    document.undo();
    expect(read(document)).toEqual(before);
    document.close();
  });

  test("brings it back after a peer added rows further down", () => {
    const document = open_document();
    document.commit(mine(5));
    const before = read(document);
    document.commit(remove_rows(5));
    document.peer(add_rows(8, 2));

    document.undo();
    expect(read(document)).toEqual(before);
    document.close();
  });
});

const left_out = items.filter(([name]) => name !== "a row height");

test.each(left_out)(
  "undo leaves %s out once a peer moved its row and wrote their own",
  (_name, mine, theirs, read) => {
    const document = open_document();
    document.commit(mine(5));
    document.commit(remove_rows(5));
    document.peer(add_rows(0, 2));
    document.peer(theirs(5));
    const peers = read(document);

    document.undo();
    expect(read(document)).toEqual(peers);
    document.close();
  },
);

test("undo brings a row height back where its row is by now, and keeps a peer's", () => {
  const document = open_document();
  document.commit(height(5, 40));
  document.commit(remove_rows(5));
  document.peer(add_rows(0, 2));
  document.peer(height(5, 60));

  document.undo();
  expect(document.heights().sort()).toEqual([
    [5, 60],
    [7, 40],
  ]);
  document.close();
});

test("undo follows my cell to the row a peer moved it to, and leaves the peer's cell and note", () => {
  const document = open_document();
  document.commit(formula(5, "=5"));
  document.commit(formula(6, "=6"));
  document.commit(note(6, "theirs"));
  document.commit(formula(5, "=55"));
  document.commit(note(5, "mine"));
  document.peer({ op: "moveRows", sheet: SHEET, from: 5, count: 1, to: 9 });

  document.undo();
  document.undo();
  expect(document.formula(5)).toBe("=6");
  expect(document.formula(9)).toBe("=5");
  expect(document.notes()).toEqual([
    [5, "theirs"],
    [9, "mine"],
  ]);
  document.close();
});

test("undo keeps a note that a peer wrote in the cell of mine", () => {
  const document = open_document();
  document.commit(note(5, "mine"));
  document.commit(note(5, "changed"));
  document.peer(note(5, "theirs"));

  document.undo();
  expect(document.notes()).toEqual([[5, "theirs"]]);
  document.redo();
  expect(document.notes()).toEqual([[5, "theirs"]]);
  document.close();
});

test("a peer's note next to the deleted row moves on, and mine comes back above it", () => {
  const document = open_document();
  document.commit(note(5, "mine"));
  document.commit(remove_rows(5));
  document.peer(note(5, "theirs"));

  document.undo();
  expect(document.notes()).toEqual([
    [6, "theirs"],
    [5, "mine"],
  ]);
  document.close();
});

test("undo keeps a name that a peer defined again", () => {
  const document = open_document();
  document.commit(total(5));
  document.commit(remove_rows(5));
  document.peer(total(2));

  document.undo();
  expect(document.total()).toBe(2);
  document.close();
});

test("undo shows a row that I hid, also after a peer deleted a row above", () => {
  const document = open_document();
  document.commit({ op: "setRowMeta", sheet: SHEET, row: 4, meta: { hidden: true } });
  document.peer(remove_rows(0));
  expect(document.hidden()).toEqual([3]);

  document.undo();
  expect(document.hidden()).toEqual([]);
  document.redo();
  expect(document.hidden()).toEqual([3]);
  document.close();
});

test("undo of a moved last row gives the filter its range back, with a peer's row in it", () => {
  const document = open_document();
  const range = { sheet: SHEET, start: { row: 0, col: 0 }, end: { row: 7, col: 3 } };
  document.commit({ op: "setSheetMeta", sheet: SHEET, patch: { autoFilter: { range } } });
  document.commit({ op: "moveRows", sheet: SHEET, from: 7, count: 1, to: 3 });
  document.peer(add_rows(5, 1));

  document.undo();
  expect(document.filtered()).toEqual([0, 8]);
  document.close();
});
