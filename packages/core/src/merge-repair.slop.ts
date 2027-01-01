// Really wanted: opening a document in Rust, which reports what gives way as a Problem.
import { rangeA1 } from "./a1.js";
import { mergesOverlap } from "./store/ranges.js";
import type { MergeRange } from "./types/coordinates.js";
import type { WorkbookTable } from "./types/table.js";
import { type DocumentValidationError, invalid } from "./validation-schema.js";

/** Far more than a real file needs. It keeps a hostile one from taking minutes. */
const MAX_COMPARISONS = 10_000_000;

/**
 * The merges of a saved sheet without those that can't stay, which `repairs` names:
 * their cells keep what they hold. `path` is the sheet's.
 */
export function mergesThatStay(
  merges: readonly MergeRange[],
  overlaps_earlier: readonly boolean[],
  tables: readonly WorkbookTable[],
  path: string,
  repairs: DocumentValidationError[],
): MergeRange[] {
  const overlapping = merges_to_leave_out(merges, overlaps_earlier);
  const on_tables = merges.map((merge) =>
    tables.some(({ range: { start, end } }) =>
      mergesOverlap(merge, { r0: start.row, c0: start.col, r1: end.row, c1: end.col }),
    ),
  );

  return merges.filter(({ r0, c0, r1, c1 }, index) => {
    if (!overlapping[index] && !on_tables[index]) return true;

    const cells = rangeA1({ row: r0, col: c0 }, { row: r1, col: c1 });
    const problem = overlapping[index]
      ? `The merge ${cells} overlaps an earlier one and is left out`
      : `The merge ${cells} is on a table and is left out, because cells in a table can't be merged`;
    invalid(repairs, `${path}.merges[${index}]`, problem, "overlapping-merge");

    return false;
  });
}

/**
 * Which merges of a saved sheet to leave out so that no two overlap: each that
 * overlaps an earlier one that stays. Moving rows or columns could save such merges
 * until 0.8.1. `overlaps_earlier` marks those that overlap any earlier merge; past
 * `MAX_COMPARISONS`, all of these are left out.
 */
function merges_to_leave_out(
  merges: readonly MergeRange[],
  overlaps_earlier: readonly boolean[],
): boolean[] {
  const kept = merges.filter((_merge, index) => !overlaps_earlier[index]);
  let comparisons = 0;

  return merges.map((merge, index) => {
    if (!overlaps_earlier[index]) return false;

    comparisons += kept.length;
    if (comparisons > MAX_COMPARISONS) return true;
    if (kept.some((other) => mergesOverlap(merge, other))) return true;

    kept.push(merge);
    return false;
  });
}
