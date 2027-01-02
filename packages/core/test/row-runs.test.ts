import { describe, expect, it } from "bun:test";

import {
  groupPatches,
  groupsOf,
  hiddenByHand,
  type RowPatchRun,
  type RowRun,
  withRunsReplaced,
} from "../src/store/row-runs.slop.js";
import type { RowGroup } from "../src/types/document.js";

const group = (start: number, end: number, collapsed = false): RowGroup => ({
  start,
  end,
  collapsed,
});

/** What the engine gives after the patches, on a sheet of 20 rows without other settings. */
function runs_after(...steps: RowPatchRun[][]): RowRun[] {
  const rows = Array.from({ length: 20 }, (_, row) => ({
    first: row,
    last: row,
    height: undefined,
    depth: 0,
    hidden: false,
    belowCollapsed: false,
  }));
  for (const { firstIndex, lastIndex, settings } of steps.flat()) {
    for (const row of rows.slice(firstIndex, lastIndex + 1)) {
      row.depth = settings.groupDepth ?? 0;
      row.belowCollapsed = settings.hasCollapsedGroup ?? false;
      row.hidden = settings.isHidden ?? row.hidden;
    }
  }

  return rows.filter(({ depth, hidden, belowCollapsed }) => depth > 0 || hidden || belowCollapsed);
}

describe("groups of rows", () => {
  it("come back from the depth of each row", () => {
    for (const groups of [
      [group(2, 5)],
      [group(2, 5, true)],
      [group(2, 9), group(3, 4, true), group(6, 7)],
      [group(2, 9, true), group(6, 9)],
      [group(1, 3, true), group(5, 6, true)],
    ]) {
      expect(groupsOf(runs_after(groupPatches([], groups)))).toEqual(groups);
    }
  });

  it("of one level become one when they touch, and stay collapsed when the lower one is", () => {
    expect(groupsOf(runs_after(groupPatches([], [group(2, 4), group(5, 6)])))).toEqual([
      group(2, 6),
    ]);
    expect(groupsOf(runs_after(groupPatches([], [group(2, 4, true), group(5, 6, true)])))).toEqual([
      group(2, 6, true),
    ]);
  });

  it("hide their rows only while they are collapsed", () => {
    const collapsed = [group(2, 5, true)];
    const open = [group(2, 5)];
    const hide = groupPatches([], collapsed);
    const runs = runs_after(hide);
    expect(runs.filter(({ hidden }) => hidden).map(({ first }) => first)).toEqual([2, 3, 4, 5]);
    expect(hiddenByHand(runs, groupsOf(runs))).toEqual([]);

    const shown = runs_after(hide, groupPatches(collapsed, open));
    expect(shown.some(({ hidden }) => hidden)).toBe(false);
  });

  it("leave the rows that somebody hid outside them", () => {
    const run = (first: number, last: number, hidden: boolean, depth = 0): RowRun => ({
      first,
      last,
      height: undefined,
      depth,
      hidden,
      belowCollapsed: false,
    });
    const runs = [run(1, 8, true), run(12, 12, true)];
    expect(hiddenByHand(runs, [group(3, 5, true)])).toEqual([
      { first: 1, last: 2 },
      { first: 6, last: 8 },
      { first: 12, last: 12 },
    ]);
  });
});

describe("runs of rows", () => {
  it("are the same when only a part is read again", () => {
    let state = 7;
    const below = (end: number): number => {
      state = (Math.imul(state, 1_664_525) + 1_013_904_223) >>> 0;
      return Math.floor((state / 2 ** 32) * end);
    };
    /** Heights of 30 rows; 0 is the default, which is in no run. */
    const runs_of = (heights: readonly number[], first = 0, last = 29): RowRun[] => {
      const runs: RowRun[] = [];
      for (let row = first; row <= last; row++) {
        const height = heights[row]!;
        const before = runs.at(-1);
        if (height === 0) continue;
        if (before?.last === row - 1 && before.height === height)
          runs[runs.length - 1] = { ...before, last: row };
        else
          runs.push({
            first: row,
            last: row,
            height,
            depth: 0,
            hidden: false,
            belowCollapsed: false,
          });
      }
      return runs;
    };

    for (let round = 0; round < 500; round++) {
      const heights = Array.from({ length: 30 }, () => below(3));
      const before = runs_of(heights);
      const first = below(30);
      const last = first + below(30 - first);
      heights.fill(below(3), first, last + 1);

      const from = Math.max(0, first - 1);
      const to = Math.min(29, last + 1);
      const after = withRunsReplaced(before, from, to, runs_of(heights, from, to));
      expect(after).toEqual(runs_of(heights));
    }
  });
});
