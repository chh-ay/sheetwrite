// The rows and columns that a sheet needs for what its pivot tables and formulas put on it.

import { growToColumns, growToRows } from "./blank-lines.js";
import { isDashboard } from "./dashboard.js";
import { EXCEL_COLUMNS, EXCEL_ROWS } from "./defined-name.js";
import type { StoreDataEngine } from "./store/data-engine.js";
import type { SheetId } from "./types/coordinates.js";
import type { DocumentOp, Sheet } from "./types/document.js";

/**
 * What gives each sheet of `sheets` room for the pivots that `applied` set and for its spills, up to
 * Excel's sheet limits. A dashboard has no cells, so it doesn't grow.
 */
export function roomForOutputs(
  engine: Pick<StoreDataEngine, "pivotExtent" | "sheetsWithoutRoom">,
  sheets: readonly Sheet[],
  applied: readonly DocumentOp[],
): DocumentOp[] {
  const with_pivots = new Set<SheetId>();
  for (const patch of applied) if (patch.op === "setPivot") with_pivots.add(patch.sheet);

  const needed = [
    ...Array.from(with_pivots, (sheet) => ({ sheet, ...engine.pivotExtent(sheet) })),
    ...engine.sheetsWithoutRoom(),
  ];
  if (needed.length === 0) return [];

  return sheets.flatMap((stored): DocumentOp[] => {
    if (isDashboard(stored)) return [];

    const sizes = needed.filter(({ sheet }) => sheet === stored.id);
    const rows = Math.min(EXCEL_ROWS, Math.max(0, ...sizes.map((size) => size.rows)));
    const columns = Math.min(EXCEL_COLUMNS, Math.max(0, ...sizes.map((size) => size.cols)));

    return [
      ...(rows > stored.rowCount ? [growToRows(stored, rows)] : []),
      ...(columns > stored.columns.length ? [growToColumns(stored, columns)] : []),
    ];
  });
}
