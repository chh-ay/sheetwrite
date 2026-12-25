import type { SelRect } from "./selection.js";

export interface ShownRows {
  readonly count: number;
  readonly isSorted: boolean;
  toViewRow(row: number): number | null;
  toDataRow(viewRow: number): number;
}

/** Without sorting, shown rows keep their order, so a search finds the last one up to `row`. */
function last_shown_row(row: number, first: number, end: number, rows: ShownRows): number {
  let low = first;
  let high = end;
  while (low < high) {
    const middle = Math.ceil((low + high) / 2);
    if (rows.toDataRow(middle) <= row) low = middle;
    else high = middle - 1;
  }
  return low;
}

/**
 * A sheet's merges in the rows that its view shows. Known limits: a merge whose
 * first row is hidden shows as single cells, and so does one over several rows
 * in a sorted view.
 */
export function shownMerges(
  merges: readonly Readonly<SelRect>[],
  rows: ShownRows,
): readonly SelRect[] {
  return merges.flatMap(({ r0, c0, r1, c1 }) => {
    const first = rows.toViewRow(r0);
    if (first === null || (rows.isSorted && r1 > r0)) return [];
    const last =
      r1 === r0
        ? first
        : (rows.toViewRow(r1) ??
          last_shown_row(r1, first, Math.min(first + r1 - r0, rows.count - 1), rows));
    return [{ r0: first, c0, r1: last, c1 }];
  });
}
