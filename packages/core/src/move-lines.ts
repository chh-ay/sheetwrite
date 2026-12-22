// Moving the selected rows or columns as one block, for the headers' move
// grip (move-grips.ts), the Move commands and their keys. Lines are named by
// position, a view row or a place among the shown columns, and the move goes to
// the sheet's own lines, so hidden lines never move along unseen.

import type { GeometryLayoutController } from "./geometry-layout-controller.js";
import type { SelectionModel } from "./selection.js";
import type { DocumentOp, Sheet } from "./types/document.js";
import type { ApplyTransactionResult } from "./types/transaction.js";

export type LineAxis = "rows" | "columns";

/** Selected lines side by side, from position `first` to `last`. */
export interface LineBlock {
  readonly axis: LineAxis;
  readonly first: number;
  readonly last: number;
}

export interface MoveLinesHost {
  readonly geometry: GeometryLayoutController;
  selection(): SelectionModel;
  sheet(): Sheet;
  commit(patches: DocumentOp[]): ApplyTransactionResult;
  /** Tell the user why nothing moved. */
  notify(message: string): void;
  /** Show the selection after a move, with the line at `position` in view. */
  moved(axis: LineAxis, position: number): void;
}

/** How many lines `axis` shows. */
export function lineCount(geometry: GeometryLayoutController, axis: LineAxis): number {
  return axis === "rows" ? geometry.rowCount : geometry.columnIndices.length;
}

/** The sheet's row or column shown at `position`. */
function sheet_line(geometry: GeometryLayoutController, axis: LineAxis, position: number): number {
  return axis === "rows"
    ? geometry.toDataRow(position)
    : (geometry.columnIndices[position] ?? position);
}

/** Whether no hidden line lies inside `block`. */
function is_adjacent({ geometry }: MoveLinesHost, { axis, first, last }: LineBlock): boolean {
  return sheet_line(geometry, axis, last) - sheet_line(geometry, axis, first) === last - first;
}

function is_sorted_view(sheet: Sheet): boolean {
  return (sheet.sortKeys?.length ?? 0) > 0;
}

/** The selected rectangle's lines along `axis`; null without a selection or with several. */
function selected_block(host: MoveLinesHost, axis: LineAxis): LineBlock | null {
  const rect = host.selection().onlyRect;
  if (rect === null) return null;
  if (axis === "rows") return { axis, first: rect.r0, last: rect.r1 };

  const columns = host.geometry.columnIndices;
  const first = columns.indexOf(rect.c0);
  const last = columns.indexOf(rect.c1);
  return first === -1 || last === -1 ? null : { axis, first, last };
}

/**
 * The whole rows or whole columns selected, when the grip can drag them: one
 * block that leaves room to move, with no hidden line inside, in a view that
 * shows the sheet's own order.
 */
export function draggableBlock(host: MoveLinesHost): LineBlock | null {
  const { geometry } = host;
  const rect = host.selection().onlyRect;
  if (rect === null || is_sorted_view(host.sheet())) return null;

  const is_rows = rect.c0 <= geometry.firstColumn() && rect.c1 >= geometry.lastColumn();
  const is_columns = rect.r0 === 0 && rect.r1 >= geometry.rowCount - 1;
  if (is_rows === is_columns) return null;

  const block = selected_block(host, is_rows ? "rows" : "columns");
  return block !== null && is_adjacent(host, block) ? block : null;
}

/**
 * Move `block` to the gap before position `gap`, where the line count stands
 * for the end, as one undo step, and keep it selected. It lands right beside
 * the line shown next to it, on the side away from any hidden lines there.
 * A gap at the block's own place changes nothing.
 */
export function moveBlock(host: MoveLinesHost, block: LineBlock, gap: number): boolean {
  const { geometry } = host;
  const { axis, first, last } = block;
  if (gap >= first && gap <= last + 1) return false;
  if (gap < 0 || gap > lineCount(geometry, axis)) return false;

  const count = last - first + 1;
  const from = sheet_line(geometry, axis, first);
  const to =
    gap < first ? sheet_line(geometry, axis, gap) : sheet_line(geometry, axis, gap - 1) + 1 - count;

  const outcome = host.commit([
    { op: axis === "rows" ? "moveRows" : "moveColumns", sheet: host.sheet().id, from, count, to },
  ]);
  if (outcome.status === "rejected") {
    report_refusal(host, axis, outcome.issues);
    return false;
  }
  if (outcome.status !== "applied") return false;

  if (axis === "rows") {
    const landed = geometry.toViewRow(to);
    if (landed !== null) host.selection().shift(landed - first, 0);
  } else {
    host.selection().shift(0, to - from);
  }
  host.moved(axis, gap < first ? gap : gap - 1);
  return true;
}

/** Move the selected rows or columns past the shown line before (-1) or after (1) them. */
export function moveSelected(host: MoveLinesHost, axis: LineAxis, step: 1 | -1): void {
  const block = selected_block(host, axis);
  if (block === null) {
    if (host.selection().focusCell !== null) {
      host.notify(`To move ${axis}, select one block of them.`);
    }
    return;
  }

  if (is_sorted_view(host.sheet())) {
    host.notify(`Clear the view's sort to move ${axis}.`);
    return;
  }
  if (!is_adjacent(host, block)) {
    host.notify(`Unhide the ${axis} inside the selection to move it.`);
    return;
  }

  moveBlock(host, block, step === 1 ? block.last + 2 : block.first - 1);
}

function report_refusal(
  host: MoveLinesHost,
  axis: LineAxis,
  issues: Extract<ApplyTransactionResult, { status: "rejected" }>["issues"],
): void {
  // The grid already says when cells are still loading.
  const issue = issues.find(({ kind }) => kind !== "incomplete-data");
  if (issue === undefined) return;
  host.notify(issue.kind === "protection" ? `Protected ${axis} can't be moved.` : issue.message);
}
