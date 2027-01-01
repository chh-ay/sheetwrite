import { beforeAll, describe, expect, test } from "bun:test";

import { DocumentController } from "../src/document-controller.js";
import { initSheetwrite, SheetwriteStore } from "../src/index.js";
import type { DocumentOp, Sheet } from "../src/types/document.js";
import {
  area,
  AROUND_THE_CELLS,
  at,
  column,
  COLUMNS,
  deleteColumns,
  deleteRows,
  documentState,
  formula,
  openDocument,
  ROWS,
} from "./full-document.js";

beforeAll(async () => {
  await initSheetwrite();
});

describe("undo of deleted rows and columns restores what they took", () => {
  test.each([
    ["a reference to a deleted cell", formula(at("a", 0, 5), "=E1"), deleteColumns("a", 4)],
    ["the last row of a range", formula(at("a", 0, 3), "=SUM(C1:C10)"), deleteRows("a", 9)],
    ["a range on another sheet", formula(at("a", 0, 0), "=SUM(Two!A1:A3)"), deleteRows("b", 0)],
    ["a table reference", formula(at("a", 0, 0), "=SUM(Sales[Qty])"), deleteColumns("c", 1)],
    ["a name", formula(at("a", 0, 0), "=Rate*2"), deleteRows("a", 3)],
  ])("%s", (_what, written, deleted) => {
    const { store, controller, edit } = openDocument();
    expect(edit(...AROUND_THE_CELLS)).toBe("applied");
    expect(edit(written)).toBe("applied");
    const before = documentState(store);

    expect(edit(deleted)).toBe("applied");
    const after = documentState(store);
    expect(after).not.toEqual(before);

    controller.undo();
    expect(documentState(store)).toEqual(before);

    controller.redo();
    expect(documentState(store)).toEqual(after);

    controller.destroy();
    store.dispose();
  });

  test("a name whose cells are gone reads #REF!, as in Excel", () => {
    const { store, controller, edit } = openDocument();
    edit(...AROUND_THE_CELLS, formula(at("b", 0, 0), "=Rate*2"));

    edit(deleteRows("a", 3));

    expect(store.getCell(at("b", 0, 0)).resolved).toBe("#REF!");
    expect(store.getWorkbook().namedRanges).toContainEqual({ name: "Rate", formula: "=#REF!" });

    controller.destroy();
    store.dispose();
  });

  test("a formula typed into a deleted row can still be undone", () => {
    const { store, controller, edit, text } = openDocument();
    edit(formula(at("a", 6, 2), "=COLUMN(E6)"));
    edit(deleteRows("a", 5, 2));

    controller.undo();
    expect(text(at("a", 6, 2))).toBe("=COLUMN(E6)");

    controller.undo();
    expect(text(at("a", 6, 2))).toBeNull();

    controller.destroy();
    store.dispose();
  });

  test("a refused transaction leaves the document as it was", () => {
    const { store, controller, edit } = openDocument();
    edit(...AROUND_THE_CELLS, formula(at("a", 0, 5), "=SUM(B1:B4)+Rate"));
    const before = documentState(store);

    // The sort would cut through the merge, after the rows are gone.
    const status = edit(deleteRows("a", 3), {
      op: "permuteRows",
      range: area("a", 7, 3, 8, 3),
      encoding: "u32le-base64-v1",
      order: Buffer.from(Uint32Array.of(1, 0).buffer).toString("base64"),
    });

    expect(status).toBe("rejected");
    expect(documentState(store)).toEqual(before);

    controller.destroy();
    store.dispose();
  });
});

