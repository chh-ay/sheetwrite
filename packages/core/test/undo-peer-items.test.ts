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

  test("leaves it out after a peer added rows above, and keeps the peer's", () => {
    const document = open_document();
    document.commit(mine(5));
    document.commit(remove_rows(5));
    document.peer(add_rows(0, 2));
    document.peer(theirs(5));
    const peers = read(document);

    document.undo();
    expect(read(document)).toEqual(peers);
    document.close();
  });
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

/** My edit, what someone else writes afterwards, and what my undo replaces or deletes of it. */
test.each<[string, DocumentOp, readonly DocumentOp[]]>([
  [
    "a cell, note and row height in rows that I inserted",
    { op: "addRows", sheet: SHEET, at: 3, count: 2 },
    [formula(3, "=7"), note(4, "theirs"), height(3, 44)],
  ],
  ["the cell that I typed in", formula(5, "=1"), [formula(5, "=7")]],
  [
    "a cell in the column that I inserted",
    {
      op: "addColumns",
      sheet: SHEET,
      at: 0,
      columns: [{ key: "new", header: "new", width: 80, type: "general" }],
    },
    [formula(5, "=7")],
  ],
])("undo and redo lead back to what someone else wrote: %s", (_name, mine, theirs) => {
  const document = open_document();
  const state = () => [
    document.notes(),
    document.heights(),
    ...Array.from({ length: 14 }, (_, row) => document.formula(row)),
  ];
  document.commit(mine);
  for (const operation of theirs) document.peer(operation);
  const before = state();
  expect(before).toContain("=7");

  for (const _round of [1, 2]) {
    document.undo();
    expect(state()).not.toEqual(before);
    document.redo();
    expect(state()).toEqual(before);
  }
  document.close();
});
