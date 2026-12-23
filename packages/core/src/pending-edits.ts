// The server puts an edit that is still on its way after everyone's edits that arrive meanwhile, but
// this document has it already. Here others' operations become what they still change.

import {
  type AxisResize,
  axisResize,
  isAutomaticResize,
  type ResizeOperation,
} from "./axis-resize.js";
import type { SheetId } from "./types/coordinates.js";
import type { DocumentOp, SpillHolder } from "./types/document.js";

type SheetLength = (sheet: SheetId, axis: AxisResize["axis"]) => number | undefined;

const mark_key = (sheet: SheetId, { row, col }: SpillHolder): string => `${row}:${col}:${sheet}`;

function marked_cells(pending: readonly DocumentOp[]): ReadonlySet<string> {
  const marked = new Set<string>();
  for (const operation of pending) {
    if (operation.op !== "setSpillHolders") continue;
    for (const cell of operation.cells) marked.add(mark_key(operation.sheet, cell));
  }

  return marked;
}

/** The last rows or columns that an operation adds or takes away: from `at` to `end`. */
interface EndResize extends Pick<AxisResize, "sheet" | "axis"> {
  readonly adds: boolean;
  readonly at: number;
  readonly end: number;
}

function end_resize(operation: DocumentOp): EndResize | null {
  if (!isAutomaticResize(operation)) return null;

  const { sheet, axis, at, delta } = axisResize(operation);
  return { sheet, axis, at, end: at + Math.abs(delta), adds: delta > 0 };
}

/** An insert says how long the sheet is at least; a delete does nothing once others made it longer. */
function length_after(length: number, { adds, at, end }: EndResize): number {
  if (adds) return Math.max(length, end);
  return length === end ? at : length;
}

/** `operation` as it brings a sheet from `length` to `target` rows or columns. */
function resized(operation: ResizeOperation, length: number, target: number): DocumentOp[] {
  if (target === length) return [];

  const { sheet } = operation;
  const room = { atEnd: true, automatic: true };
  const by_row = operation.op === "addRows" || operation.op === "removeRows";
  if (target < length) {
    const count = length - target;
    return [{ op: by_row ? "removeRows" : "removeColumns", sheet, at: target, count, ...room }];
  }

  if (operation.op === "addColumns") {
    const columns = operation.columns.slice(length - operation.at);
    return [{ op: "addColumns", sheet, at: length, columns, ...room }];
  }

  return [{ op: "addRows", sheet, at: length, count: target - length, ...room }];
}

/**
 * Someone else's `operations` as this document needs them, which already shows the `pending` edits
 * that come later on the server. A mark of a spill that a pending edit sets too is left out, and a
 * sheet gets the length that it has on the server once the pending edits are there.
 *
 * @param length - The rows or columns that a sheet has here.
 */
export function beforePendingEdits(
  operations: readonly DocumentOp[],
  pending: readonly { readonly operations: readonly DocumentOp[] }[],
  length: SheetLength,
): readonly DocumentOp[] {
  if (pending.length === 0) return operations;

  const later = pending.flatMap((edit) => edit.operations);
  const marked = marked_cells(later);
  const resizes = later.map(end_resize).filter((resize) => resize !== null);
  if (marked.size === 0 && resizes.length === 0) return operations;

  const lengths = new Map<string, number>();

  return operations.flatMap((operation) => {
    if (operation.op === "setSpillHolders") {
      const { sheet, cells } = operation;
      const left = cells.filter((cell) => !marked.has(mark_key(sheet, cell)));
      return left.length > 0 ? [{ ...operation, cells: left }] : [];
    }

    const change = end_resize(operation);
    if (!change || !isAutomaticResize(operation)) return [operation];

    const { sheet, axis, adds, at, end } = change;
    const own = resizes.filter((resize) => resize.sheet === sheet && resize.axis === axis);
    const key = `${axis} ${sheet}`;
    const here = lengths.get(key) ?? length(sheet, axis);
    if (own.length === 0 || here === undefined) return [operation];

    const with_pending = (before: number): number => own.reduce(length_after, before);
    const target = adds
      ? Math.max(here, with_pending(end))
      : with_pending(end) === here
        ? with_pending(at)
        : here;
    lengths.set(key, target);
    return resized(operation, here, target);
  });
}
