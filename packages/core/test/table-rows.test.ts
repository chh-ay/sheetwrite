import { beforeAll, describe, expect, spyOn, test } from "bun:test";

import { deleteRowsOperations } from "../src/delete-rows.js";
import { initSheetwrite, SheetwriteStore } from "../src/index.js";
import { reportUnloadableSnapshot } from "../src/store/snapshot-codec.js";
import type { DocumentOp } from "../src/types/document.js";
import { area, at, documentState, formula, openDocument, ROWS } from "./full-document.js";

beforeAll(async () => {
  await initSheetwrite();
});

const TOP = 3;

/** A table with three rows of data, and formulas that read each part of it. */
function table_document(totals_row: boolean) {
  const rows = [
    ["Item", "Qty"],
    ["pen", 2],
    ["ink", 3],
    ["pad", 5],
    ...(totals_row ? [["all", 10]] : []),
  ];
  const last = TOP + rows.length - 1;

  const document = openDocument();
  const status = document.edit(
    ...rows.flatMap((cells, row) =>
      cells.map((value, col): DocumentOp => ({
        op: "set",
        addr: at("a", TOP + row, 1 + col),
        value: { kind: "literal", value },
      })),
    ),
    {
      op: "addTable",
      table: {
        id: "sales",
        name: "Sales",
        range: area("a", TOP, 1, last, 2),
        headerRow: true,
        totalsRow: totals_row,
        columns: [
          { id: "item", name: "Item" },
          { id: "qty", name: "Qty" },
        ],
      },
    },
    formula(at("b", 0, 0), "=SUM(Sales[Qty])"),
    formula(at("b", 1, 0), "=ROWS(Sales)"),
    formula(at("b", 2, 0), "=COUNTA(Sales[#All])"),
    formula(at("b", 3, 0), "=Sales[[#Headers],[Qty]]"),
    formula(at("b", 4, 0), "=ROWS(Sales[#Totals])"),
  );
  expect(status).toBe("applied");

  return { ...document, last };
}

/** Every deletion and move of rows that starts, ends or lands near the table. */
function row_edits(last: number): DocumentOp[] {
  const operations: DocumentOp[] = [];
  for (let first = TOP - 1; first <= last + 1; first++) {
    for (let count = 1; count <= last - TOP + 3 && first + count <= ROWS; count++) {
      operations.push({ op: "removeRows", sheet: "a", at: first, count });
      for (let to = TOP - 2; to <= last + 2 && to + count <= ROWS; to++) {
        if (to !== first) operations.push({ op: "moveRows", sheet: "a", from: first, count, to });
      }
    }
  }
  return operations;
}

describe.each([
  ["without a totals row", false],
  ["with a totals row", true],
])("rows of a table %s", (_name, totals) => {
  test("can go in any order: the document opens, and undo and redo restore it", () => {
    const { store, controller, edit, last } = table_document(totals);
    const start = documentState(store);
    const edits = row_edits(last);
    const wrong: string[] = [];

    const apply = (operation: DocumentOp, inside: () => void) => {
      const before = documentState(store);
      if (edit(operation) !== "applied") return;

      const what = JSON.stringify(operation);
      try {
        const after = documentState(store);
        inside();
        controller.undo();
        if (documentState(store).join() !== before.join()) wrong.push(`undo of ${what}`);
        controller.redo();
        if (documentState(store).join() !== after.join()) wrong.push(`redo of ${what}`);
      } catch (error) {
        wrong.push(`${String(error).slice(0, 80)} after ${what}`);
      }
      controller.undo();
    };

    for (const [index, first] of edits.entries()) {
      apply(first, () => apply(edits[(index * 7 + 3) % edits.length]!, () => {}));
      if (wrong.length > 12) break;
    }

    expect(wrong).toEqual([]);
    expect(documentState(store)).toEqual(start);
    controller.destroy();
    store.dispose();
  }, 30_000);
});

