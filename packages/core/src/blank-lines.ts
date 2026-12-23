// Operations that add blank rows and columns to a sheet.

import { colToA1 } from "./a1.js";
import type { Column } from "./types/cell.js";
import type { DocumentOp, Sheet } from "./types/document.js";

/** Width of synthesized workbook and presentation-padding columns, in CSS pixels. */
export const DEFAULT_COL_WIDTH = 100;

/** Adds `count` rows at `at`. After the last row the sheet only grows, so no formula changes. */
export function addBlankRows(
  sheet: Pick<Sheet, "id" | "rowCount">,
  at: number,
  count: number,
): Extract<DocumentOp, { op: "addRows" }> {
  return { op: "addRows", sheet: sheet.id, at, count, atEnd: at === sheet.rowCount };
}

/** The operation that gives a sheet the `rows` that an edit needs, more than it has. */
export function growToRows(
  sheet: Pick<Sheet, "id" | "rowCount">,
  rows: number,
): Extract<DocumentOp, { op: "addRows" }> {
  return { ...addBlankRows(sheet, sheet.rowCount, rows - sheet.rowCount), automatic: true };
}

/** {@link growToRows} for columns. */
export function growToColumns(
  sheet: Pick<Sheet, "id" | "columns">,
  columns: number,
): Extract<DocumentOp, { op: "addColumns" }> {
  const { length } = sheet.columns;
  return { ...addBlankColumns(sheet, length, columns - length), automatic: true };
}

/** {@link addBlankRows} for columns, each with a key that the sheet does not use. */
export function addBlankColumns(
  sheet: Pick<Sheet, "id" | "columns">,
  at: number,
  count: number,
): Extract<DocumentOp, { op: "addColumns" }> {
  const used = new Set(sheet.columns.map((column) => column.key));
  const columns: Column[] = [];

  for (let col = at; col < at + count; col++) {
    const base = `col_${col}`;
    let key = base;
    let suffix = 1;
    while (used.has(key)) key = `${base}_${suffix++}`;

    used.add(key);
    columns.push({ key, header: colToA1(col), width: DEFAULT_COL_WIDTH, type: "general" });
  }

  return { op: "addColumns", sheet: sheet.id, at, columns, atEnd: at === sheet.columns.length };
}
