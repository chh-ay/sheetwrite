// The server puts an edit that is still on its way after everyone's edits that arrive meanwhile, but
// this document has it already. Here others' operations become what they still change.

import {
  type AxisResize,
  axisResize,
  isAutomaticResize,
  isResizeOperation,
  type ResizeOperation,
} from "./axis-resize.js";
import type { SheetId } from "./types/coordinates.js";
import type { DocumentOp, SpillHolder } from "./types/document.js";

interface Edit {
  readonly operations: readonly DocumentOp[];
}

const mark_key = (sheet: SheetId, { row, col }: SpillHolder): string => `${row}:${col}:${sheet}`;

function marked_cells(pending: readonly DocumentOp[]): ReadonlySet<string> {
  const marked = new Set<string>();
  for (const operation of pending) {
    if (operation.op !== "setSpillHolders") continue;
    for (const cell of operation.cells) marked.add(mark_key(operation.sheet, cell));
  }

  return marked;
}

function axis_key(operation: ResizeOperation): string {
  const { sheet, axis } = axisResize(operation);
  return `${axis} ${sheet}`;
}

/** The rows or columns of a sheet after `operation`. */
function length_after(length: number, operation: ResizeOperation): number {
  const { at, delta } = axisResize(operation);
  if (!isAutomaticResize(operation)) return length + delta;
  if (delta > 0) return Math.max(length, at + delta);

  // Rows that others have added to stay.
  return length === at - delta ? at : length;
}

/** The length of the sheet that `operation` was made for; `undefined` when it doesn't say. */
function length_before(operation: ResizeOperation): number | undefined {
  const { at, delta } = axisResize(operation);
  return operation.atEnd ? Math.max(at, at - delta) : undefined;
}

/** What brings a sheet from `length` to `target` rows or columns, in the place of `operation`. */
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

/** What others' edits still change here, given the `pending` edits that come later on the server. */
export class PendingEdits {
  /**
   * How many rows or columns the server has, for the sheets that a pending edit resizes. Until
   * someone else resizes one too, the first of those edits says it.
   */
  private readonly server_lengths = new Map<string, number>();

  constructor(
    private readonly pending: () => readonly Edit[],
    /** The rows or columns that a sheet has here. */
    private readonly length: (sheet: SheetId, axis: AxisResize["axis"]) => number | undefined,
  ) {}

  /** Call it when this document is as on the server, before `pending` are applied to it again. */
  restart(pending: readonly Edit[]): void {
    this.server_lengths.clear();
    for (const operation of pending.flatMap((edit) => edit.operations)) {
      if (!isResizeOperation(operation)) continue;
      const { sheet, axis } = axisResize(operation);
      const length = this.length(sheet, axis);
      if (length !== undefined) this.server_lengths.set(axis_key(operation), length);
    }
  }

  /** The server has `operations`, the first of the pending edits, which isn't pending any more. */
  acknowledge(operations: readonly DocumentOp[]): void {
    if (this.server_lengths.size === 0) return;

    for (const operation of operations) {
      if (!isResizeOperation(operation)) continue;
      const key = axis_key(operation);
      const length = this.server_lengths.get(key);
      if (length !== undefined) this.server_lengths.set(key, length_after(length, operation));
    }

    const left = new Set(this.resizes().map(axis_key));
    for (const key of this.server_lengths.keys()) {
      if (!left.has(key)) this.server_lengths.delete(key);
    }
  }

  /**
   * Someone else's `operations` as this document needs them. A mark of a spill that a pending edit
   * sets too is left out, and a sheet gets the length that it has on the server once the pending
   * edits are there.
   */
  before(operations: readonly DocumentOp[]): readonly DocumentOp[] {
    const pending = this.pending().flatMap((edit) => edit.operations);
    const marked = marked_cells(pending);
    const resizes = pending.filter(isResizeOperation);
    if (marked.size === 0 && resizes.length === 0) return operations;

    const lengths = new Map<string, number>();

    return operations.flatMap((operation): readonly DocumentOp[] => {
      if (operation.op === "setSpillHolders") {
        const { sheet, cells } = operation;
        const left = cells.filter((cell) => !marked.has(mark_key(sheet, cell)));
        return left.length > 0 ? [{ ...operation, cells: left }] : [];
      }

      if (!isResizeOperation(operation)) return [operation];

      const { sheet, axis } = axisResize(operation);
      const key = axis_key(operation);
      const own = resizes.filter((resize) => axis_key(resize) === key);
      const here = lengths.get(key) ?? this.length(sheet, axis);
      const on_server = this.server_lengths.get(key) ?? (own[0] && length_before(own[0]));
      if (own.length === 0 || here === undefined || on_server === undefined) return [operation];

      const then = length_after(on_server, operation);
      this.server_lengths.set(key, then);
      if (!isAutomaticResize(operation)) return [operation];

      const target = own.reduce(length_after, then);
      lengths.set(key, target);
      return resized(operation, here, target);
    });
  }

  private resizes(): ResizeOperation[] {
    return this.pending()
      .flatMap((edit) => edit.operations)
      .filter(isResizeOperation);
  }
}

/** Whether the grid left out an operation other than room that the document has already. */
export function leftOut(applied: readonly DocumentOp[], replay: readonly DocumentOp[]): boolean {
  const needed = replay.filter((operation) => !isAutomaticResize(operation)).length;
  return applied.filter((operation) => !isAutomaticResize(operation)).length !== needed;
}