test("an edit that someone else already made always applies, and the document opens", () => {
  for (const totals of [false, true]) {
    const { last } = table_document(totals);
    const wrong: string[] = [];

    for (const operation of row_edits(last)) {
      const { store, controller } = table_document(totals);
      const what = JSON.stringify(operation);
      const { status } = controller.applyRemoteOperations([operation]);
      if (status !== "applied") wrong.push(`${status}: ${what}`);
      try {
        documentState(store);
      } catch (error) {
        wrong.push(`${String(error).slice(0, 80)} after ${what}`);
      }
      controller.destroy();
      store.dispose();
    }

    expect(wrong).toEqual([]);
  }
}, 30_000);

/** Two merged cells, and moves that take a line of the first one along. */
test.each([
  ["a column to the front", [9, 4, 9, 5], [9, 1, 12, 1], "moveColumns", 5, 1],
  ["a row to the end", [1, 1, 3, 3], [6, 3, 7, 4], "moveRows", 3, 12],
] as const)("a move of %s that cuts a merged cell", (_name, first, second, op, from, to) => {
  const merge = ([r0, c0, r1, c1]: readonly [number, number, number, number]) => ({
    r0,
    c0,
    r1,
    c1,
  });
  const merges = [merge(first), merge(second)];
  const move = { op, sheet: "a", from, count: 1, to: Math.min(to, 12) } as DocumentOp;
  const setup = () => {
    const document = openDocument();
    const added = merges.map((added_merge): DocumentOp => ({
      op: "addMerge",
      sheet: "a",
      merge: added_merge,
    }));
    expect(document.edit(...added)).toBe("applied");
    return document;
  };

  const own = setup();
  expect(own.edit(move)).toBe("rejected");
  expect(own.refusals).toEqual(["We can't do that to a merged cell."]);

  const remote = setup();
  expect(remote.controller.applyRemoteOperations([move]).status).toBe("applied");
  documentState(remote.store);
  expect(remote.store.getWorkbook().sheets[0]?.merges).toHaveLength(1);

  own.store.dispose();
  remote.store.dispose();
});

test.each([
  ["header", 3, "Item", { headerRow: true, totalsRow: false }],
  ["totals", 7, "all", { headerRow: false, totalsRow: true }],
])(
  "a workbook that 0.8.1 saved with only a table's %s row left opens again",
  (_row, row, text, flags) => {
    const { store } = table_document(true);
    const snapshot = store.exportSnapshot();
    const [sheet] = snapshot.sheets;
    const table = { ...sheet!.tables![0]!, range: area("a", row, 1, row, 2) };
    const saved = { ...snapshot, sheets: snapshot.sheets.with(0, { ...sheet!, tables: [table] }) };

    const warn = spyOn(console, "warn").mockImplementation(() => {});
    const opened = SheetwriteStore.fromSnapshot(saved);
    expect(warn).toHaveBeenCalledTimes(1);
    expect(opened.getWorkbook().sheets[0]!.tables![0]).toMatchObject(flags);
    expect(opened.getCell(at("a", row, 1)).resolved).toBe(text);

    warn.mockRestore();
    opened.dispose();
    store.dispose();
  },
);

test("a development build reports a saved workbook that can't be opened again", () => {
  const { store } = table_document(true);
  const report = spyOn(console, "error").mockImplementation(() => {});
  const snapshot = store.exportSnapshot();
  reportUnloadableSnapshot(snapshot);
  expect(report).not.toHaveBeenCalled();

  const [table] = snapshot.sheets[0]!.tables!;
  const broken = { ...table!, range: area("a", TOP, 1, TOP, 2) };
  const sheets = snapshot.sheets.with(0, { ...snapshot.sheets[0]!, tables: [broken] });
  reportUnloadableSnapshot({ ...snapshot, sheets });
  expect(report).toHaveBeenCalledTimes(1);

  report.mockRestore();
  store.dispose();
});

