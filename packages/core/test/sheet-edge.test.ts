import { beforeAll, describe, expect, test } from "bun:test";

import { initSheetwrite } from "../src/index.js";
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
      range: area("a", 11, 5, LAST_ROW, 5),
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
          style: { bold: true },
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

  for (let cross = 0; cross < across; cross++) {
    for (const width of [1, 3]) {
      if (cross + width > across) continue;
      for (let from = 0; from < lines; from++) {
        for (let to = 0; to < lines; to++) {
          for (const length of [1, 4]) {
            if (from === to || Math.max(from, to) + length > lines) continue;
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
  });
});
