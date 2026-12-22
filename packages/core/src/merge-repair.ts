import { mergesOverlap } from "./store/ranges.js";
import type { MergeRange } from "./types/coordinates.js";

/** Far more than a real file needs. It keeps a hostile one from taking minutes. */
const MAX_COMPARISONS = 10_000_000;

/**
 * Which merges of a saved sheet to leave out so that no two overlap: each that
 * overlaps an earlier one that stays. Moving rows or columns could save such merges
 * until 0.8.1. `overlaps_earlier` marks those that overlap any earlier merge; past
 * `MAX_COMPARISONS`, all of these are left out.
 */
export function mergesToLeaveOut(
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
