import { beforeAll, expect, test } from "bun:test";

import { DocumentController } from "../src/document-controller.js";
import { initSheetwrite, SheetwriteStore } from "../src/index.js";
import { encodeRowOrder } from "../src/row-order.js";
import type { DocumentOp } from "../src/types/document.js";

beforeAll(async () => {
  await initSheetwrite();
});

const [ROWS, COLUMNS] = [8, 4];

function open_document() {
  const store = new SheetwriteStore({
    activeSheet: "a",
    sheets: [
      {
        id: "a",
        name: "Data",
        rowCount: ROWS,
        columns: Array.from({ length: COLUMNS }, (_, index) => ({
          key: `c${index}`,
          header: `c${index}`,
          width: 80,
          type: "general" as const,
        })),
      },
    ],
  });
  const messages: string[] = [];
  const controller = new DocumentController({
    store,
    readOnly: () => false,
    epoch: () => 0,
    materializeVirtualColumns: (patches) => patches,
    onMutationRejected: (issues) => messages.push(...issues.map(({ message }) => message)),
    onHistoryApplied: () => {},
  });

  return {
    messages,
    controller,
    commit: (operation: DocumentOp) =>
      expect(controller.commit([operation], "api").status).toBe("applied"),
    cells: () =>
      Array.from({ length: ROWS }, (_, row) =>
        Array.from(
          { length: COLUMNS },
          (_cell, col) => store.getCell({ sheet: "a", row, col }).resolved,
        ),
      ),
  };
}

const formula = (row: number, col: number, src: string): DocumentOp => ({
  op: "set",
  addr: { sheet: "a", row, col },
  value: { kind: "formula", src },
});
const value = (row: number, col: number, entered: number): DocumentOp => ({
  op: "set",
  addr: { sheet: "a", row, col },
  value: { kind: "literal", value: entered },
});

test("undo of a sort works when the sort freed the way for an array", () => {
  const { controller, commit, cells, messages } = open_document();
  commit(formula(2, 3, "=SEQUENCE(3)"));
  commit(value(3, 3, 1));
  const before = cells();

  // The value that was in the way goes to the last row.
  commit({
    op: "permuteRows",
    range: { sheet: "a", start: { row: 1, col: 0 }, end: { row: 7, col: 3 } },
    encoding: "u32le-base64-v1",
    order: encodeRowOrder(Uint32Array.of(0, 1, 3, 4, 5, 6, 2)),
  });
  const sorted = cells();
  expect(sorted.map((row) => row[3]).slice(2, 5)).toEqual([1, 2, 3]);

  controller.undo();
  expect(messages).toEqual([]);
  expect(cells()).toEqual(before);
  controller.redo();
  expect(cells()).toEqual(sorted);
});

test("redo of a sort works when someone else's array lies across it by then", () => {
  const { controller, commit, cells, messages } = open_document();
  commit(value(4, 2, 7));
  commit({
    op: "permuteRows",
    range: { sheet: "a", start: { row: 4, col: 2 }, end: { row: 5, col: 2 } },
    encoding: "u32le-base64-v1",
    order: encodeRowOrder(Uint32Array.of(1, 0)),
  });

  controller.undo();
  const array = formula(5, 1, "=SEQUENCE(2,2)");
  expect(controller.applyRemoteOperations([array]).status).toBe("applied");
  const with_array = cells();
  expect(with_array[5]).toEqual([null, 1, 2, null]);

  controller.redo();
  expect(messages).toEqual([]);
  // The value lies in the way of the array now.
  expect(cells()[5]?.[2]).toBe(7);

  controller.undo();
  expect(cells()).toEqual(with_array);
});

test("undo of a new name takes back the array that a formula showed with it", () => {
  const { controller, commit, cells } = open_document();
  commit(formula(0, 1, "=Pick"));
  const before = cells();
  commit({
    op: "setNamedRange",
    namedRange: {
      name: "Pick",
      range: { sheet: "a", start: { row: 4, col: 0 }, end: { row: 6, col: 1 } },
    },
  });
  const named = cells();

  controller.undo();
  expect(cells()).toEqual(before);
  controller.redo();
  expect(cells()).toEqual(named);
});
