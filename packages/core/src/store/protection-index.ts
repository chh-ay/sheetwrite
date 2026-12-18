import type { Range } from "../types/coordinates.js";
import type { ProtectedRange } from "../types/document.js";
import { rangesIntersect } from "./ranges.js";

/** Rows each bucket of the index covers. */
const ROWS_PER_BUCKET = 64;
/**
 * A range or a query over more buckets than this skips the buckets: such a
 * range is checked against every write, and such a query checks every range.
 * It keeps a whole-column range from filling thousands of buckets.
 */
const MAX_BUCKETS = 16;

/**
 * One sheet's protected ranges, bucketed by row, so a write is checked only
 * against the ranges on its rows. A sheet that locks each completed row of a
 * 2,000-row list holds about 600 ranges; checking all of them for each of
 * 3,000 written cells took about 15 ms of a 41 ms write.
 */
export class ProtectionIndex {
  private readonly buckets = new Map<number, number[]>();
  /** Ranges over more than `MAX_BUCKETS` buckets, by position in the list. */
  private readonly wide: number[] = [];

  constructor(private readonly ranges: readonly ProtectedRange[]) {
    for (let index = 0; index < ranges.length; index++) {
      const { start, end } = ranges[index]!.range;
      const first = Math.floor(Math.min(start.row, end.row) / ROWS_PER_BUCKET);
      const last = Math.floor(Math.max(start.row, end.row) / ROWS_PER_BUCKET);
      if (last - first >= MAX_BUCKETS) {
        this.wide.push(index);
        continue;
      }

      for (let bucket = first; bucket <= last; bucket++) {
        const members = this.buckets.get(bucket);
        if (members) members.push(index);
        else this.buckets.set(bucket, [index]);
      }
    }
  }

  /** The ranges that intersect `range`, in the order of the list. */
  intersecting(range: Range): ProtectedRange[] {
    const first = Math.floor(Math.min(range.start.row, range.end.row) / ROWS_PER_BUCKET);
    const last = Math.floor(Math.max(range.start.row, range.end.row) / ROWS_PER_BUCKET);
    if (last - first >= MAX_BUCKETS) {
      return this.ranges.filter((candidate) => rangesIntersect(range, candidate.range));
    }

    // Each list holds positions in ascending order; one list needs no merge.
    const lists: number[][] = this.wide.length > 0 ? [this.wide] : [];
    for (let bucket = first; bucket <= last; bucket++) {
      const members = this.buckets.get(bucket);
      if (members) lists.push(members);
    }
    const positions =
      lists.length === 1
        ? lists[0]!
        : [...new Set(lists.flat())].sort((left, right) => left - right);

    const found: ProtectedRange[] = [];
    for (const position of positions) {
      const candidate = this.ranges[position]!;
      if (rangesIntersect(range, candidate.range)) found.push(candidate);
    }
    return found;
  }
}
