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
import { alertDialog, confirmDialog } from "../dialog.js";
import { dialogHostOf } from "../grid-dialogs.js";
import { pivotFitHostOf } from "../pivot-fit.js";
import { storeEngine } from "../store/engine-registry.js";
import { rangesIntersect } from "../store/ranges.js";
import type { Range } from "../types/coordinates.js";
import type { Grid } from "../types/grid.js";
import { autofitPivot } from "./pivot-update.js";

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
 * the step. Does nothing when the output placed, on a dashboard, or without
 * the grid's dialog and undo hosts.
 */
export async function confirmPivotPlacement(
  grid: Grid,
  pivotId: string,
  join: object | null,
): Promise<void> {
  const engine = storeEngine(grid.store);
  const host = dialogHostOf(grid);
  const history = pivotFitHostOf(grid);
  if (engine === null || host === undefined || history === undefined) return;
  const sheet = grid.store
    .getWorkbook()
    .sheets.find((candidate) => candidate.pivots?.some((pivot) => pivot.id === pivotId));
  const pivot = sheet?.pivots?.find((candidate) => candidate.id === pivotId);
  if (sheet === undefined || pivot === undefined || isDashboard(sheet)) return;
  if (!engine.pivotBlocked(sheet.id, pivotId)) return;
  const range = engine.pivotAttempt(sheet.id, pivotId);
  if (range === null) return;

  const covered = engine
    .pivotOutputs(sheet.id)
    .some((output) => output.id !== pivotId && rangesIntersect(output.range, range));
  if (covered) {
    await alertDialog(host, { title: PROMPT_TITLE, message: PIVOT_OVERLAP_MESSAGE });
    if (join !== null) history.revertLast(join);
    return;
  }
  const replace = await confirmDialog(host, {
    title: PROMPT_TITLE,
    message: `There's already data in ${absolute_reference(sheet.name, range)}. Do you want to replace it?`,
  }).result;
  if (!replace) {
    if (join !== null) history.revertLast(join);
    return;
  }
  history.commitJoined([{ op: "clearRange", range, contents: true }], join);
  autofitPivot(grid, sheet.id, pivot, true);
}
