import { beforeAll, describe, expect, test } from "bun:test";

import { initSheetwrite, type SheetwriteStore } from "../src/index.js";
import type { Range } from "../src/types/coordinates.js";
import type { DocumentOp } from "../src/types/document.js";
import {
  area,
  AROUND_THE_CELLS,
  at,
  COLUMNS,
  documentState,
  formula,
  openDocument,
  ROWS,
} from "./full-document.js";

beforeAll(async () => {
  await initSheetwrite();
});

const LAST_ROW = ROWS - 1;
const LAST_COLUMN = COLUMNS - 1;

const PICTURE = `sha256-${"a".repeat(64)}`;

/** Items that end at the last row or column of sheet `a`, or lie there. */
const AT_THE_EDGE: readonly DocumentOp[] = [
  { op: "setNamedRange", namedRange: { name: "Column", range: area("a", 0, 2, LAST_ROW, 2) } },
  { op: "setNamedRange", namedRange: { name: "Row", range: area("a", 6, 0, 6, LAST_COLUMN) } },
  {
    op: "setNamedRange",
    namedRange: { name: "Corner", range: area("a", LAST_ROW, 1, LAST_ROW, 1) },
  },
  { op: "setNote", addr: at("a", LAST_ROW, 0), text: "last row" },
  { op: "setNote", addr: at("a", 7, LAST_COLUMN), text: "last column" },
  {
    op: "setValidationRule",
    sheet: "a",
    rule: {
      id: "edge",
      range: area("a", 0, 3, LAST_ROW, 3),
      condition: { kind: "custom", formula: "=D1>0" },
      policy: "warn",
    },
  },
  {
    op: "setHyperlink",
    sheet: "a",
    hyperlink: {
      id: "edge",
      ranges: [area("a", 11, 5, LAST_ROW, 5)],
      target: { kind: "internal", range: area("b", 0, 0, 0, 0) },
    },
  },
  {
    op: "setSheetMeta",
    sheet: "a",
    patch: {
      conditionalFormats: [
        {
          range: area("a", 0, 1, LAST_ROW, 1),
          when: { kind: "formula", source: "=B1>$B$9" },
          style: { font: { bold: true } },
        },
      ],
    },
  },
  formula(at("a", 1, 0), "=SUM(Column)"),
  {
    op: "setChart",
    sheet: "a",
    chart: {
      id: "chart",
      kind: "column",
      anchor: { row: LAST_ROW, col: LAST_COLUMN, offsetX: 0, offsetY: 0, width: 100, height: 100 },
      series: [
        { values: area("a", 0, 2, LAST_ROW, 2), categories: area("a", 0, 0, LAST_ROW, 0) },
        { values: area("a", 7, 0, 7, LAST_COLUMN) },
      ],
    },
  },
  {
    op: "addMedia",
    media: {
      id: PICTURE,
      type: "image/png",
      data: "iVBORw0KGgoAAAANSUhEUgAAAAQAAAACAAAAAAAAAAAA",
      width: 4,
      height: 2,
    },
  },
  {
    op: "setPicture",
    sheet: "a",
    picture: {
      id: "picture",
      media: PICTURE,
      anchor: {
        kind: "twoCell",
        from: { row: LAST_ROW - 2, col: LAST_COLUMN - 1, offsetX: 0, offsetY: 0 },
        to: { row: LAST_ROW, col: LAST_COLUMN, offsetX: 0, offsetY: 0 },
      },
    },
  },
];

/** Excel's Insert and Delete of cells, for each block of the sheet that can move. */
function shifts(down: boolean): DocumentOp[] {
  const [lines, across] = down ? [ROWS, COLUMNS] : [COLUMNS, ROWS];
  const place = (along: number, cross: number) =>
    down ? { row: along, col: cross } : { row: cross, col: along };
  const operations: DocumentOp[] = [];

  for (const [width, length] of [
    [1, 1],
    [3, 4],
  ] as const) {
    for (let cross = 0; cross + width <= across; cross++) {
      for (let from = 0; from + length <= lines; from++) {
        for (let to = 0; to + length <= lines; to++) {
          if (from === to) continue;
          operations.push({
            op: "moveCells",
            range: {
              sheet: "a",
              start: place(from, cross),
              end: place(from + length - 1, cross + width - 1),
            },
            to: { sheet: "a", ...place(to, cross) },
            shift: true,
          });
        }
      }
    }
  }

  return operations;
}

/** Cuts of one or six cells to places all over two sheets. */
function cuts(): DocumentOp[] {
  const operations: DocumentOp[] = [];
  for (const [rows, columns] of [
    [1, 1],
    [3, 2],
  ] as const) {
    for (let from = 0; from < ROWS * COLUMNS; from += 5) {
      for (let to = 0; to < ROWS * COLUMNS; to += 11) {
        for (const sheet of ["a", "b"]) {
          const [row, col] = [Math.floor(from / COLUMNS), from % COLUMNS];
          const target = at(sheet, Math.floor(to / COLUMNS), to % COLUMNS);
          const range = area("a", row, col, row + rows - 1, col + columns - 1);
          operations.push({ op: "moveCells", range, to: target });
        }
      }
    }
  }
  return operations;
}

