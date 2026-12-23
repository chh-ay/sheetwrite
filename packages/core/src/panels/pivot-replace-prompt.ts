// Excel's prompt when a PivotTable change would place its output over cells
// that hold data: "There's already data in Sheet1!$A$3:$C$20. Do you want to
// replace it?". The change has already committed and the engine shows the
// blocked output as #SPILL!. Replace clears the cells in the change's undo
// step, so the output places and one undo restores both. Cancel reverts the
// change and leaves nothing to redo, as Excel's does. An output that would
// cover another pivot's is refused, as Excel refuses it. Only UI changes
// prompt (panels/pivot-update.ts); hosts and API callers keep #SPILL!.
// Loaded on demand, the first time an output is blocked.

import { colToA1 } from "../a1.js";
import { isDashboard } from "../dashboard.js";
import { dialogCodeOf, dialogHostOf, gridAlert } from "../grid-dialogs.js";
import type { StepNumber } from "../history.js";
import { pivotFitHostOf } from "../pivot-fit.js";
import { storeEngine } from "../store/engine-registry.js";
import { rangesIntersect } from "../store/ranges.js";
import type { Range } from "../types/coordinates.js";
import type { DocumentOp } from "../types/document.js";
import type { Grid } from "../types/grid.js";

/** Excel's refusal of an output that would cover another PivotTable. */
const PIVOT_OVERLAP_MESSAGE = "A PivotTable report cannot overlap another PivotTable report.";

/** Excel's names the message box by the application; ours names the feature. */
const PROMPT_TITLE = "PivotTable";

/** `Sheet1!$A$3:$C$20`, as Excel names the cells in its prompt. */
function absolute_reference(sheet_name: string, range: Range): string {
  const cell = (row: number, col: number): string => `$${colToA1(col)}$${row + 1}`;
  const name = /^[A-Za-z_][A-Za-z0-9_.]*$/.test(sheet_name)
    ? sheet_name
    : `'${sheet_name.replaceAll("'", "''")}'`;
  return `${name}!${cell(range.start.row, range.start.col)}:${cell(range.end.row, range.end.col)}`;
}

/**
 * Call right after a UI change to pivot `pivotId`, with `join`, the token of
 * the undo step that change committed (null when it committed none). When
 * the pivot's output is blocked, ask the user as Excel does: Replace clears
 * the blocking cells into that step (or a step of their own), Cancel reverts
 * the step. Resolves `true` once the cells are replaced, for the caller to
 * fit the columns; `false` when the output placed already, on a dashboard,
 * without the grid's dialog and undo hosts, or when the change is refused
 * or cancelled.
 */
export async function confirmPivotPlacement(
  grid: Grid,
  pivotId: string,
  join: StepNumber | null,
): Promise<boolean> {
  const engine = storeEngine(grid.store);
  const host = dialogHostOf(grid);
  const code = dialogCodeOf(grid);
  const history = pivotFitHostOf(grid);
  if (engine === null || !host || !code || history === undefined) return false;
  const sheet = grid.store
    .getWorkbook()
    .sheets.find((candidate) => candidate.pivots?.some((pivot) => pivot.id === pivotId));
  if (sheet === undefined || isDashboard(sheet)) return false;
  if (!engine.pivotBlocked(sheet.id, pivotId)) return false;
  const range = engine.pivotAttempt(sheet.id, pivotId);
  if (range === null) return false;

  const covered = engine
    .pivotOutputs(sheet.id)
    .some((output) => output.id !== pivotId && rangesIntersect(output.range, range));
  if (covered) {
    if (join !== null) history.revertLast(join);
    gridAlert(grid, PROMPT_TITLE, PIVOT_OVERLAP_MESSAGE);
    return false;
  }
  // The grid's load of the dialog code keeps it in one chunk in every bundler.
  const { confirmDialog: confirm_dialog } = await code.dialogs();
  const replace = await confirm_dialog(host, {
    title: PROMPT_TITLE,
    message: `There's already data in ${absolute_reference(sheet.name, range)}. Do you want to replace it?`,
  }).result;
  if (!replace) {
    if (join !== null) history.revertLast(join);
    return false;
  }
  return history.commitJoined(blocking_ranges(range), join).status === "applied";
}

/**
 * The cells of `range` to clear so the output places: all but its first
 * cell, the anchor, where the blocked pivot shows #SPILL! and which it owns.
 */
function blocking_ranges(range: Range): DocumentOp[] {
  const { sheet, start, end } = range;
  const clears: DocumentOp[] = [];
  if (end.col > start.col) {
    clears.push({
      op: "clearRange",
      range: {
        sheet,
        start: { row: start.row, col: start.col + 1 },
        end: { row: start.row, col: end.col },
      },
      contents: true,
    });
  }
  if (end.row > start.row) {
    clears.push({
      op: "clearRange",
      range: { sheet, start: { row: start.row + 1, col: start.col }, end },
      contents: true,
    });
  }
  return clears;
}
