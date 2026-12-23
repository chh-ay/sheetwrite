// What reading a pivot takes from the cells of the file, which the engine holds: the values the pivot
// shows, and the headers and values of its source.

import type { CellScalar, CellValue, PivotDefinition } from "@sheetwrite/core";
import type { XlsxValue } from "@sheetwrite/core/codec";

import type { CellRect } from "./cell-reference.js";

/** Most rendered cells kept as one pivot's saved output; core's output bound. */
export const MAX_SAVED_OUTPUT_CELLS = 1_000_000;

/** The cells of one sheet, which the engine holds while the file is read. */
export interface PivotSheetCells {
  /** The values in `area`, in no fixed order; formulas aren't among them. */
  valuesIn(area: CellRect): readonly XlsxValue[];
  hasFormulaIn(area: CellRect): boolean;
  clear(area: CellRect): void;
}

/**
 * The literal values the producing application rendered in `body`, row-major,
 * as `savedOutput`. Undefined when the body holds no value (a one-cell
 * location that only names the anchor) or more cells than a pivot may hold.
 */
export function renderedOutput(
  sheetCells: PivotSheetCells,
  body: CellRect,
): PivotDefinition["savedOutput"] | undefined {
  const rows = body.r1 - body.r0 + 1;
  const cols = body.c1 - body.c0 + 1;
  if (rows * cols > MAX_SAVED_OUTPUT_CELLS) return undefined;

  let cells: CellScalar[] | undefined;
  for (const { row, col, value } of sheetCells.valuesIn(body)) {
    if (typeof value === "object") continue;
    cells ??= Array.from({ length: rows * cols }, (): CellScalar => null);
    cells[(row - body.r0) * cols + col - body.c0] = value;
  }
  return cells ? { rows, cols, cells } : undefined;
}

/**
 * Remove the cells that hold `pivot`'s saved output: the values the writer
 * wrote for a pivot it kept in metadata. A cell another application changed
 * stays, as user data that blocks the pivot.
 */
export function dropSavedOutput(sheetCells: PivotSheetCells, pivot: PivotDefinition): void {
  const saved = pivot.savedOutput;
  if (!saved || saved.rows === 0 || saved.cols === 0) return;
  const { row: r0, col: c0 } = pivot.anchor;
  const area = { r0, c0, r1: r0 + saved.rows - 1, c1: c0 + saved.cols - 1 };
  for (const { row, col, value } of sheetCells.valuesIn(area)) {
    if (value !== saved.cells[(row - r0) * saved.cols + col - c0]) continue;
    sheetCells.clear({ r0: row, c0: col, r1: row, c1: col });
  }
}

/** The source of a pivot, and what is noted of its cells. */
interface PivotSource {
  readonly source: {
    readonly headerRow: number | undefined;
    readonly firstRow: number;
    readonly lastRow: number;
    readonly firstCol: number;
  };
  readonly headers: (CellValue | undefined)[];
  readonly fields: readonly { noteCell(value: CellValue): void }[];
}

/** Notes the header and the data cells of each field of the source. */
export function readPivotSource(
  { source, headers, fields }: PivotSource,
  cells: PivotSheetCells,
): void {
  const first = source.headerRow ?? source.firstRow;
  if (source.lastRow < first) return;
  for (const [field, stats] of fields.entries()) {
    const col = source.firstCol + field;
    const column = { r0: first, c0: col, r1: source.lastRow, c1: col };
    const note = (row: number, value: CellValue): void => {
      if (row === source.headerRow) headers[field] = value;
      else stats.noteCell(value);
    };

    const held = new Set<number>();
    for (const { row, value } of cells.valuesIn(column)) {
      held.add(row);
      const is_error = typeof value === "object";
      note(row, is_error ? { kind: "error", error: value.error } : { kind: "literal", value });
    }
    if (!cells.hasFormulaIn(column)) continue;
    for (let row = first; row <= source.lastRow; row += 1) {
      const is_formula = !held.has(row) && cells.hasFormulaIn({ ...column, r0: row, r1: row });
      if (is_formula) note(row, { kind: "formula", src: "" });
    }
  }
}