describe.each([
  ["shifted down and up", shifts(true)],
  ["shifted right and left", shifts(false)],
  ["cut and pasted", cuts()],
])("cells %s", (_name, operations) => {
  test("leave a document that can be saved, and undo restores it", () => {
    const { store, controller, edit } = openDocument();
    expect(edit(...AROUND_THE_CELLS, ...AT_THE_EDGE)).toBe("applied");
    const before = documentState(store);
    const wrong: string[] = [];
    let applied = 0;

    for (const operation of operations) {
      const what = JSON.stringify(operation);
      try {
        if (edit(operation) !== "applied") {
          if (documentState(store).join() !== before.join())
            wrong.push(`refused, changed: ${what}`);
          continue;
        }

        applied++;
        documentState(store);
        controller.undo();
        const differs = documentState(store).filter((line) => !before.includes(line));
        if (differs.length > 0) wrong.push(`undo: ${what} ${differs[0]?.slice(0, 200)}`);
      } catch (error) {
        wrong.push(`${String(error).slice(0, 80)}: ${what}`);
      }
      if (wrong.length > 8) break;
    }

    expect(wrong).toEqual([]);
    expect(applied).toBeGreaterThan(100);
    controller.destroy();
    store.dispose();
  }, 30_000);
});

/** What Excel does to an item in column B when cells are inserted above it. */
describe("cells inserted above the sheet's last row", () => {
  const insert: DocumentOp = {
    op: "moveCells",
    range: area("a", 4, 1, LAST_ROW - 1, 1),
    to: at("a", 5, 1),
    shift: true,
  };
  const last = area("a", LAST_ROW, 1, LAST_ROW, 1);
  const ending = area("a", 8, 1, LAST_ROW, 1);
  const shortened = area("a", 9, 1, LAST_ROW, 1);

  const name = (range: Range): DocumentOp => ({
    op: "setNamedRange",
    namedRange: { name: "Edge", range },
  });
  const rule = (range: Range): DocumentOp => ({
    op: "setValidationRule",
    sheet: "a",
    rule: { id: "rule", range, condition: { kind: "custom", formula: "=TRUE" }, policy: "warn" },
  });
  const format = (range: Range): DocumentOp => ({
    op: "setSheetMeta",
    sheet: "a",
    patch: {
      conditionalFormats: [
        { range, when: { kind: "formula", source: "=TRUE" }, style: { font: { bold: true } } },
      ],
    },
  });
  const link = (range: Range): DocumentOp => ({
    op: "setHyperlink",
    sheet: "a",
    hyperlink: {
      id: "link",
      ranges: [range],
      target: { kind: "internal", range: area("b", 0, 0, 0, 0) },
    },
  });
  const merge = (first: number): DocumentOp => ({
    op: "addMerge",
    sheet: "a",
    merge: { r0: first, c0: 1, r1: LAST_ROW, c1: 1 },
  });

  const items = (store: SheetwriteStore) => {
    const { workbook, sheets } = store.exportSnapshot();
    return {
      name: workbook.namedRanges?.[0]?.range ?? workbook.namedRanges?.[0]?.formula,
      rule: sheets[0]?.validationRules?.[0]?.range,
      format: sheets[0]?.conditionalFormats?.[0]?.range,
      link: sheets[0]?.hyperlinks?.[0]?.ranges[0],
    };
  };

  test.each([
    ["a name on the last row reads #REF!", name(last), { name: "=#REF!" }],
    ["a name that ends there is cut", name(ending), { name: shortened }],
    ["a rule on the last row goes", rule(last), {}],
    ["a rule that ends there is cut", rule(ending), { rule: shortened }],
    ["a format on the last row goes", format(last), {}],
    ["a format that ends there is cut", format(ending), { format: shortened }],
    ["a link that ends there is cut", link(ending), { link: shortened }],
  ])("%s", (_name, item, expected) => {
    const { store, controller, edit } = openDocument();
    expect(edit(item)).toBe("applied");
    const before = documentState(store);

    expect(edit(insert)).toBe("applied");
    expect(items(store)).toEqual({
      name: undefined,
      rule: undefined,
      format: undefined,
      link: undefined,
      ...expected,
    });

    controller.undo();
    expect(documentState(store)).toEqual(before);
    controller.destroy();
    store.dispose();
  });

  test.each([
    ["a note on the last row", { op: "setNote", addr: at("a", LAST_ROW, 1), text: "note" }],
    ["a link on the last row", link(last)],
    ["a merged cell that ends there", merge(LAST_ROW - 1)],
  ] satisfies [string, DocumentOp][])("%s refuses it", (_name, item) => {
    const { store, controller, edit, refusals } = openDocument();
    expect(edit(item)).toBe("applied");
    const before = documentState(store);

    expect(edit(insert)).not.toBe("applied");
    expect(refusals).toHaveLength(1);
    expect(documentState(store)).toEqual(before);
    controller.destroy();
    store.dispose();
  });
});
