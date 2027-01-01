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

describe.each([
  ["without a totals row", false],
  ["with a totals row", true],
])("a table %s whose rows somebody else deleted", (_name, totals) => {
  const remove = (first: number, count: number): DocumentOp => ({
    op: "removeRows",
    sheet: "a",
    at: first,
    count,
  });
  const header_alone = area("a", TOP, 1, TOP + Number(totals), 2);
  const read = (store: SheetwriteStore) =>
    [0, 1].map((row) => store.getCell(at("b", row, 0)).resolved);
  /** As over the one blank row that Excel keeps. */
  const AS_ONE_BLANK_ROW = [0, 1];

  test("keeps its header, its name and its formulas, also in the saved document", () => {
    const { store, controller } = table_document(totals);
    expect(controller.applyRemoteOperations([remove(TOP + 1, 3)]).status).toBe("applied");

    const [table] = store.getWorkbook().sheets[0]!.tables!;
    expect(table).toMatchObject({ name: "Sales", range: header_alone, totalsRow: totals });
    expect(store.getFormula(at("b", 0, 0))).toBe("=SUM(Sales[Qty])");
    expect(read(store)).toEqual(AS_ONE_BLANK_ROW);

    const opened = SheetwriteStore.fromSnapshot(store.exportSnapshot());
    expect(opened.getWorkbook().sheets[0]!.tables).toEqual([table!]);
    expect(read(opened)).toEqual(read(store));
    opened.dispose();
    controller.destroy();
    store.dispose();
  });

  test("reads like one with a blank row, which a person's own delete leaves", () => {
    const sources = [
      "=SUM(Sales[Qty])",
      "=AVERAGE(Sales[Qty])",
      "=MAX(Sales[Qty])",
      "=ROWS(Sales)",
      "=COLUMNS(Sales)",
      "=COUNTA(Sales)",
      "=COUNTBLANK(Sales[Qty])",
      '=SUMIFS(Sales[Qty],Sales[Item],"pen")',
      '=COUNTIF(Sales[Item],"pen")',
      "=SUBTOTAL(109,Sales[Qty])",
      "=SUMPRODUCT(Sales[Qty]*2)",
      "=INDEX(Sales[Qty],1)",
      '=XLOOKUP("pen",Sales[Item],Sales[Qty],"none")',
      '=VLOOKUP("pen",Sales,2,FALSE)',
      "=Sales[Qty]",
      "=Sales[Qty]+1",
      "=Sales",
      '=TEXTJOIN(",",TRUE,Sales)',
      '=FILTER(Sales[Qty],Sales[Qty]>0,"none")',
      "=COUNTA(Sales[[#Data],[#Totals]])",
    ];
    const place = (index: number) => at("c", index % ROWS, Math.floor(index / ROWS) * 3);
    const answers_after = (who: "this person" | "somebody else") => {
      const { store, controller, edit } = table_document(totals);
      const written = sources.map((source, index) => formula(place(index), source));
      expect(edit(...written)).toBe("applied");

      const sheet = store.getWorkbook().sheets[0]!;
      const status =
        who === "this person"
          ? edit(...deleteRowsOperations(sheet, TOP + 1, 3))
          : controller.applyRemoteOperations([remove(TOP + 1, 3)]).status;
      expect(status).toBe("applied");

      const shown = sources.map((source, index) => [source, store.getCell(place(index)).resolved]);
      controller.destroy();
      store.dispose();
      return shown;
    };

    expect(answers_after("somebody else")).toEqual(answers_after("this person"));
  });

  test("names the row below its header as its place, and never a row that doesn't exist", () => {
    const sources = [
      "=ROW(Sales[Qty])",
      "=ROW(Sales)",
      "=ROW(INDEX(Sales[Qty],1))",
      "=ROWS(Sales[Qty])",
      "=COLUMN(Sales[Qty])",
      "=MAX(ROW(Sales[Qty]))-ROW(Sales[[#Headers],[Qty]])",
      "=ADDRESS(ROW(Sales[Qty]),3)",
      '=CELL("address",Sales[Qty])',
      '=CELL("row",Sales[Qty])',
      '=CELL("col",Sales[Qty])',
      '=CELL("contents",Sales[Qty])',
      "=ROW(OFFSET(Sales[Qty],0,0))",
      "=SUM(OFFSET(Sales[Qty],0,1))",
      "=SUM(OFFSET(Sales[Qty],1,0))",
      '=SUM(INDIRECT("Sales[Qty]"))',
      '=ROW(INDIRECT("Sales[Qty]"))',
      `=ROWS(Sales[Qty]:One!C${TOP + 1})`,
      `=ROWS(INDEX(Sales[Qty],1):One!C${TOP + 1})`,
    ];
    const place = (index: number) => at("c", index % ROWS, Math.floor(index / ROWS) * 3);
    const { store, controller, edit } = table_document(totals);
    const written = sources.map((source, index) => formula(place(index), source));
    expect(edit(...written)).toBe("applied");
    expect(controller.applyRemoteOperations([remove(TOP + 1, 3)]).status).toBe("applied");
    const shown = () => sources.map((_source, index) => store.getCell(place(index)).resolved);

    // Counted from 1, the header stands in row TOP + 1.
    const places_from = (row: number) => {
      const cell = `$C$${row}`;
      return [row, row, row, 1, 3, 1, cell, `One!${cell}`, row, 3, 0, row, 0, 0, 0, row, 2, 2];
    };
    // The totals stand right below the header, so there is no place for a row of data.
    const no_place = ["#REF!", "#REF!", "#REF!", 1, 3, "#REF!", "#REF!", "#REF!", "#REF!", 3, 0];
    const not_from_it = ["#REF!", "#REF!", "#REF!", 0, "#REF!", "#REF!", "#REF!"];
    const expected = (row: number) => (totals ? [...no_place, ...not_from_it] : places_from(row));
    const as_text = (values: readonly unknown[]) =>
      values.map((value) =>
        typeof value === "object" && value !== null ? Object.values(value).join() : value,
      );
    expect(as_text(shown())).toEqual(expected(TOP + 2));

    // A stranger's cell right below the header belongs to nobody's table.
    const below = at("a", TOP + 1 + Number(totals), 2);
    const value = { kind: "literal", value: 700 } as const;
    expect(edit({ op: "set", addr: below, value })).toBe("applied");
    expect(read(store)).toEqual(AS_ONE_BLANK_ROW);
    expect(store.getCell(place(14)).resolved).toBe(0);
    expect(store.getCell(place(10)).resolved).toBe(0);
    controller.undo();

    expect(edit({ op: "addRows", sheet: "a", at: 0, count: 1 })).toBe("applied");
    expect(as_text(shown()).slice(0, 16)).toEqual(expected(TOP + 3).slice(0, 16));
    controller.destroy();
    store.dispose();
  });

  test("gets its row back when a person undoes his own delete", () => {
    const { store, controller, edit } = table_document(totals);
    expect(edit(remove(TOP + 3, 1))).toBe("applied");
    expect(controller.applyRemoteOperations([remove(TOP + 1, 2)]).status).toBe("applied");
    expect(store.getWorkbook().sheets[0]!.tables![0]!.range).toEqual(header_alone);

    controller.undo();
    expect(store.getWorkbook().sheets[0]!.tables![0]!.range).toEqual(
      area("a", TOP, 1, TOP + 1 + Number(totals), 2),
    );
    expect(store.getCell(at("a", TOP + 1, 1)).resolved).toBe("pad");
    expect(read(store)).toEqual([5, 1]);
    controller.destroy();
    store.dispose();
  });

  test("can be renamed and removed, but a person can't make one like it", () => {
    const { store, controller, edit } = table_document(totals);
    expect(edit(remove(TOP + 1, 3))).toBe("rejected");
    const shrink = { op: "updateTable", sheet: "a", tableId: "sales" } as const;
    expect(edit({ ...shrink, patch: { range: header_alone } })).toBe("rejected");

    expect(controller.applyRemoteOperations([remove(TOP + 1, 3)]).status).toBe("applied");
    expect(edit({ ...shrink, patch: { name: "Orders" } })).toBe("applied");
    expect(store.getFormula(at("b", 0, 0))).toBe("=SUM(Orders[Qty])");
    const table = { ...store.getWorkbook().sheets[0]!.tables![0]!, id: "other", name: "Other" };
    expect(edit({ op: "removeTable", sheet: "a", tableId: "sales" })).toBe("applied");
    expect(edit({ op: "addTable", table })).toBe("rejected");
    controller.undo();
    expect(store.getWorkbook().sheets[0]!.tables![0]!.range).toEqual(header_alone);
    controller.destroy();
    store.dispose();
  });
});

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
