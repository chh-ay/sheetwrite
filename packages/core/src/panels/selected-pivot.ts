// The worksheet pivot under the active cell. The ribbon asks at every
// selection change, so the answer comes from the engine's output rectangles
// and reads no cells.

import { type PlacedPivot, placedPivotAt } from "../pivot-ui.js";
import { selectionCell } from "../selection.js";
import type { Grid } from "../types/grid.js";

/** The worksheet pivot whose placed output holds the active cell, or null. */
export function selectedPivot(grid: Grid): PlacedPivot | null {
  const cell = selectionCell(grid.getSelection());
  return cell === null ? null : placedPivotAt(grid, cell);
}
