// Strips of one column or one row, for reads of canonical data rows.

import type { SheetId } from "./types/coordinates.js";

/** One column over an inclusive band of canonical data rows. */
export interface ColumnSpan {
  readonly sheet: SheetId;
  readonly col: number;
  readonly startRow: number;
  readonly endRow: number;
}

/** One canonical data row over an inclusive band of columns. */
export interface RowSpan {
  readonly sheet: SheetId;
  readonly row: number;
  readonly startCol: number;
  readonly endCol: number;
}
