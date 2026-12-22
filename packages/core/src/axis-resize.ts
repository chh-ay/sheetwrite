// Row and column inserts and deletes, and how two of them that were made at the
// same time move past each other.

import type { SheetId } from "./types/coordinates.js";
import type { DocumentOp } from "./types/document.js";

/** A row or column insert (`delta > 0`) or delete (`delta < 0`) at `at`, in data space. */
export interface AxisResize {
  readonly sheet: SheetId;
  readonly axis: "row" | "col";
  readonly at: number;
  readonly delta: number;
}

export type ResizeOperation = Extract<
  DocumentOp,
  { op: "addRows" | "removeRows" | "addColumns" | "removeColumns" }
>;

export function isResizeOperation(operation: DocumentOp): operation is ResizeOperation {
  return (
    operation.op === "addRows" ||
    operation.op === "removeRows" ||
    operation.op === "addColumns" ||
    operation.op === "removeColumns"
  );
}

export function axisResize(operation: ResizeOperation): AxisResize {
  const { sheet, at } = operation;
  switch (operation.op) {
    case "addRows":
      return { sheet, axis: "row", at, delta: operation.count };
    case "removeRows":
      return { sheet, axis: "row", at, delta: -operation.count };
    case "addColumns":
      return { sheet, axis: "col", at, delta: operation.columns.length };
    case "removeColumns":
      return { sheet, axis: "col", at, delta: -operation.count };
  }
}

/** `operation` with the place and the number of lines of `resize`, which has its direction. */
function resized_operation(operation: ResizeOperation, resize: AxisResize): ResizeOperation {
  // An insert past other edits keeps all its columns, so only its place changes.
  return operation.op === "addColumns"
    ? { ...operation, at: resize.at }
    : { ...operation, at: resize.at, count: Math.abs(resize.delta) };
}

/** Where an insert or a delete puts a row or column; null when it deletes it. */
export function indexAfterResize(at: number, delta: number): (index: number) => number | null {
  if (delta >= 0) return (index) => (index >= at ? index + delta : index);
  const count = -delta;
  return (index) => (index < at ? index : index < at + count ? null : index - count);
}

/** Edits that apply one after the other. */
export type ResizeSequence = readonly AxisResize[];

/** One row or column operation of ours moved past the edits of a peer. */
export interface ResizeCrossing {
  readonly own: AxisResize;
  /** Both apply to the sheet before our operation. */
  readonly theirs: ResizeSequence;
  readonly ours_after: ResizeSequence;
  readonly theirs_after: ResizeSequence;
}

export function crossResize(operation: ResizeOperation, theirs: ResizeSequence): ResizeCrossing {
  const own = axisResize(operation);
  const [ours_after, theirs_after] = resizes_past_each_other([own], theirs);
  return { own, theirs, ours_after, theirs_after };
}

export function movedOperations(
  operation: ResizeOperation,
  { ours_after }: ResizeCrossing,
): ResizeOperation[] {
  return ours_after.map((resize) => resized_operation(operation, resize));
}

/**
 * `reverse`, the operation that takes back the crossed one, as the exact
 * opposite of the crossed one where that is now. Worked out anew it could
 * differ: rows of ours that the peer deleted are unknown on the sheet without
 * them.
 */
export function movedReverse(
  reverse: ResizeOperation,
  { own, theirs, ours_after }: ResizeCrossing,
): ResizeOperation[] {
  const opposite = ours_after.map((resize) => ({ ...resize, delta: -resize.delta })).reverse();
  if (reverse.op !== "addColumns") {
    return opposite.map((resize) => resized_operation(reverse, resize));
  }

  const kept = reverse.columns.filter((_column, offset) => survives(own, offset, theirs));
  let end = kept.length;
  return opposite.map((resize) => {
    const columns = kept.slice(end - resize.delta, end);
    end -= resize.delta;
    return { ...reverse, at: resize.at, columns };
  });
}

