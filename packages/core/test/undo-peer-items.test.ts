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
    heights: () => [...(sheet().rowHeights ?? [])].sort(([left], [right]) => left - right),
    hidden: () => [...(sheet().hiddenRows ?? [])],
    filtered: () => {
      const { start, end } = sheet().autoFilter!.range;
      return [start.row, end.row];
    },
    formula: (row: number) => store.getFormula({ sheet: SHEET, row, col: 0 }),
    total: () => store.getWorkbook().namedRanges?.[0]?.range?.start.row,
    settings: () => {
      const { autoFilter: filter, filters, sortKeys: keys } = sheet();
      return { filter: filter ?? null, filters: filters ?? [], keys: keys ?? [] };
    },
    rules: () => (sheet().validationRules ?? []).map(({ id, range }) => [id, range.start.row]),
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

type Item = [
  string,
  mine: (row: number) => DocumentOp,
  theirs: (row: number) => DocumentOp,
  read: (document: Document) => unknown,
];

/** These follow a peer's row edits in a stored step. */
const following: Item[] = [
  ["a note", (row) => note(row, "mine"), (row) => note(row, "theirs"), (it) => it.notes()],
  ["a merge", (row) => merge(row, row), (row) => merge(row, row + 1), (it) => it.merges()],
  ["a row height", (row) => height(row, 40), (row) => height(row, 60), (it) => it.heights()],
];

/** A workbook has only one of these, so the peer's stays. */
const single: Item[] = [["a name", total, total, (it) => it.total()]];

// `mine` lies on row 6 (index 5), which I delete. Undo brings row 6 back.
describe.each([...following, ...single])(
  "undo of a deleted row with %s",
  (_name, mine, _, read) => {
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
  },
);

test.each(following)("undo brings back %s in its row after a peer added rows above", (...item) => {
  const [, mine, theirs, read] = item;
  const document = open_document();
  document.commit(theirs(5));
  document.commit(mine(7));
  const both = read(document);
  document.close();

  const edited = open_document();
  edited.commit(mine(5));
  edited.commit(remove_rows(5));
  edited.peer(add_rows(0, 2));
  edited.peer(theirs(5));

  edited.undo();
  expect(read(edited)).toEqual(both);
  edited.close();
});

describe.each(single)("undo of a deleted row with %s", (_name, mine, theirs, read) => {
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

test("undo follows my note and my cell to the row a peer moved them to, and leaves the other row", () => {
  const document = open_document();
  document.commit(formula(5, "=5"));
  document.commit(formula(6, "=6"));
  document.commit(note(6, "other"));
  document.commit(formula(5, "=55"));
  document.commit(note(5, "mine"));
  document.peer({ op: "moveRows", sheet: SHEET, from: 5, count: 1, to: 9 });
  expect(document.notes()).toEqual([
    [5, "other"],
    [9, "mine"],
  ]);

  document.undo();
  expect(document.notes()).toEqual([[5, "other"]]);
  expect(document.formula(9)).toBe("=55");

  document.undo();
  expect(document.notes()).toEqual([[5, "other"]]);
  expect(document.formula(5)).toBe("=6");
  expect(document.formula(9)).toBe("=5");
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

test("undo of deleted rows brings back a peer's note in them, under the peer's new row", () => {
  const document = open_document();
  document.peer(note(5, "theirs"));
  document.commit(remove_rows(4, 2));
  document.peer(add_rows(0, 1));

  document.undo();
  expect(document.notes()).toEqual([[6, "theirs"]]);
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

test("undo of a new filter clears its conditions, also after a peer deleted its header row", () => {
  const document = open_document();
  const before = document.settings();
  document.commit({
    op: "setSheetMeta",
    sheet: SHEET,
    patch: {
      autoFilter: {
        range: { sheet: SHEET, start: { row: 3, col: 0 }, end: { row: 8, col: 3 } },
      },
      filters: [[1, { kind: "nonEmpty" }]],
      sortKeys: [{ col: 2, ascending: true }],
    },
  });
  document.peer(remove_rows(3, 2));

  document.undo();
  expect(document.settings()).toEqual(before);
  document.redo();
  expect(document.settings().filter).toBeNull();
  document.close();
});

test("undo of a moved rule brings it back after a peer deleted the cells it was moved to", () => {
  const document = open_document();
  const rule = (row: number): DocumentOp => ({
    op: "setValidationRule",
    sheet: SHEET,
    rule: {
      id: "rule",
      range: { sheet: SHEET, start: { row, col: 0 }, end: { row, col: 1 } },
      condition: { kind: "list", values: ["a", "b"] },
      policy: "reject",
    },
  });
  document.commit(rule(2));
  document.commit(rule(7));
  document.peer(remove_rows(7));
  expect(document.rules()).toEqual([]);

  document.undo();
  expect(document.rules()).toEqual([["rule", 2]]);
  document.close();
});

test("undo of a moved row brings back the merge that it took apart, under a peer's new row", () => {
  const document = open_document();
  document.commit(merge(6, 8));
  document.commit({ op: "moveRows", sheet: SHEET, from: 4, count: 1, to: 6 });
  expect(document.merges()).toEqual([]);
  document.peer(add_rows(3, 1));

  document.undo();
  expect(document.merges()).toEqual([[7, 9]]);
  document.close();
});
