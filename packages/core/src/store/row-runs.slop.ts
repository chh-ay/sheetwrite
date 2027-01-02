// Really wanted: Workbook::lines, and an edit that groups rows.
/**
 * Heights, hidden rows and groups of rows as the engine's document holds them: runs of rows that
 * are alike. A group is a depth on each of its rows. When it is collapsed, its rows are hidden and
 * the row below it has a mark, as in an XLSX file.
 */
import type { CellStore } from "@sheetwrite/wasm";

import type { RowGroup } from "../types/document.js";

export interface RowRun {
  readonly first: number;
  readonly last: number;
  /** In CSS pixels; absent for the default height. */
  readonly height: number | undefined;
  readonly depth: number;
  readonly hidden: boolean;
  /** The group that ends above this row is collapsed. */
  readonly belowCollapsed: boolean;
}

/** New settings for a run of rows, as `changeObjects` takes them. `null` is the default. */
export interface RowPatchRun {
  readonly firstIndex: number;
  readonly lastIndex: number;
  readonly settings: {
    height?: { points: number; source: "set" } | null;
    isHidden?: boolean | undefined;
    groupDepth?: number | null;
    hasCollapsedGroup?: boolean;
  };
}

/** On a screen of 96 dots per inch. */
export const POINTS_PER_PIXEL = 0.75;

/** The engine takes what fits into a file, and a saved document can have more. */
const MAX_HEIGHT_IN_PIXELS = 546;
export const LAST_ROW = 1_048_575;

interface SettingsRun {
  readonly firstIndex: number;
  readonly lastIndex: number;
  readonly settings: {
    readonly height?: { readonly points: number };
    readonly isHidden?: boolean;
    readonly groupDepth?: number;
    readonly hasCollapsedGroup?: boolean;
  };
}

/** The runs of rows with settings from `first` to `last`, in order. */
export function readRowRuns(
  wasm: Pick<CellStore, "rowSettings">,
  handle: number,
  first: number,
  last: number,
): RowRun[] {
  const runs: SettingsRun[] = JSON.parse(wasm.rowSettings(handle, first, last));

  return runs.map(({ firstIndex, lastIndex, settings }) => ({
    first: firstIndex,
    last: lastIndex,
    height: settings.height && settings.height.points / POINTS_PER_PIXEL,
    depth: settings.groupDepth ?? 0,
    hidden: settings.isHidden ?? false,
    belowCollapsed: settings.hasCollapsedGroup ?? false,
  }));
}

function isAlike(one: RowRun, other: RowRun): boolean {
  return (
    one.height === other.height &&
    one.depth === other.depth &&
    one.hidden === other.hidden &&
    one.belowCollapsed === other.belowCollapsed
  );
}

/** `runs` with those from `first` to `last` replaced by `inside`. */
export function withRunsReplaced(
  runs: readonly RowRun[],
  first: number,
  last: number,
  inside: readonly RowRun[],
): RowRun[] {
  const start = countBefore(runs, (run) => run.last < first);
  const end = countBefore(runs, (run) => run.first <= last);
  const [above, below] = [runs[start], runs[end - 1]];

  const pieces: RowRun[] = [];
  const add = (run: RowRun): void => {
    const before = pieces.at(-1);
    if (before && before.last + 1 === run.first && isAlike(before, run))
      pieces[pieces.length - 1] = { ...before, last: run.last };
    else pieces.push(run);
  };
  if (above && above.first < first) add({ ...above, last: first - 1 });
  for (const run of inside) add(run);
  if (below && below.last > last) add({ ...below, first: last + 1 });

  return runs.slice(0, start).concat(pieces, runs.slice(end));
}

/** How many runs at the start fit `is_before`, which is false from some run on. */
function countBefore(runs: readonly RowRun[], is_before: (run: RowRun) => boolean): number {
  let [low, high] = [0, runs.length];
  while (low < high) {
    const middle = (low + high) >>> 1;
    if (is_before(runs[middle]!)) low = middle + 1;
    else high = middle;
  }

  return low;
}

/** The groups that the depths of the rows make, outer ones first. */
export function groupsOf(runs: readonly RowRun[]): RowGroup[] {
  const groups: RowGroup[] = [];
  /** First rows of the groups around the current run, the outer one first. */
  const open: number[] = [];
  let next_row = 0;

  const close_to = (depth: number, end: number, is_collapsed: boolean): void => {
    while (open.length > depth) {
      const start = open.pop()!;
      // The mark belongs to the group that ends just above it, not to those inside.
      groups.push({ start, end, collapsed: is_collapsed && open.length === depth });
    }
  };

  for (const run of runs) {
    if (run.first > next_row) close_to(0, next_row - 1, false);
    close_to(run.depth, run.first - 1, run.belowCollapsed);
    while (open.length < run.depth) open.push(run.first);
    next_row = run.last + 1;
  }
  close_to(0, next_row - 1, false);

  return groups.sort((one, other) => one.start - other.start || other.end - one.end);
}

