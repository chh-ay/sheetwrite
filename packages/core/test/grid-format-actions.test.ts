import { afterEach, beforeAll, beforeEach, expect, it } from "bun:test";

import { GridImpl, initSheetwrite } from "../src/grid.js";
import { SheetwriteStore } from "../src/store.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { ColumnCellStyle, Workbook } from "../src/types.js";
import { mountHost } from "./fixtures.js";

let restore: () => void;
const grids: GridImpl[] = [];
beforeAll(async () => {
  await initSheetwrite();
});
beforeEach(() => {
  restore = installCanvasTestStubs();
});
afterEach(() => {
  for (const grid of grids.splice(0)) grid.destroy();
  document.body.replaceChildren();
  restore();
});

function setup(column_style?: ColumnCellStyle) {
  const workbook: Workbook = {
    activeSheet: "s1",
    sheets: [
      {
        id: "s1",
        name: "Sheet",
        rowCount: 5,
        columns: Array.from({ length: 3 }, (_, col) => ({
          key: `c${col}`,
          header: `C${col}`,
          width: 100,
          cellStyle: column_style,
          numberFormat: "0.00",
        })),
      },
    ],
  };
  const store = new SheetwriteStore(workbook, {
    rowCount: 5,
    columns: {
      c0: [1, 2, null, null, null],
      c1: [3, 4, null, null, null],
      c2: [null, null, null, null, null],
    },
  });
  const grid = new GridImpl(mountHost(), { workbook }, store);
  grids.push(grid);
  const select = (row: number, col: number, end_row = row, end_col = col) =>
    grid.setSelection({
      kind: "range",
      range: { sheet: "s1", start: { row, col }, end: { row: end_row, col: end_col } },
    });
  const cell = (row: number, col: number) => store.getCell({ sheet: "s1", row, col });
  return { grid, store, select, cell };
}

it("keeps other border sides and undoes a whole edge preset once", () => {
  const { grid, select, cell } = setup();
  const left = { style: "thin", color: "#ff0000" } as const;
  grid.styleRange(
    { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 1, col: 1 } },
    { borders: { left } },
  );
  select(0, 0, 1, 1);
  grid.actions.setBorders("outside");
  expect(cell(0, 1).style?.borders).toMatchObject({
    left,
    top: { style: "thin" },
    right: { style: "thin" },
  });
  expect(cell(1, 0).style?.borders).toMatchObject({ bottom: { style: "thin" } });
  grid.undo();
  expect(cell(0, 1).style?.borders).toEqual({ left });
  expect(cell(1, 0).style?.borders).toEqual({ left });
});

it("merges and centers in one undo step", () => {
  const { grid, store, select, cell } = setup();
  select(0, 0, 0, 1);
  grid.actions.mergeAndCenter();
  expect(cell(0, 0).style?.alignment?.horizontal).toBe("center");
  expect(cell(0, 1).resolved).toBeNull();
  expect(store.getWorkbook().sheets[0]?.merges).toHaveLength(1);
  grid.undo();
  expect(cell(0, 0).style?.alignment?.horizontal).toBeUndefined();
  expect(cell(0, 1).resolved).toBe(3);
  expect(store.getWorkbook().sheets[0]?.merges ?? []).toHaveLength(0);
});

it("clears contents and styles together and restores both once", () => {
  const { grid, select, cell } = setup();
  grid.styleRange(
    { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 1, col: 1 } },
    { font: { bold: true } },
  );
  select(0, 0, 1, 1);
  grid.actions.clearAll();
  expect(cell(0, 0).resolved).toBeNull();
  expect(cell(1, 1).style?.font?.bold).toBeUndefined();
  grid.undo();
  expect(cell(0, 0).resolved).toBe(1);
  expect(cell(1, 1).style?.font?.bold).toBe(true);
});

it("AutoSum prefers adjacent numbers above, falls back left, and otherwise does nothing", () => {
  const { grid, store, select, cell } = setup();
  select(2, 0);
  grid.actions.autoSum();
  expect(store.getFormula({ sheet: "s1", row: 2, col: 0 })).toBe("=SUM(A1:A2)");
  expect(cell(2, 0).resolved).toBe(3);
  expect(grid.getSelection()).toMatchObject({ kind: "cell", addr: { row: 2, col: 0 } });
  select(0, 2);
  grid.actions.autoSum();
  expect(store.getFormula({ sheet: "s1", row: 0, col: 2 })).toBe("=SUM(A1:B1)");
  select(4, 2);
  grid.actions.autoSum();
  expect(cell(4, 2).resolved).toBeNull();
  grid.undo();
  expect(store.getFormula({ sheet: "s1", row: 0, col: 2 })).toBeNull();
});

it("steps the focus font and number format over the selection and restores column format", () => {
  const { grid, select, cell } = setup({ font: { size: 12 } });
  grid.styleRange(
    { sheet: "s1", start: { row: 1, col: 1 }, end: { row: 1, col: 1 } },
    { numberFormat: { code: "0.0000" }, font: { size: 15 } },
  );
  // B2 is the active cell, as when the user selects from B2 back to A1.
  select(1, 1, 0, 0);
  grid.actions.stepFontSize(1);
  expect(cell(0, 0).style?.font?.size).toBe(16);
  expect(cell(1, 1).style?.font?.size).toBe(16);
  grid.actions.stepDecimals(1);
  expect(cell(0, 0).style?.numberFormat).toEqual({ code: "0.00000" });
  expect(cell(1, 1).style?.numberFormat).toEqual({ code: "0.00000" });
  grid.actions.setNumberFormat(null);
  expect(cell(0, 0).style?.numberFormat).toEqual({ code: "0.00" });
  grid.actions.stepDecimals(-1);
  expect(cell(1, 1).style?.numberFormat).toEqual({ code: "0.0" });
  grid.actions.setNumberFormat("General");
  grid.actions.stepDecimals(-1);
  expect(cell(1, 1).style?.numberFormat).toEqual({ code: "General" });
});

// Excel's Increase Indent, Decrease Indent and Orientation (Home › Alignment):
// https://support.microsoft.com/en-us/office/align-or-rotate-text-in-a-cell-8b9d6b3a-1a2f-4ab5-9e61-81e3fd4bbe39
it("steps the indent as Excel does, making centered text Left (Indent), and turns text", () => {
  const { grid, select, cell } = setup();
  grid.styleRange(
    { sheet: "s1", start: { row: 1, col: 0 }, end: { row: 1, col: 0 } },
    { alignment: { horizontal: "right" } },
  );
  select(0, 0);
  grid.actions.setAlign("center");
  grid.actions.stepIndent(1);
  expect(cell(0, 0).style).toMatchObject({ alignment: { horizontal: "left", indent: 1 } });
  grid.actions.stepIndent(-1);
  expect(cell(0, 0).style).toMatchObject({ alignment: { horizontal: "left" } });
  expect(cell(0, 0).style?.alignment?.indent).toBeUndefined();
  // Nothing below level 0.
  grid.actions.stepIndent(-1);
  expect(cell(0, 0).style?.alignment?.indent).toBeUndefined();
  // Right (Indent) keeps its edge.
  select(1, 0);
  grid.actions.stepIndent(1);
  expect(cell(1, 0).style).toMatchObject({ alignment: { horizontal: "right", indent: 1 } });

  grid.actions.setTextRotation({ degrees: 45 });
  expect(cell(1, 0).style?.alignment?.rotation).toEqual({ degrees: 45 });
  grid.actions.setTextRotation(null);
  expect(cell(1, 0).style?.alignment?.rotation).toBeUndefined();
});
