import type { Random } from "./random.js";
import type { SheetPart, Step } from "./types.js";

/** One person's edit, and what another person does before the first undoes it. */
export interface PeerCase {
  before: Step[];
  mine: Step;
  theirs: Step[];
}

/** The columns that hold generated data. */
const DATA_COLS = 4;
const FEWEST_EDITS = 4;
const MOST_EDITS = 24;
const VIEW_SORT_CHANCE = 0.5;
const FILTER_CHANCE = 0.6;
const SECOND_LINE_EDIT_CHANCE = 0.4;

/** Rows `first` up to, but not including, `end`. */
interface Span {
  first: number;
  end: number;
}

/** What a sheet shows: its rows sorted, filtered, or both. */
function view_parts(random: Random): SheetPart[] {
  const parts: SheetPart[] = [];
  const col = random.between(0, DATA_COLS - 1);

  if (random.chance(VIEW_SORT_CHANCE)) {
    parts.push({ kind: "viewSort", col, ascending: random.chance(0.5) });
  }

  if (random.chance(FILTER_CHANCE)) {
    const rect = { row: random.between(0, 2), col, rows: random.between(8, 14), cols: 2 };
    parts.push({ kind: "filter", rect });
  }

  return parts;
}

/** Moves rows from one end of `span` to the other; `to` is their place after the move. */
function move_across(random: Random, sheet: number, { first, end }: Span, count: number): Step {
  const last = end - count;
  const [from, to] = random.chance(0.5) ? [first, last] : [last, first];
  return { op: "moveAxis", axis: "rows", sheet, from, count, to };
}

/** An edit that leaves every row outside `span` in its place. */
function edit_inside(random: Random, sheet: number, span: Span): Step {
  const { first, end } = span;
  const rows = end - first;

  switch (random.pick(["move", "sort", "hide", "write"])) {
    case "move":
      return move_across(random, sheet, span, random.between(1, Math.max(1, rows - 2)));
    case "sort": {
      const keys = [{ col: random.between(0, DATA_COLS - 1), ascending: random.chance(0.5) }];
      return { op: "sort", sheet, rect: { row: first, col: 0, rows, cols: DATA_COLS }, keys };
    }
    case "hide":
      return { op: "part", sheet, part: { kind: "row", row: first, hidden: true } };
    default: {
      const cells = Array.from({ length: rows }, () => [random.between(0, 99)]);
      const col = random.between(0, DATA_COLS - 1);
      return { op: "write", sheet, how: "cells", row: first, col, cells };
    }
  }
}

/** Inserts, deletes or moves whole rows of `free`; nothing else changes its place. */
function edit_lines(random: Random, sheet: number, free: Span): Step {
  const count = random.between(1, 2);
  const at = random.between(free.first, free.end - count);

  switch (random.pick(["insert", "delete", "move"])) {
    case "insert":
      return { op: "insert", axis: "rows", sheet, at, count };
    case "delete":
      return { op: "delete", axis: "rows", sheet, at, count };
    default:
      return move_across(random, sheet, free, count);
  }
}

/** How far an edit above a span pushes the span down. */
function shift_of(step: Step): number {
  if (step.op === "insert") return step.count;
  return step.op === "delete" ? -step.count : 0;
}

/**
 * A case in which both people work on the rows of one sorted or filtered sheet.
 * The undone edit only gives rows inside its span another place, and the other
 * person changes rows outside it. Their edit thus means the same with and
 * without the first one, and an undo has one right result.
 */
export function lineCase(random: Random, steps: readonly Step[]): PeerCase | undefined {
  const edits = steps.filter(({ op }) => op !== "undo" && op !== "redo");
  const before = edits.slice(0, random.between(FEWEST_EDITS, MOST_EDITS));
  const sheets = before.filter(({ op }) => op === "sheet").length;
  if (sheets === 0) return undefined;

  const sheet = random.between(0, sheets - 1);
  for (const part of view_parts(random)) before.push({ op: "part", sheet, part });

  let first = random.between(4, 8);
  const rows = random.between(3, 6);
  const mine = edit_inside(random, sheet, { first, end: first + rows });
  const theirs: Step[] = [];

  for (let count = random.chance(SECOND_LINE_EDIT_CHANCE) ? 2 : 1; count > 0; count--) {
    // One row stays free on each side, so nothing lands on the edge of the span.
    const below = first + rows + 1;
    const is_above = first >= 4 && random.chance(0.6);
    const free = is_above ? { first: 0, end: first - 1 } : { first: below, end: below + 6 };
    const step = edit_lines(random, sheet, free);
    theirs.push(step);
    if (is_above) first += shift_of(step);
  }

  return { before, mine, theirs };
}