/** Runs of hidden rows that no collapsed group hides, so that somebody hid them by hand. */
export function hiddenByHand(runs: readonly RowRun[], groups: readonly RowGroup[]): RowSpan[] {
  const collapsed = groups.filter((group) => group.collapsed);
  const left: RowSpan[] = [];
  for (const run of runs) {
    if (!run.hidden) continue;

    let first = run.first;
    for (const { start, end } of collapsed) {
      if (end < first || start > run.last) continue;
      if (start > first) left.push({ first, last: start - 1 });
      first = Math.max(first, end + 1);
    }
    if (first <= run.last) left.push({ first, last: run.last });
  }

  return left;
}

export function heightPatch(height: number | undefined): RowPatchRun["settings"]["height"] {
  if (height === undefined) return null;

  const points = Math.min(height, MAX_HEIGHT_IN_PIXELS) * POINTS_PER_PIXEL;
  return { points, source: "set" };
}

/**
 * The patches that make `groups` out of the groups there are. A row that a group no longer hides
 * is shown, also when somebody had hidden it by hand before, as in Excel.
 */
export function groupPatches(
  before: readonly RowGroup[],
  groups: readonly RowGroup[],
): RowPatchRun[] {
  const borders = new Map<number, GroupBorder>();
  const border_at = (row: number): GroupBorder => {
    let border = borders.get(row);
    if (!border) {
      border = { depth: 0, collapsed: 0, collapsedBefore: 0, isBelowCollapsed: false };
      borders.set(row, border);
    }

    return border;
  };
  for (const { start, end, collapsed } of groups) {
    border_at(start).depth += 1;
    border_at(end + 1).depth -= 1;
    border_at(end + 2);
    if (!collapsed) continue;

    border_at(start).collapsed += 1;
    border_at(end + 1).collapsed -= 1;
    border_at(end + 1).isBelowCollapsed = true;
  }
  for (const { start, end, collapsed } of before) {
    border_at(end + 1).collapsedBefore -= collapsed ? 1 : 0;
    border_at(end + 2);
    border_at(start).collapsedBefore += collapsed ? 1 : 0;
  }

  const rows = [...borders].sort(([one], [other]) => one - other);
  const patches: RowPatchRun[] = [];
  let [depth, collapsed, collapsed_before] = [0, 0, 0];
  for (const [at, [first, border]] of rows.entries()) {
    depth += border.depth;
    collapsed += border.collapsed;
    collapsed_before += border.collapsedBefore;
    const next = rows[at + 1];
    // A group down to the last row has no row below it for its mark.
    if (!next || first > LAST_ROW) break;

    const is_hidden = collapsed > 0;
    const settings: RowPatchRun["settings"] = {
      groupDepth: depth || null,
      hasCollapsedGroup: border.isBelowCollapsed,
      isHidden: collapsed_before > 0 === is_hidden ? undefined : is_hidden,
    };
    patches.push({ firstIndex: first, lastIndex: next[0] - 1, settings });
  }

  return joinedPatches(patches);
}

/** Neighbours with the same settings as one run. `patches` are in order and apart. */
export function joinedPatches(patches: Iterable<RowPatchRun>): RowPatchRun[] {
  const joined: Writable<RowPatchRun>[] = [];
  for (const { firstIndex, lastIndex, settings } of patches) {
    const last = joined.at(-1);
    if (last?.lastIndex === firstIndex - 1 && is_alike(last.settings, settings)) {
      last.lastIndex = lastIndex;
    } else {
      joined.push({ firstIndex, lastIndex, settings });
    }
  }

  return joined;
}

type Writable<Item> = { -readonly [Name in keyof Item]: Item[Name] };

const is_alike = (one: RowPatchRun["settings"], other: RowPatchRun["settings"]): boolean =>
  one.height?.points === other.height?.points &&
  (one.height === undefined) === (other.height === undefined) &&
  one.groupDepth === other.groupDepth &&
  one.hasCollapsedGroup === other.hasCollapsedGroup &&
  one.isHidden === other.isHidden;

/** What begins or ends at a row, as differences to the row above it. */
interface GroupBorder {
  depth: number;
  collapsed: number;
  collapsedBefore: number;
  isBelowCollapsed: boolean;
}

/** Rows from `first` to `last`. */
export interface RowSpan {
  readonly first: number;
  readonly last: number;
}

/** Every hidden row, whether by hand or with a collapsed group. */
export function hiddenSpans(runs: readonly RowRun[]): RowSpan[] {
  return runs.filter(({ hidden }) => hidden).map(({ first, last }) => ({ first, last }));
}

/** `spans` are in order and apart. */
export function isInSpans(spans: readonly RowSpan[], row: number): boolean {
  let [low, high] = [0, spans.length];
  while (low < high) {
    const middle = (low + high) >>> 1;
    if (spans[middle]!.last < row) low = middle + 1;
    else high = middle;
  }

  return low < spans.length && spans[low]!.first <= row;
}

/** The rows of a sheet that are in none of the spans, ascending. */
export function rowsOutside(spans: readonly RowSpan[], row_count: number): Uint32Array {
  const rows = new Uint32Array(row_count);
  let count = 0;
  let next = 0;
  for (const { first, last } of [...spans, { first: row_count, last: row_count }]) {
    for (; next < Math.min(first, row_count); next++) rows[count++] = next;
    next = last + 1;
  }

  return rows.slice(0, count);
}
