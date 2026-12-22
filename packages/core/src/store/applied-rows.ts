// The rows that a view's filters and sort gave, carried through row edits. As in
// Excel, an edit neither filters nor sorts again: rows stay where the user sees
// them until the view is applied again.

/** What an edit of a sheet's rows does to them. */
export type RowEdit =
  | { readonly kind: "insert" | "remove"; readonly at: number; readonly count: number }
  /** `remap` gives each row its new place. */
  | { readonly kind: "move"; readonly remap: (row: number) => number | null };

/**
 * Whose edit a transaction makes. An `undo`, or taking back a refused
 * transaction, brings rows back instead of adding new ones. When someone else
 * undoes, that is an edit of theirs.
 */
export type EditOrigin = "own" | "undo" | "someone-else";

/** A block of removed rows: which of them showed, and where. */
export interface RemovedRows {
  /** The first row's place right after it was removed. */
  readonly at: number;
  readonly count: number;

  /** The rows that the filters kept, counted from the first; `null` without a filter. */
  readonly kept: Uint32Array | null;

  /** The rows in the order of the sort, each with its place in the view; `null` without one. */
  readonly sorted: readonly (readonly [offset: number, place: number])[] | null;
}

/** What {@link withRowsBack} needs to undo the removal of `count` rows from `at` on. */
export function removedRows(
  kept: Uint32Array | null,
  sorted: Uint32Array | null,
  at: number,
  count: number,
): RemovedRows {
  const is_removed = (row: number): boolean => row >= at && row < at + count;
  let places: [number, number][] | null = null;
  if (sorted) {
    places = [];
    for (const [place, row] of sorted.entries())
      if (is_removed(row)) places.push([row - at, place]);
  }

  return {
    at,
    count,
    kept: kept && kept.filter(is_removed).map((row) => row - at),
    sorted: places,
  };
}

/** The view with `removed` back in it, as it was before the removal. */
export function withRowsBack(
  kept: Uint32Array | null,
  sorted: Uint32Array | null,
  { at, count, kept: kept_offsets, sorted: places }: RemovedRows,
): { kept: Uint32Array | null; sorted: Uint32Array | null } {
  const edit = { kind: "insert", at, count } as const;
  const rows_back = { kept, sorted };
  if (kept && kept_offsets) {
    const after = rowsCarried(kept, edit);
    rows_back.kept = spliced(
      after,
      first_from(after, at),
      kept_offsets.map((offset) => at + offset),
    );
  }

  if (sorted && places) {
    const others = rowsCarried(sorted, edit);
    const after = new Uint32Array(others.length + places.length);
    let next = 0;
    for (const [index, [offset, place]] of places.entries()) {
      // Each place counts the rows put back before it.
      const until = Math.min(place - index, others.length);
      after.set(others.subarray(next, until), next + index);
      after[until + index] = at + offset;
      next = until;
    }

    after.set(others.subarray(next), next + places.length);
    rows_back.sorted = after;
  }

  return rows_back;
}

/** The rows that the filters keep, ascending, after `edit`. Inserted rows show. */
export function keptAfterEdit(kept: Uint32Array, edit: RowEdit): Uint32Array {
  const after = rowsCarried(kept, edit);
  // Moved rows change their order; the others keep it.
  if (edit.kind === "move") return after.sort();
  if (edit.kind === "remove") return after;

  return with_new_rows(after, first_from(after, edit.at), edit);
}

/** The rows in the order of the sort after `edit`; see {@link place_of_new_rows}. */
export function sortedAfterEdit(sorted: Uint32Array, edit: RowEdit): Uint32Array {
  const after = rowsCarried(sorted, edit);
  if (edit.kind !== "insert") return after;

  return with_new_rows(after, place_of_new_rows(after, edit), edit);
}

/**
 * The rows that the filters keep, ascending, with only the `restored` ones
 * decided again: they stay if `fresh`, the filters' result now, holds them.
 */