test("deleted rows leave the table that Excel recorded", async () => {
  const recorded = new URL("../../../test/conformance/table-rows-deleted.txt", import.meta.url);
  const lines = (await Bun.file(recorded).text()).trimEnd().split("\n");
  const differs: string[] = [];
  let checked = 0;

  for (const line of lines.filter((text) => !text.startsWith("#"))) {
    const [totals, rows = "", state = "", kept_totals] = line.split(" ");
    const [first = 0, last = 0] = rows.split(":").map(Number);
    const { store, controller, edit } = table_document(totals === "totals");
    const before = documentState(store);

    // Excel counts rows from 1, and its table starts in the same row as this one.
    const [sheet] = store.getWorkbook().sheets;
    const status = edit(...deleteRowsOperations(sheet!, first - 1, last - first + 1));
    documentState(store);

    const table = store.getWorkbook().sheets[0]?.tables?.[0];
    const { start, end } = table?.range ?? area("a", 0, 0, 0, 0);
    const after = table
      ? `B${start.row + 1}:C${end.row + 1}${table.totalsRow ? " totals" : ""}`
      : "gone";
    const expected = [state, kept_totals].filter(Boolean).join(" ");
    const shown = status === "applied" ? after : "refused";
    if (shown !== expected) differs.push(`${line}, but ${shown}`);

    if (status === "applied") controller.undo();
    if (documentState(store).join() !== before.join()) differs.push(`${line}: not undone`);
    checked += 1;
    controller.destroy();
    store.dispose();
  }

  expect(differs).toEqual([]);
  expect(checked).toBe(44);
});

/** Excel's Insert Cut Cells on `B4:C7`, or `B4:C8` with totals: rows, the row they go before. */
describe.each([
  ["without a totals row", false, "B4:C7"],
  ["with a totals row", true, "B4:C8"],
])("rows moved around a table %s", (_name, totals, range) => {
  type Move = readonly [
    name: string,
    first: number,
    last: number,
    before: number,
    status: "applied" | "rejected",
  ];
  const moves: readonly Move[] = [
    ["a data row to the last place of the data", 5, 5, 8, "applied"],
    ["the last data row to the first place", 7, 7, 5, "applied"],
    ["the whole table down", 4, totals ? 8 : 7, 12, "applied"],
    ["a row above it to below it", 2, 2, 11, "applied"],
    ["a data row above the header", 5, 5, 4, "rejected"],
    ["all data above the header", 5, 7, 4, "rejected"],
    ["the header into the data", 4, 4, 6, "rejected"],
    ["a data row out of the table", 7, 7, 10, "rejected"],
  ];
  const at_its_end: readonly Move[] = totals
    ? [
        ["the totals into the data", 8, 8, 6, "rejected"],
        ["a data row below the totals", 7, 7, 9, "rejected"],
      ]
    : [["an outside row right below it", 9, 9, 8, "applied"]];

  test.each([...moves, ...at_its_end])("%s", (_move, first, last, before, expected) => {
    const { store, controller, edit } = table_document(totals);
    const start = documentState(store);
    const count = last - first + 1;
    const to = before > first ? before - 1 - count : before - 1;

    expect(edit({ op: "moveRows", sheet: "a", from: first - 1, count, to })).toBe(expected);

    if (expected === "applied") {
      documentState(store);
      const table = store.getWorkbook().sheets[0]!.tables![0]!;
      const shift = first === 4 ? to - 3 : first === 2 ? -1 : 0;
      const top = 4 + shift;
      const height = totals ? 4 : 3;
      expect(table.range).toEqual(area("a", top - 1, 1, top - 1 + height, 2));
      if (shift === 0) expect(range).toBe(`B${top}:C${top + height}`);
      expect([table.headerRow, table.totalsRow]).toEqual([true, totals]);
      expect(store.getCell(at("b", 0, 0)).resolved).toBe(10);
      controller.undo();
    }
    expect(documentState(store)).toEqual(start);
    controller.destroy();
    store.dispose();
  });
});