/** Whether line `offset` of `own` is still there after `edits`. */
function survives(own: AxisResize, offset: number, edits: ResizeSequence): boolean {
  let index: number | null = own.at + offset;
  for (const edit of edits) {
    if (index === null) return false;
    if (edit.sheet === own.sheet && edit.axis === own.axis) {
      index = indexAfterResize(edit.at, edit.delta)(index);
    }
  }
  return index !== null;
}

/**
 * `ours` and `theirs` were made on the same sheet state. Returns `ours` as it
 * applies after `theirs`, and `theirs` as it applies after `ours`; both orders
 * end in the same sheet. Lines of ours that were inserted at the same place as
 * theirs come first. A delete never takes a line the other side inserted, so
 * it splits around one.
 */
function resizes_past_each_other(
  ours: ResizeSequence,
  theirs: ResizeSequence,
): [ours: ResizeSequence, theirs: ResizeSequence] {
  const [our_first, ...our_rest] = ours;
  const [their_first, ...their_rest] = theirs;
  if (!our_first || !their_first) return [ours, theirs];

  if (our_rest.length > 0) {
    const [first, theirs_between] = resizes_past_each_other([our_first], theirs);
    const [rest, theirs_after] = resizes_past_each_other(our_rest, theirs_between);
    return [[...first, ...rest], theirs_after];
  }
  if (their_rest.length > 0) {
    const [ours_between, first] = resizes_past_each_other(ours, [their_first]);
    const [ours_after, rest] = resizes_past_each_other(ours_between, their_rest);
    return [ours_after, [...first, ...rest]];
  }
  return [resize_after(our_first, their_first, true), resize_after(their_first, our_first, false)];
}

/** `edit` as it applies after `other`; `leads` decides between two inserts at one place. */
function resize_after(edit: AxisResize, other: AxisResize, leads: boolean): ResizeSequence {
  if (edit.sheet !== other.sheet || edit.axis !== other.axis) return [edit];

  const { at, delta } = edit;
  if (delta > 0) {
    if (other.delta > 0) {
      const moves = other.at < at || (other.at === at && !leads);
      return [moves ? { ...edit, at: at + other.delta } : edit];
    }
    return [{ ...edit, at: at - lines_before(at, other) }];
  }

  const end = at - delta;
  if (other.delta > 0) {
    if (other.at <= at) return [{ ...edit, at: at + other.delta }];
    if (other.at >= end) return [edit];
    return [
      { ...edit, delta: at - other.at },
      { ...edit, at: at + other.delta, delta: other.at - end },
    ];
  }

  const first = at - lines_before(at, other);
  const count = end - lines_before(end, other) - first;
  return count > 0 ? [{ ...edit, at: first, delta: -count }] : [];
}

/** How many of the lines that `deletion` takes lie before `index`. */
function lines_before(index: number, deletion: AxisResize): number {
  return Math.max(0, Math.min(index, deletion.at - deletion.delta) - deletion.at);
}

/**
 * `operations` with each one that is `atEnd` placed at the end its sheet has by
 * then. A stored step can lie elsewhere, because a peer has added rows since.
 * `length` gives a sheet's rows or columns before the operations; `undefined`
 * for a sheet that they add.
 */
export function placedAtEnds(
  operations: DocumentOp[],
  length: (sheet: SheetId, axis: AxisResize["axis"]) => number | undefined,
): DocumentOp[] {
  if (!operations.some((operation) => isResizeOperation(operation) && operation.atEnd)) {
    return operations;
  }

  const lengths = new Map<string, number>();

  return operations.map((operation) => {
    if (!isResizeOperation(operation)) return operation;

    const { sheet, axis, delta } = axisResize(operation);
    const key = `${axis} ${sheet}`;
    const before = lengths.get(key) ?? length(sheet, axis);
    if (before === undefined) return operation;

    lengths.set(key, before + delta);

    return operation.atEnd ? { ...operation, at: Math.min(before, before + delta) } : operation;
  });
}
