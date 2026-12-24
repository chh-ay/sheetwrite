import type { SelRect } from "./selection.js";

/**
 * The merges of a sheet in the rows that its view shows: hidden and filtered rows
 * above one move it up, and those inside make it shorter. A merge whose first row,
 * which holds its value, is hidden shows as single cells, and so does one whose
 * rows a sorted view shows apart.
 */
export function shownMerges(
  merges: readonly Readonly<SelRect>[],
  toViewRow: (row: number) => number | null,
): readonly SelRect[] {
  return merges.flatMap(({ r0, c0, r1, c1 }) => {
    const first = toViewRow(r0);
    if (first === null) return [];
    let last = first;
    for (let row = r0 + 1; row <= r1; row++) {
      const shown = toViewRow(row);
      if (shown === null) continue;
      if (shown !== last + 1) return [];
      last = shown;
    }
    return [{ r0: first, c0, r1: last, c1 }];
  });
}
