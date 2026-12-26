import { columnsThatFit, rowsThatFit } from "@sheetwrite/core/codec";

import type { XlsxCodecContext } from "./resources.js";

/** Rows and columns from A1. */
export interface SheetRoom {
  readonly rows: number;
  readonly columns: number;
}

export function roomFor(one: SheetRoom, other: SheetRoom): SheetRoom {
  return {
    rows: Math.max(one.rows, other.rows),
    columns: Math.max(one.columns, other.columns),
  };
}

/**
 * `room` with as much of `wanted` as a sheet can have. A sheet of all Excel's rows has fewer
 * columns than Excel's. Programs name the last row or column for a size or a format alone, and
 * a file must not be refused for lines without content.
 */
export function roomWithin(
  room: SheetRoom,
  wanted: SheetRoom,
  { limits }: XlsxCodecContext,
): SheetRoom {
  const { rows, columns } = roomFor(room, wanted);
  const fitting_columns = Math.max(room.columns, Math.min(columns, columnsThatFit(rows)));
  const fitting_rows = Math.min(rows, rowsThatFit(fitting_columns, limits));
  return { rows: Math.max(room.rows, fitting_rows), columns: fitting_columns };
}
