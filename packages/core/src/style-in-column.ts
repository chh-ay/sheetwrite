// A cell shows its own style over its column's, unless it takes nothing from the column.

import type { CellStyle, Column } from "./types/cell.js";

type StyledColumn = Pick<Column, "cellStyle">;

/** What of the column shows in a cell with the style `own`, where that leaves something out. */
export function columnStyleUnder(
  column: StyledColumn | undefined,
  own: CellStyle | undefined,
): CellStyle | undefined {
  return own?.ignoresColumn ? undefined : column?.cellStyle;
}

export function styleInColumn(column: StyledColumn | undefined, own: CellStyle): CellStyle {
  const under = columnStyleUnder(column, own);
  return under === undefined ? own : { ...under, ...own };
}

/** The cell's `align`, without the merged style that {@link styleInColumn} builds. */
export function alignInColumn(
  column: StyledColumn | undefined,
  own: CellStyle | undefined,
): CellStyle["align"] {
  return own?.align ?? columnStyleUnder(column, own)?.align;
}

/** A cell's effective number format: its own, then its column's. */
export function cellNumberFormat(
  own: CellStyle | undefined,
  column: Column | undefined,
): string | undefined {
  return own?.numberFormat ?? columnStyleUnder(column, own)?.numberFormat ?? column?.numberFormat;
}