describe("undo of moved rows and columns restores every item they touch", () => {
  const more_items: readonly DocumentOp[] = [
    { op: "setNote", addr: at("c", 3, 1), text: "in the table" },
    {
      op: "setSheetMeta",
      sheet: "a",
      patch: { rowGroups: [{ start: 4, end: 7, collapsed: false }] },
    },
    {
      op: "setSheetMeta",
      sheet: "b",
      patch: {
        autoFilter: { range: area("b", 1, 0, 9, 3) },
        filters: [[1, { kind: "contains", text: "x" }]],
      },
    },
    {
      op: "addTable",
      table: {
        id: "stock",
        name: "Stock",
        range: area("c", 3, 2, 7, 3),
        headerRow: true,
        totalsRow: false,
        columns: [
          { id: "place", name: "Place" },
          { id: "left", name: "Left" },
        ],
      },
    },
    { op: "set", addr: at("c", 3, 1), value: { kind: "literal", value: 5 } },
    { op: "set", addr: at("c", 5, 3), value: { kind: "literal", value: 7 } },
    formula(at("b", 0, 5), "=SUM(One!A2:A9)+SUM(Sales[Qty])*10+SUM(Stock[Left])"),
  ];

  test.each(
    ["a", "b", "c"].flatMap((sheet) => [
      { sheet, op: "moveRows" as const, lines: ROWS },
      { sheet, op: "moveColumns" as const, lines: COLUMNS },
    ]),
  )("$op on sheet $sheet", ({ sheet, op, lines }) => {
    const { store, controller, edit } = openDocument();
    expect(edit(...AROUND_THE_CELLS, ...more_items)).toBe("applied");
    const before = documentState(store);
    const wrong: string[] = [];

    for (const count of [1, 3]) {
      for (let from = 0; from + count <= lines; from++) {
        for (let to = 0; to + count <= lines; to++) {
          // A table refuses a move that would split it.
          if (from === to || edit({ op, sheet, from, count, to }) !== "applied") continue;
          const after = documentState(store);
          const move = `${count} from ${from} to ${to}`;

          controller.undo();
          const undone = documentState(store);
          const differs = undone.filter((line) => !before.includes(line));
          if (differs.length > 0 || undone.length !== before.length) {
            wrong.push(`undo of ${move}: ${differs[0]?.slice(0, 200)}`);
          }

          controller.redo();
          if (documentState(store).join() !== after.join()) wrong.push(`redo of ${move}`);
          controller.undo();
        }
      }
    }

    expect(wrong).toEqual([]);
    controller.destroy();
    store.dispose();
  });
});

test("a deletion that is too large to undo is given up with the steps before it, and says so", () => {
  const { store, controller, edit, text, refusals } = openDocument(3);
  const readers = Array.from({ length: ROWS * COLUMNS }, (_, index) => ({
    rowOffset: Math.floor(index / COLUMNS),
    colOffset: index % COLUMNS,
    value: { kind: "formula" as const, src: "=One!B1" },
  }));
  edit({ op: "setRange", range: area("b", 0, 0, ROWS - 1, COLUMNS - 1), cells: readers });
  edit(formula(at("a", 5, 5), "=1+1"));
  edit(deleteRows("a", 0));
  expect(refusals).toEqual([]);
  const after = documentState(store);

  controller.undo();
  expect(refusals).toHaveLength(1);
  expect(refusals[0]).toContain("the ones before it can no longer be undone");
  expect(documentState(store)).toEqual(after);

  // The formula lies on row 5 now; undoing the step that wrote it would clear row 6.
  expect(controller.canUndo).toBe(false);
  controller.undo();
  expect(text(at("a", 4, 5))).toBe("=1+1");

  controller.destroy();
  store.dispose();
});

/** Random numbers that a failing run's number brings back. */
function random_from(run: number) {
  let seed = Math.imul(run, 2_654_435_761) | 1;

  return (limit: number): number => {
    seed ^= seed << 13;
    seed ^= seed >>> 17;
    seed ^= seed << 5;

    return ((seed >>> 0) >>> 5) % limit;
  };
}

/** A block of up to 3 by 2 cells of `from` cut to a place on `to`. */
function cut_cells(random: (limit: number) => number, from: Sheet, to: Sheet): DocumentOp {
  const [height, width] = [1 + random(3), 1 + random(2)];
  const start = (sheet: Sheet) => ({
    row: random(Math.max(1, sheet.rowCount - height + 1)),
    col: random(Math.max(1, sheet.columns.length - width + 1)),
  });
  const { row, col } = start(from);

  return {
    op: "moveCells",
    range: area(from.id, row, col, row + height - 1, col + width - 1),
    to: { sheet: to.id, ...start(to) },
  };
}

