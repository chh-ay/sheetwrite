// The rows that a view's filters and sort gave, carried through row edits. As in
// Excel, an edit neither filters nor sorts again: rows stay where the user sees
// them until the view is applied again.

/** What an edit of a sheet's rows does to them. */
export type RowEdit =
  | { readonly kind: "insert" | "remove"; readonly at: number; readonly count: number }
  /** `remap` gives each row its new place. */
  | { readonly kind: "move"; readonly remap: (row: number) => number | null };

/** The rows that the filters keep, ascending, after `edit`. Inserted rows show. */
export function keptAfterEdit(kept: Uint32Array, edit: RowEdit): Uint32Array {
  const after = carried(kept, edit);
  // Moved rows change their order; the others keep it.
  if (edit.kind === "move") return after.sort();
  if (edit.kind === "remove") return after;

  return with_new_rows(after, first_from(after, edit.at), edit);
}

/** The rows in the order of the sort after `edit`; see {@link place_of_new_rows}. */
export function sortedAfterEdit(sorted: Uint32Array, edit: RowEdit): Uint32Array {
  const after = carried(sorted, edit);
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

/** Every row in its place, with its new number; removed ones drop out. */
function carried(rows: Uint32Array, edit: RowEdit): Uint32Array {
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
  const after = new Uint32Array(rows.length + count);
  after.set(rows.subarray(0, place));
  for (let offset = 0; offset < count; offset++) after[place + offset] = at + offset;
  after.set(rows.subarray(place), place + count);

  return after;
}
