// What Excel does when a PivotTable updates: a change made through the UI,
// or a Refresh. With "Preserve cell formatting on update" off, the cell
// formatting of the cells the output covered is cleared in the same undo
// step; with "Autofit column widths on update" on, the output's columns then
// fit the output, in that undo step too (see pivot-fit.ts). A source edit
// recomputes the pivot live and does neither, as Excel does nothing until
// the pivot refreshes; that also keeps every collaborator from writing the
// same widths.

import { isDashboard } from "../dashboard.js";
import { pivotFitHostOf } from "../pivot-fit.js";
import { withoutSavedOutput } from "../pivot.js";
import type { Range, SheetId } from "../types/coordinates.js";
import type { DocumentOp } from "../types/document.js";
import type { Grid } from "../types/grid.js";
import type { PivotDefinition } from "../types/pivot.js";
import type { ApplyTransactionResult } from "../types/transaction.js";

/**
 * The cells pivot `id` covers now, or null when it shows no output. A
 * dashboard draws its pivots and writes no cells, so its pivots cover none.
 */
export function pivotOutputRange(grid: Grid, sheet: SheetId, id: string): Range | null {
  const owner = grid.store.getWorkbook().sheets.find((candidate) => candidate.id === sheet);
  if (isDashboard(owner)) return null;
  const result = grid.getPivotResult(sheet, id);
  if (result === null || (result.status !== "ok" && result.status !== "saved")) return null;
  const { anchor } = result;
  return {
    sheet,
    start: { row: anchor.row, col: anchor.col },
    end: {
      row: anchor.row + Math.max(1, result.rows) - 1,
      col: anchor.col + Math.max(1, result.cols) - 1,
    },
  };
}

/** The patches that clear the formatting `pivot`'s output carries, unless it preserves it. */
function cleared_formats(grid: Grid, sheet: SheetId, pivot: PivotDefinition): DocumentOp[] {
  if (pivot.preserveFormatting !== false) return [];
  const range = pivotOutputRange(grid, sheet, pivot.id);
  return range === null ? [] : [{ op: "clearRange", range, style: true }];
}

/**
 * Fit the columns of `pivot`'s output to it, when it autofits and its sheet
 * is in view. With `joinLast`, the widths join the undo step the commit just
 * before made, which must be this action's.
 */
export function autofitPivot(
  grid: Grid,
  sheet: SheetId,
  pivot: PivotDefinition,
  joinLast: boolean,
): void {
  const host = pivotFitHostOf(grid);
  const join = joinLast ? (host?.joinToken() ?? null) : null;
  if (host === undefined || pivot.autofitColumns === false || grid.getActiveSheet() !== sheet) {
    return;
  }
  const range = pivotOutputRange(grid, sheet, pivot.id);
  if (range !== null) host.fitColumns(range, join);
}

/**
 * Commit `next`, the changed definition of a pivot on `sheet`, as one undo
 * step, with Excel's update options. Returns the commit's result.
 */
export function updatePivot(
  grid: Grid,
  sheet: SheetId,
  next: PivotDefinition,
): ApplyTransactionResult {
  // The formats leave with the old layout; the new output starts plain.
  const clears = cleared_formats(grid, sheet, next);
  const pivot = withoutSavedOutput(structuredClone(next));
  const result =
    clears.length === 0
      ? grid.setPivot(pivot, sheet)
      : grid.applyTransaction({ patches: [...clears, { op: "setPivot", sheet, pivot }] });
  if (result.status === "applied") autofitPivot(grid, sheet, pivot, true);
  return result;
}

/**
 * Excel's Refresh of pivot `id` on `sheet`. Its output is always current,
 * so a refresh applies only the update options, as one undo step.
 */
export function refreshPivot(grid: Grid, sheet: SheetId, pivot: PivotDefinition): void {
  const clears = cleared_formats(grid, sheet, pivot);
  const cleared =
    clears.length > 0 && grid.applyTransaction({ patches: clears }).status === "applied";
  autofitPivot(grid, sheet, pivot, cleared);
}

/** Refresh every worksheet pivot in the workbook, as Refresh All does. */
export function refreshAllPivots(grid: Grid): void {
  for (const sheet of grid.store.getWorkbook().sheets) {
    for (const pivot of sheet.pivots ?? []) refreshPivot(grid, sheet.id, pivot);
  }
}
