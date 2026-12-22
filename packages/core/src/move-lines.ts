// Moving the selected rows or columns as one block, for the headers' move
// grip (move-grips.ts), the Move commands and their keys. Lines are named by
// position, a view row or a place among the shown columns, and the move goes to
// the sheet's own lines, so hidden lines never move along unseen.

import type { GeometryLayoutController } from "./geometry-layout-controller.js";
import type { SelectionModel } from "./selection.js";
import { deleteRemap, insertRemap, moveRemap, remapSpan } from "./store/ranges.js";
import type { SheetId } from "./types/coordinates.js";
import type { DocumentOp, Sheet } from "./types/document.js";
import type { ApplyTransactionResult } from "./types/transaction.js";

export type LineAxis = "rows" | "columns";

/** Selected lines side by side, from position `first` to `last`. */
export interface LineBlock {
  readonly axis: LineAxis;
  readonly first: number;
  readonly last: number;
}

/** The sheet's own rows or columns that a drag holds, whatever others do to the sheet meanwhile. */
export interface HeldLines {
  readonly sheet: SheetId;
  readonly axis: LineAxis;
  readonly from: number;
  readonly count: number;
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

/** The sheet's lines behind `block`. */
export function holdLines(host: MoveLinesHost, { axis, first, last }: LineBlock): HeldLines {
  const from = sheet_line(host.geometry, axis, first);
  return { sheet: host.sheet().id, axis, from, count: last - first + 1 };
}

/** Where the held lines are after `patches`; null once they are gone, apart or sorted. */
export function followLines(held: HeldLines, patches: readonly DocumentOp[]): HeldLines | null {
  let { from, count } = held;
  for (const patch of patches) {
    const remap = line_remap(held, from, count, patch);
    if (remap === undefined) continue;

    const span = remap && remapSpan(from, from + count - 1, remap.at);
    if (!span) return null;

    const kept = span[1] - span[0] + 1;
    if (remap.removes ? kept > count : kept !== count) return null;
    from = span[0];
    count = kept;
  }
  return { ...held, from, count };
}

interface LineRemap {
  readonly at: (index: number) => number | null;
  readonly removes: boolean;
}

/** How `patch` renumbers the held axis; undefined when it doesn't, null when it scatters the held lines. */
function line_remap(
  { sheet, axis }: HeldLines,
  from: number,
  count: number,
  patch: DocumentOp,
): LineRemap | null | undefined {
  if (patch.op === "permuteRows") {
    const { range } = patch;
    if (range.sheet !== sheet || axis === "columns") return undefined;
    const top = Math.min(range.start.row, range.end.row);
    const bottom = Math.max(range.start.row, range.end.row);
    return top < from + count && bottom >= from ? null : undefined;
  }
  if (!("sheet" in patch) || patch.sheet !== sheet) return undefined;

  const is_rows = axis === "rows";
  switch (patch.op) {
    case "removeSheet":
      return null;
    case "addRows":
      return is_rows ? { at: insertRemap(patch.at, patch.count), removes: false } : undefined;
    case "addColumns":
      return is_rows
        ? undefined
        : { at: insertRemap(patch.at, patch.columns.length), removes: false };
    case "removeRows":
    case "removeColumns":
      return is_rows === (patch.op === "removeRows")
        ? { at: deleteRemap(patch.at, patch.count), removes: true }
        : undefined;
    case "moveRows":
    case "moveColumns":
      return is_rows === (patch.op === "moveRows")
        ? { at: moveRemap(patch.from, patch.count, patch.to), removes: false }
        : undefined;
    default:
      return undefined;
  }
}

/** The held lines as they show now; null when some are hidden or the view shows another order or sheet. */
export function shownBlock(
  host: MoveLinesHost,
  { sheet, axis, from, count }: HeldLines,
): LineBlock | null {
  if (host.sheet().id !== sheet || is_sorted_view(host.sheet())) return null;

  const position = (line: number): number =>
    axis === "rows"
      ? (host.geometry.toViewRow(line) ?? -1)
      : host.geometry.columnIndices.indexOf(line);
  const first = position(from);
  const last = position(from + count - 1);
  return first !== -1 && last - first === count - 1 ? { axis, first, last } : null;
}

/** Whether the block holds only part of a merged cell, which no move may cut. */
export function cutsMergedCell(host: MoveLinesHost, block: LineBlock): boolean {
  const { from, count } = holdLines(host, block);
  const last = from + count - 1;
  const cuts = (start: number, end: number): boolean =>
    start <= last && end >= from && (start < from || end > last);

  const merges = host.sheet().merges ?? [];
  return merges.some(({ r0, r1, c0, c1 }) => (block.axis === "rows" ? cuts(r0, r1) : cuts(c0, c1)));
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
  if (cutsMergedCell(host, block)) {
    host.notify("We can't do that to a merged cell.");
    return false;
  }

  const count = last - first + 1;
  const from = sheet_line(geometry, axis, first);
  const to =
    gap < first ? sheet_line(geometry, axis, gap) : sheet_line(geometry, axis, gap - 1) + 1 - count;

  const selected = selected_block(host, axis);
  const is_selected = selected?.first === first && selected.last === last;
  const outcome = host.commit([
    { op: axis === "rows" ? "moveRows" : "moveColumns", sheet: host.sheet().id, from, count, to },
  ]);
  if (outcome.status === "rejected") {
    report_refusal(host, axis, outcome.issues);
    return false;
  }
  if (outcome.status !== "applied") return false;

  if (is_selected) {
    const rows = axis === "rows" ? (geometry.toViewRow(to) ?? first) - first : 0;
    host.selection().shift(rows, axis === "rows" ? 0 : to - from);
  } else {
    select_lines(host, { sheet: host.sheet().id, axis, from: to, count });
  }
  host.moved(axis, gap < first ? gap : gap - 1);
  return true;
}

/** Select the moved lines whole, when someone else's edit left the selection on other ones. */
function select_lines(host: MoveLinesHost, held: HeldLines): void {
  const block = shownBlock(host, held);
  if (block === null) return;

  const selection = host.selection();
  if (block.axis === "rows") {
    selection.selectRow(block.first);
    selection.extendTo(block.last, host.geometry.firstColumn());
  } else {
    selection.selectColumn(held.from);
    selection.extendTo(0, held.from + held.count - 1);
  }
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
