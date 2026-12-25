import { describe, expect, it } from "bun:test";

import {
  groupPatches,
  groupsOf,
  hiddenByHand,
  type RowPatchRun,
  type RowRun,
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