const RUNS = Number(process.env.LINE_UNDO_RUNS ?? 60);

test("a note, merge, link and protected range set right after a row insert are there once", () => {
  const store = new SheetwriteStore(
    {
      activeSheet: "a",
      sheets: [{ id: "a", name: "One", rowCount: 20, columns: [column("x"), column("y")] }],
    },
    undefined,
    { protectionResolver: () => "allow" },
  );
  const put_at = (row: number): DocumentOp[] => [
    { op: "setNote", addr: at("a", row, 0), text: `note ${row}` },
    { op: "addMerge", sheet: "a", merge: { r0: row, c0: 0, r1: row, c1: 1 } },
    {
      op: "setHyperlink",
      sheet: "a",
      hyperlink: {
        id: `link ${row}`,
        ranges: [area("a", row, 1, row, 1)],
        target: { kind: "external", url: "https://example.com/" },
      },
    },
    {
      op: "setProtectedRange",
      sheet: "a",
      protectedRange: { id: `range ${row}`, ranges: [area("a", row, 1, row, 1)] },
    },
  ];
  const insert: DocumentOp = { op: "addRows", sheet: "a", at: 0, count: 1 };

  const patches = [...put_at(2), insert, insert, ...put_at(9)];
  expect(store.applyTransaction({ patches }).status).toBe("applied");

  const [sheet] = store.getWorkbook().sheets;
  expect(sheet!.notes!.map(({ addr, text }) => [addr.row, text])).toEqual([
    [4, "note 2"],
    [9, "note 9"],
  ]);
  expect(sheet!.merges!.map(({ r0 }) => r0)).toEqual([4, 9]);
  expect(sheet!.hyperlinks!.map(({ ranges }) => ranges[0]!.start.row)).toEqual([4, 9]);
  expect(sheet!.protectedRanges!.map(({ ranges }) => ranges[0]!.start.row)).toEqual([4, 9]);
});

test("cells deleted above a blank protected cell leave it in place, and undo needs no permission", () => {
  const store = new SheetwriteStore({
    activeSheet: "a",
    sheets: [
      {
        id: "a",
        name: "One",
        rowCount: 20,
        columns: ["a", "b", "c", "d", "e", "f"].map(column),
      },
    ],
  });
  const refusals: string[] = [];
  const controller = new DocumentController({
    store,
    readOnly: () => false,
    epoch: () => 0,
    materializeVirtualColumns: (patches) => patches,
    onMutationRejected: (issues) => refusals.push(...issues.map((issue) => issue.message)),
    onHistoryApplied: () => {},
  });
  const protected_range = { id: "p", ranges: [area("a", 15, 2, 15, 3)] };
  controller.commit(
    [
      { op: "setProtectedRange", sheet: "a", protectedRange: protected_range },
      formula(at("a", 10, 3), "=7"),
    ],
    "api",
  );
  const before = documentState(store);

  // D11 moves up to D6. Only a part of C16:D16 would move, so it stays.
  const range = area("a", 9, 3, 10, 5);
  controller.commit([{ op: "moveCells", range, to: at("a", 4, 3), shift: true }], "api");
  const after = documentState(store);
  expect(after).not.toEqual(before);
  expect(store.getWorkbook().sheets[0]!.protectedRanges).toEqual([protected_range]);

  controller.undo();
  expect(documentState(store)).toEqual(before);
  controller.redo();
  expect(documentState(store)).toEqual(after);
  expect(refusals).toEqual([]);
});

