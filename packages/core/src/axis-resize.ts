// Row and column inserts, deletes and moves, and how an insert or delete moves
// past another edit that was made at the same time.

import { isAtomicBatch, markAtomicBatch } from "./atomic-batch.js";
import { addBlankColumns } from "./blank-lines.js";
import type { SheetId } from "./types/coordinates.js";
import type { DocumentOp, Sheet } from "./types/document.js";
import type { Transaction } from "./types/transaction.js";

/** A row or column insert (`delta > 0`) or delete (`delta < 0`) at `at`, in data space. */
export interface AxisResize {
  readonly sheet: SheetId;
  readonly axis: "row" | "col";
  readonly at: number;
  readonly delta: number;
}

/** A move of rows or columns: two neighbouring blocks change places, `first` lines from `at` and the `second` after them. */
export interface AxisSwap {
  readonly sheet: SheetId;
  readonly axis: AxisResize["axis"];
  readonly at: number;
  readonly first: number;
  readonly second: number;
  /** The block that was moved: ranges follow it, and close up where it was. */
  readonly moved: "first" | "second";
}

export type AxisChange = AxisResize | AxisSwap;

export const isSwap = (change: AxisChange): change is AxisSwap => "first" in change;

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

type AutomaticResize = ResizeOperation & { readonly automatic: true };