export function keptWithRestored(
  kept: Uint32Array,
  fresh: Uint32Array,
  restored: Uint32Array,
  row_count: number,
): Uint32Array {
  const states = row_states(kept, restored, row_count);
  for (const row of fresh) if (states[row] === RESTORED) states[row] = SHOWN;

  const after = new Uint32Array(kept.length + restored.length);
  let length = 0;
  for (let row = 0; row < row_count; row++) if (states[row] === SHOWN) after[length++] = row;

  return after.slice(0, length);
}

/**
 * The rows in the order of the sort, with only the `restored` ones placed
 * again: each goes behind the row that it follows in `fresh`, the sort's result now.
 */
export function sortedWithRestored(
  sorted: Uint32Array,
  fresh: Uint32Array,
  restored: Uint32Array,
  row_count: number,
): Uint32Array {
  const states = row_states(sorted, restored, row_count);

  // The restored rows by the shown row before them.
  const behind = new Map<number, number[]>();
  let above = NO_ROW;
  for (const row of fresh) {
    if (states[row] === SHOWN) {
      above = row;
    } else if (states[row] === RESTORED) {
      const followers = behind.get(above);
      if (followers) followers.push(row);
      else behind.set(above, [row]);
    }
  }

  const after = new Uint32Array(sorted.length + restored.length);
  let length = 0;
  for (const row of behind.get(NO_ROW) ?? []) after[length++] = row;
  for (const row of sorted) {
    if (states[row] !== SHOWN) continue;

    after[length++] = row;
    const followers = behind.get(row);
    if (followers) for (const follower of followers) after[length++] = follower;
  }

  return after.slice(0, length);
}

/** Above the first row of the view. */
const NO_ROW = -1;

const SHOWN = 1;
const RESTORED = 2;

/** By row: {@link SHOWN}, {@link RESTORED}, or 0 for a hidden row. */
function row_states(shown: Uint32Array, restored: Uint32Array, row_count: number): Uint8Array {
  const states = new Uint8Array(row_count);
  for (const row of shown) states[row] = SHOWN;
  for (const row of restored) states[row] = RESTORED;

  return states;
}

/** Every row in its place, with its new number; removed ones drop out, new ones don't show. */
export function rowsCarried(rows: Uint32Array, edit: RowEdit): Uint32Array {
  const after = new Uint32Array(rows.length);
  let length = 0;
  if (edit.kind === "move") {
    for (const row of rows) after[length++] = edit.remap(row) ?? row;
    return after;
  }

  const { at, count } = edit;
  if (edit.kind === "insert") {
    for (const row of rows) after[length++] = row < at ? row : row + count;
    return after;
  }

  for (const row of rows) {
    if (row < at) after[length++] = row;
    else if (row >= at + count) after[length++] = row - count;
  }

  return after.slice(0, length);
}

/** The position of the first row from `row` on, in ascending `rows`. */
function first_from(rows: Uint32Array, row: number): number {
  let low = 0;
  let high = rows.length;
  while (low < high) {
    const middle = (low + high) >>> 1;
    if (rows[middle]! < row) low = middle + 1;
    else high = middle;
  }

  return low;
}

/**
 * New rows show directly above the row they were inserted before, else directly
 * under the row before them, else at the end: their neighbours can be hidden, or
 * anywhere in a sorted view.
 */
function place_of_new_rows(
  sorted: Uint32Array,
  { at, count }: { readonly at: number; readonly count: number },
): number {
  const below = sorted.indexOf(at + count);
  if (below >= 0) return below;

  const above = at > 0 ? sorted.indexOf(at - 1) : -1;
  return above >= 0 ? above + 1 : sorted.length;
}

function with_new_rows(
  rows: Uint32Array,
  place: number,
  { at, count }: { readonly at: number; readonly count: number },
): Uint32Array {
  return spliced(
    rows,
    place,
    Uint32Array.from({ length: count }, (_unused, offset) => at + offset),
  );
}

function spliced(rows: Uint32Array, place: number, added: Uint32Array): Uint32Array {
  const after = new Uint32Array(rows.length + added.length);
  after.set(rows.subarray(0, place));
  after.set(added, place);
  after.set(rows.subarray(place), place + added.length);

  return after;
}