test("redone edits find the columns that a redone insert gave a table", () => {
  const column = (key: string): DocumentOp => ({
    op: "addColumns",
    sheet: "c",
    at: 1,
    columns: [{ key, header: key, width: 80 }],
  });
  const { store, controller, edit, text } = openDocument();
  expect(edit(...AROUND_THE_CELLS)).toBe("applied");
  const sales = () =>
    store
      .getWorkbook()
      .sheets.find(({ id }) => id === "c")!
      .tables!.find(({ id }) => id === "sales")!;
  const edits: (() => DocumentOp)[] = [
    () => column("n1"),
    () => column("n2"),
    () => formula(at("a", 0, 5), "=SUM(Sales[Column1])"),
    () => formula(at("a", 0, 4), "=SUM(Sales[Column2])"),
    () => ({
      op: "updateTable",
      sheet: "c",
      tableId: "sales",
      patch: {
        columns: sales().columns.map((own) =>
          own.name === "Column1" ? { ...own, name: "Price" } : own,
        ),
      },
    }),
  ];
  const states = [documentState(store)];
  for (const make of edits) {
    expect(edit(make())).toBe("applied");
    states.push(documentState(store));
  }
  expect(text(at("a", 0, 5))).toBe("=SUM(Sales[Price])");

  for (let round = 0; round < 2; round++) {
    for (const state of states.slice(0, -1).reverse()) {
      controller.undo();
      expect(documentState(store)).toEqual(state);
    }
    for (const state of states.slice(1)) {
      controller.redo();
      expect(documentState(store)).toEqual(state);
    }
  }

  controller.destroy();
  store.dispose();
});

test("random edits: undo gives the document before, redo the one after", () => {
  for (let run = 1; run <= RUNS; run++) {
    const random = random_from(run);
    const { store, controller, edit } = openDocument();
    expect(edit(...AROUND_THE_CELLS)).toBe("applied");
    const done: DocumentOp[] = [];

    for (let step = 0; step < 14; step++) {
      const { sheets } = store.getWorkbook();
      const sheet = sheets[random(sheets.length)]!;
      const [rows, columns] = [sheet.rowCount, sheet.columns.length];
      if (rows < 5 || columns < 3) break;

      const [row, col] = [random(rows), random(columns)];
      const other = sheets[random(sheets.length)]!;
      const prefix = random(3) === 0 ? `${other.name}!` : "";
      const corner = () => [random(rows), random(columns)] as const;
      const written = (at_row: number, at_col: number) =>
        `${String.fromCharCode(65 + at_col)}${1 + at_row}`;

      const [[r0, c0], [r1, c1]] = [corner(), corner()];
      const first = written(Math.min(r0, r1), Math.min(c0, c1));
      const last = written(Math.max(r0, r1), Math.max(c0, c1));
      const sources = [
        `=SUM(${prefix}${first}:${last})`,
        `=${prefix}${last}+1`,
        `=${prefix}${first}:${last}*2`,
        `=SEQUENCE(${1 + random(3)},${1 + random(2)})`,
        "=Rate*2+SUM(Block)",
        "=Total+SUM(Sales[Qty])",
      ];
      const operations: DocumentOp[] = [
        formula(at(sheet.id, row, col), sources[random(sources.length)]!),
        formula(at(sheet.id, row, col), sources[random(sources.length)]!),
        {
          op: "set",
          addr: at(sheet.id, row, col),
          value: { kind: "literal", value: random(9) },
          style: { font: { bold: true } },
        },
        deleteRows(sheet.id, row, 1 + random(Math.min(4, rows - row))),
        deleteColumns(sheet.id, col, 1 + random(Math.min(2, columns - col))),
        { op: "addRows", sheet: sheet.id, at: row, count: 1 + random(3) },
        { op: "addColumns", sheet: sheet.id, at: col, columns: [column(`n${run}_${step}`)] },
        cut_cells(random, sheet, other),
      ];
      const operation = operations[random(operations.length)]!;

      const before = documentState(store);
      if (edit(operation) !== "applied") continue;
      done.push(operation);

      // What a circular formula shows depends on earlier calculations.
      if (store.circularReferences().length > 0) break;

      const after = documentState(store);

      // Of two spills that want the same cells, the one calculated first gets
      // them, and an undo can calculate them in the other order.
      if ([...before, ...after].some((line) => line.endsWith(" #SPILL!"))) break;

      const name = `run ${run}: ${JSON.stringify(done)}`;

      controller.undo();
      expect(documentState(store), `undo, ${name}`).toEqual(before);

      controller.redo();
      expect(documentState(store), `redo, ${name}`).toEqual(after);
    }

    controller.destroy();
    store.dispose();
  }
}, 60_000);