/** Whether an operation gives a sheet the room that an edit needs, or takes it away again. */
export function isAutomaticResize(operation: DocumentOp): operation is AutomaticResize {
  return isResizeOperation(operation) && operation.atEnd === true && operation.automatic === true;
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

type AxisMoveOperation = Extract<DocumentOp, { op: "moveRows" | "moveColumns" }>;

/** The swap that brings `count` lines from `from` to `to`. */
function swap_to(
  { sheet, axis }: Pick<AxisSwap, "sheet" | "axis">,
  from: number,
  count: number,
  to: number,
): AxisSwap {
  return from < to
    ? { sheet, axis, at: from, first: count, second: to - from, moved: "first" }
    : { sheet, axis, at: to, first: from - to, second: count, moved: "second" };
}

function axis_swap({ op, sheet, from, count, to }: AxisMoveOperation): AxisSwap {
  return swap_to({ sheet, axis: op === "moveRows" ? "row" : "col" }, from, count, to);
}

/** What `operation` does to the rows or columns of a sheet; null when it leaves them. */
export function axisChange(operation: DocumentOp): AxisChange | null {
  if (isResizeOperation(operation)) return axisResize(operation);
  if (operation.op !== "moveRows" && operation.op !== "moveColumns") return null;

  return operation.from === operation.to ? null : axis_swap(operation);
}

/** `operation` with the place and the number of lines of `resize`, which has its direction. */
function resized_operation(operation: ResizeOperation, resize: AxisResize): ResizeOperation {
  // An insert past other edits keeps all its columns, so only its place changes.
  return operation.op === "addColumns"
    ? { ...operation, at: resize.at }
    : { ...operation, at: resize.at, count: Math.abs(resize.delta) };
}

/** Where an insert or a delete puts a row or column; null when it deletes it. */
function index_after_resize(at: number, delta: number): (index: number) => number | null {
  if (delta >= 0) return (index) => (index >= at ? index + delta : index);
  const count = -delta;
  return (index) => (index < at ? index : index < at + count ? null : index - count);
}

/** Where `change` puts a row or column; null when it deletes it. */
export function indexAfterChange(change: AxisChange): (index: number) => number | null {
  if (!isSwap(change)) return index_after_resize(change.at, change.delta);

  const { at, first, second } = change;
  const middle = at + first;
  const end = middle + second;
  return (index) => {
    if (index < at || index >= end) return index;
    return index < middle ? index + second : index - first;
  };
}

/** Edits that apply one after the other. */
type ResizeSequence = readonly AxisResize[];
export type ChangeSequence = readonly AxisChange[];

export type LineOperation = ResizeOperation | AxisMoveOperation;

/** Whether `operation` inserts, deletes or moves rows or columns; a move to its own place does nothing. */
export function isLineOperation(operation: DocumentOp): operation is LineOperation {
  return axisChange(operation) !== null;
}

/** One row or column operation of ours moved past the edits of a peer. */
export interface LineCrossing {
  readonly own: AxisChange;
  /** Both apply to the sheet before our operation. */
  readonly theirs: ChangeSequence;
  readonly ours_after: ChangeSequence;
  readonly theirs_after: ChangeSequence;
}

/** Null when both moved the same lines, so that neither move has an exact place after the other. */
export function crossLines(operation: LineOperation, theirs: ChangeSequence): LineCrossing | null {
  const own = axisChange(operation);
  if (!own) return null;

  const passed = edits_past_each_other([own], theirs);
  return passed && { own, theirs, ours_after: passed.ours, theirs_after: passed.theirs };
}

function move_operation(op: AxisMoveOperation["op"], swap: AxisSwap): AxisMoveOperation {
  const { sheet, at, first, second } = swap;

  return swap.moved === "first"
    ? { op, sheet, from: at, count: first, to: at + second }
    : { op, sheet, from: at + first, count: second, to: at };
}

/** `operation` with the lines of `change`; both insert, both delete, or both move. */
function placed_operation(operation: LineOperation, change: AxisChange): LineOperation {
  if (isSwap(change)) {
    return move_operation(change.axis === "row" ? "moveRows" : "moveColumns", change);
  }

  return isResizeOperation(operation) ? resized_operation(operation, change) : operation;
}

export function movedOperations(
  operation: LineOperation,
  { ours_after }: LineCrossing,
): LineOperation[] {
  return ours_after.map((change) => placed_operation(operation, change));
}

/** The edit that takes `change` back. */
function opposite_of(change: AxisChange): AxisChange {
  if (!isSwap(change)) return { ...change, delta: -change.delta };

  const { first, second, moved } = change;
  return { ...change, first: second, second: first, moved: moved === "first" ? "second" : "first" };
}

/**
 * `reverse`, the operation that takes back the crossed one, as the exact
 * opposite of the crossed one where that is now. Worked out anew it could
 * differ: rows of ours that the peer deleted are unknown on the sheet without
 * them.
 */
export function movedReverse(
  reverse: LineOperation,
  { own, theirs, ours_after }: LineCrossing,
): LineOperation[] {
  const opposite = ours_after.map(opposite_of).reverse();
  if (reverse.op !== "addColumns") {
    return opposite.map((change) => placed_operation(reverse, change));
  }

  const kept = reverse.columns.filter((_column, offset) => survives(own, offset, theirs));
  let end = kept.length;
  return opposite.flatMap((change) => {
    if (isSwap(change)) return [];
    const columns = kept.slice(end - change.delta, end);
    end -= change.delta;
    return [{ ...reverse, at: change.at, columns }];
  });
}

/** Whether line `offset` of `own` is still there after `edits`. */
function survives(own: AxisChange, offset: number, edits: ChangeSequence): boolean {
  let index: number | null = own.at + offset;
  for (const edit of edits) {
    if (index === null) return false;
    if (edit.sheet === own.sheet && edit.axis === own.axis) {
      index = indexAfterChange(edit)(index);
    }
  }
  return index !== null;
}

interface Passed {
  readonly ours: ChangeSequence;
  readonly theirs: ChangeSequence;
}

/**
 * `ours` and `theirs` were made on the same sheet state. Returns `ours` as it
 * applies after `theirs`, and `theirs` as it applies after `ours`; both orders
 * end in the same sheet. Lines of ours that were inserted at the same place as
 * theirs come first. A delete never takes a line the other side inserted, so
 * it splits around one. Null when both sides moved the same lines.
 */
function edits_past_each_other(ours: ChangeSequence, theirs: ChangeSequence): Passed | null {
  const [our_first, ...our_rest] = ours;
  const [their_first, ...their_rest] = theirs;
  if (!our_first || !their_first) return { ours, theirs };

  if (our_rest.length > 0) {
    const first = edits_past_each_other([our_first], theirs);
    const rest = first && edits_past_each_other(our_rest, first.theirs);
    return rest && { ours: [...first.ours, ...rest.ours], theirs: rest.theirs };
  }
  if (their_rest.length > 0) {
    const first = edits_past_each_other(ours, [their_first]);
    const rest = first && edits_past_each_other(first.ours, their_rest);
    return rest && { ours: rest.ours, theirs: [...first.theirs, ...rest.theirs] };
  }

  if (isSwap(our_first)) {
    if (isSwap(their_first)) return swaps_past_each_other(our_first, their_first);

    const [resize, swap] = resize_past_swap(their_first, our_first);
    return { ours: swap, theirs: resize };
  }
  if (isSwap(their_first)) {
    const [resize, swap] = resize_past_swap(our_first, their_first);
    return { ours: resize, theirs: swap };
  }

  return {
    ours: resize_after(our_first, their_first, true),
    theirs: resize_after(their_first, our_first, false),
  };
}

/** The lines a swap moves, from `start` up to `end`, and the line they go before. */
function moved_block({ at, first, second, moved }: AxisSwap) {
  const [middle, end] = [at + first, at + first + second];
  return moved === "first"
    ? { start: at, end: middle, before: end }
    : { start: middle, end, before: at };
}

/**
 * Two moves, each as it applies after the other. Null when both move the same
 * lines, or one lands inside the lines of the other: then there is no order
 * that both would lead to.
 */
function swaps_past_each_other(ours: AxisSwap, theirs: AxisSwap): Passed | null {
  if (ours.sheet !== theirs.sheet || ours.axis !== theirs.axis) {
    return { ours: [ours], theirs: [theirs] };
  }

  const [our_place, their_place] = [indexAfterChange(ours), indexAfterChange(theirs)];
  const [mine, other] = [moved_block(ours), moved_block(theirs)];
  const lies_in = (swap: AxisSwap, { start, end }: { start: number; end: number }) =>
    start <= swap.at && swap.at + swap.first + swap.second <= end;

  // A move inside the lines that the other one moves goes along with them.
  if (lies_in(ours, other)) {
    return { ours: [{ ...ours, at: their_place(ours.at)! }], theirs: [theirs] };
  }
  if (lies_in(theirs, mine)) {
    return { ours: [ours], theirs: [{ ...theirs, at: our_place(theirs.at)! }] };
  }

  const shares_lines = mine.start < other.end && other.start < mine.end;
  const lands_in = (before: number, { start, end }: { start: number; end: number }) =>
    start < before && before < end;
  if (shares_lines || lands_in(mine.before, other) || lands_in(other.before, mine)) return null;

  // Both blocks get their place among the lines that neither moves; at the same place ours is first.
  const [our_count, their_count] = [mine.end - mine.start, other.end - other.start];
  const unmoved_before = (line: number) =>
    line - (mine.start < line ? our_count : 0) - (other.start < line ? their_count : 0);
  const [our_gap, their_gap] = [unmoved_before(mine.before), unmoved_before(other.before)];
  const is_first = our_gap <= their_gap;

  const our_move = swap_to(
    ours,
    their_place(mine.start)!,
    our_count,
    our_gap + (is_first ? 0 : their_count),
  );
  const their_move = swap_to(
    theirs,
    our_place(other.start)!,
    their_count,
    their_gap + (is_first ? our_count : 0),
  );
  const kept = (swap: AxisSwap) => (swap.first > 0 && swap.second > 0 ? [swap] : []);

  return { ours: kept(our_move), theirs: kept(their_move) };
}

/**
 * An insert or delete of one side and a swap of the other, each as it applies
 * after the other. Lines that come or go change the length of a block and never its place
 * beside the other one, so the swap stays a swap. Lines inserted between the
 * blocks belong to the first.
 */
function resize_past_swap(
  edit: AxisResize,
  swap: AxisSwap,
): [resize: ResizeSequence, swap: ChangeSequence] {
  if (edit.sheet !== swap.sheet || edit.axis !== swap.axis) return [[edit], [swap]];

  const { at, delta } = edit;
  const middle = swap.at + swap.first;
  const end = middle + swap.second;

  if (delta > 0) {
    if (at <= swap.at) return [[edit], [{ ...swap, at: swap.at + delta }]];
    if (at >= end) return [[edit], [swap]];
    if (at <= middle) {
      return [[{ ...edit, at: at + swap.second }], [{ ...swap, first: swap.first + delta }]];
    }
    return [[{ ...edit, at: at - swap.first }], [{ ...swap, second: swap.second + delta }]];
  }

  const first = swap.first - (lines_before(middle, edit) - lines_before(swap.at, edit));
  const second = swap.second - (lines_before(end, edit) - lines_before(middle, edit));
  const left = { ...swap, at: swap.at - lines_before(swap.at, edit), first, second };

  return [deletes_after_swap(edit, swap), first > 0 && second > 0 ? [left] : []];
}

/** The deleted lines where `swap` puts them, in their old order, each as it applies after the ones before. */
function deletes_after_swap(edit: AxisResize, swap: AxisSwap): ResizeSequence {
  const deleted_end = edit.at - edit.delta;
  const middle = swap.at + swap.first;
  const end = middle + swap.second;
  const place = indexAfterChange(swap);
  const runs: { readonly at: number; readonly count: number }[] = [];

  for (const [from, to] of [
    [edit.at, swap.at],
    [swap.at, middle],
    [middle, end],
    [end, deleted_end],
  ] as const) {
    const first = Math.max(from, edit.at);
    const count = Math.min(to, deleted_end) - first;
    if (count > 0) runs.push({ at: place(first) ?? first, count });
  }

  return runs.map(({ at, count }, index) => {
    const gone = runs.slice(0, index).reduce((sum, run) => sum + (run.at < at ? run.count : 0), 0);
    return { ...edit, at: at - gone, delta: -count };
  });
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
 * The operations of an undo, where the last rows and columns that it takes away give way to what
 * others wrote there: the rest of the step is still undone. A step that does nothing else keeps
 * them as they are, so that its refusal names the cell in the way.
 */
export function yieldingRemovals(operations: DocumentOp[]): DocumentOp[] {
  if (operations.every(isResizeOperation)) return operations;

  return operations.map((operation) => {
    const removes = operation.op === "removeRows" || operation.op === "removeColumns";
    return removes && operation.atEnd ? { ...operation, automatic: true } : operation;
  });
}

/**
 * Someone else's automatic resize, as it applies to a sheet with `length` rows or columns, and with
 * `columns` before the transaction.
 */
function settled_resize(
  operation: ResizeOperation,
  length: number,
  columns: Sheet["columns"],
): ResizeOperation | null {
  const { at } = operation;
  if (operation.op === "removeRows" || operation.op === "removeColumns") {
    // More was added after them, or they are gone already.
    if (at + operation.count > length && at < length) return { ...operation, count: length - at };
    return at + operation.count === length ? operation : null;
  }

  if (operation.op === "addRows") {
    const missing = at + operation.count - length;
    return missing > 0 ? { ...operation, at: length, count: missing } : null;
  }

  if (at > length) {
    // An undo took the columns before them away. Everyone fills the gap with the same blank ones.
    const id = operation.sheet;
    const taken = { id, columns: [...columns.slice(0, length), ...operation.columns] };
    const { columns: missing } = addBlankColumns(taken, length, at - length);
    return { ...operation, at: length, columns: [...missing, ...operation.columns] };
  }

  const added = operation.columns.slice(length - at);
  return added.length > 0 ? { ...operation, at: length, columns: added } : null;
}

/**
 * Someone else's transaction, with the automatic resizes as this document needs them: rows that are
 * there already aren't added again, so everyone gets the same size, whoever was first. `sheet` gives
 * a sheet as it is before the transaction, or `undefined` for one that the transaction adds.
 */
export function settledResizes(
  transaction: Transaction,
  sheet: (id: SheetId) => Pick<Sheet, "rowCount" | "columns"> | undefined,
): Transaction {
  const { patches } = transaction;
  if (!patches.some(isAutomaticResize)) return transaction;

  const lengths = new Map<string, number>();

  const settled = patches.flatMap((operation): DocumentOp[] => {
    if (!isResizeOperation(operation)) return [operation];

    const { sheet: id, axis } = axisResize(operation);
    const key = `${axis} ${id}`;
    const stored = sheet(id);
    if (stored === undefined) return [operation];

    const before = lengths.get(key) ?? (axis === "row" ? stored.rowCount : stored.columns.length);
    const resize = isAutomaticResize(operation)
      ? settled_resize(operation, before, stored.columns)
      : operation;
    if (resize === null) return [];

    lengths.set(key, before + axisResize(resize).delta);
    return [resize];
  });

  return { ...transaction, patches: isAtomicBatch(patches) ? markAtomicBatch(settled) : settled };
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
