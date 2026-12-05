/**
 * Sheet metadata that moves with a block of cells in a `moveCells`
 * operation, as Excel's Cut and Paste moves it: the block's notes,
 * hyperlinks, validation and conditional-format rules and merged cells go
 * with it and replace those of the cells it lands on. A range elsewhere
 * follows the block by the rule the engine uses for formula references
 * (`moveCellRange`). A shifting move (Excel's Insert or Delete with Shift
 * cells) moves every item and range by the rule of inserted and deleted
 * cells instead (`shift_cell_range`), and refuses to cut through a merged
 * cell.
 */
import { moveFormulaCellRefs } from "../a1.js";
import {
  mapPredicateFormulas,
  ruleAreas,
  ruleOverAreas,
  ruleWithAreas,
} from "../conditional-format.js";
import { movedBlock } from "../operation-facts.js";
import type { CellHyperlink, ConditionalFormatRule } from "../types/cell.js";
import type { MergeRange, Range, SheetId } from "../types/coordinates.js";
import type { CellNote, DataValidationRule, DocumentOp, Sheet } from "../types/document.js";
import { cellRange, normalizedRange } from "./ranges.js";

export type MoveCellsOperation = Extract<DocumentOp, { op: "moveCells" }>;

/**
 * The normalized source block of a move, the block it lands on, and whether
 * it is Excel's Insert or Delete with Shift cells.
 */
export interface CellBlockMove {
  readonly from: Range;
  readonly to: Range;
  readonly shift: boolean;
}

export function cellBlockMove(patch: MoveCellsOperation): CellBlockMove {
  return { from: normalizedRange(patch.range), to: movedBlock(patch), shift: patch.shift === true };
}

function holds(block: Range, sheet: SheetId, row: number, col: number): boolean {
  return (
    sheet === block.sheet &&
    row >= block.start.row &&
    row <= block.end.row &&
    col >= block.start.col &&
    col <= block.end.col
  );
}

function holds_range(block: Range, range: Range): boolean {
  return (
    holds(block, range.sheet, range.start.row, range.start.col) &&
    holds(block, range.sheet, range.end.row, range.end.col)
  );
}

function meets(block: Range, range: Range): boolean {
  return (
    range.sheet === block.sheet &&
    range.start.row <= block.end.row &&
    range.end.row >= block.start.row &&
    range.start.col <= block.end.col &&
    range.end.col >= block.start.col
  );
}

function shifted(range: Range, move: CellBlockMove): Range {
  const rows = move.to.start.row - move.from.start.row;
  const cols = move.to.start.col - move.from.start.col;
  return {
    sheet: move.to.sheet,
    start: { row: range.start.row + rows, col: range.start.col + cols },
    end: { row: range.end.row + rows, col: range.end.col + cols },
  };
}

/**
 * The span `start..end` after the indices `from..from + count - 1` move to
 * `to`, when they hold exactly one end of it; `null` otherwise.
 */
function moved_edge(
  start: number,
  end: number,
  from: number,
  count: number,
  to: number,
): [number, number] | null {
  const inside = (index: number) => index >= from && index < from + count;
  let span: [number, number];
  if (!inside(start) && inside(end)) span = [start, end - from + to];
  else if (inside(start) && !inside(end)) span = [start - from + to, end];
  else return null;
  return span[0] <= span[1] ? span : null;
}

/** The axis a block moves along, then the axis it must cover the range on. */
const AXES = [
  ["row", "col"],
  ["col", "row"],
] as const;

/** The last row and column of every sheet: a range that reaches one from the first keeps spanning its axis. */
const SHEET_LAST = { row: 1_048_575, col: 16_383 } as const;

/**
 * Where `range` is after `move`, as the engine moves a reference. A range
 * inside the source block moves with it. A range inside the cells the block
 * lands on is lost: `null`, which a formula shows as `#REF!`. A range the
 * block covers only in part moves the edge the block holds when the block
 * moves along it, so `A1:A10` becomes `A1:A15` when A10 moves to A15. Any
 * other range keeps its place, and a whole row or column keeps spanning its
 * sheet.
 */
export function moveCellRange(range: Range, move: CellBlockMove): Range | null {
  if (move.shift) return shift_cell_range(range, move);
  const bounds = normalizedRange(range);
  const { from, to } = move;
  if (holds_range(from, bounds)) return shifted(bounds, move);
  if (holds_range(to, bounds)) return null;
  if (bounds.sheet !== from.sheet || to.sheet !== from.sheet) return range;

  const { start, end } = bounds;
  for (const [axis, across] of AXES) {
    const along =
      from.start[across] === to.start[across] &&
      from.start[across] <= start[across] &&
      end[across] <= from.end[across] &&
      !(start[axis] === 0 && end[axis] >= SHEET_LAST[axis]);
    if (!along) continue;
    const count = from.end[axis] - from.start[axis] + 1;
    const span = moved_edge(start[axis], end[axis], from.start[axis], count, to.start[axis]);
    if (!span) return range;
    return {
      sheet: bounds.sheet,
      start: { ...start, [axis]: span[0] },
      end: { ...end, [axis]: span[1] },
    };
  }
  return range;
}

/**
 * The span `start..end` after `delta` indices are inserted (positive) or
 * deleted (negative) at `at`, as inserted and deleted rows change a range:
 * it grows or shrinks, and `null` when every index of it is deleted.
 */
function shifted_span(
  start: number,
  end: number,
  at: number,
  delta: number,
): [number, number] | null {
  if (delta >= 0) return [start >= at ? start + delta : start, end >= at ? end + delta : end];
  const deleted_end = at - delta;
  if (end < at) return [start, end];
  if (start >= deleted_end) return [start + delta, end + delta];
  if (start < at) return [start, end >= deleted_end ? end + delta : at - 1];
  return end >= deleted_end ? [at, end + delta] : null;
}

/**
 * Where `range` is after a shifting move, as the engine moves a reference
 * (`CellMove::shift_fate`): inside the block's columns (rows, for a move
 * along a row), inserting moves everything from the block's first row down
 * and deleting removes the cells between where the block lands and where it
 * starts. A range in deleted cells, or pushed past the sheet's edge, is
 * lost: `null`. A range that also covers a column beside the block, or
 * spans its sheet, keeps its place.
 */
function shift_cell_range(range: Range, move: CellBlockMove): Range | null {
  const bounds = normalizedRange(range);
  const { from, to } = move;
  if (bounds.sheet !== from.sheet) return range;
  const [axis, across] = from.start.col === to.start.col ? AXES[0] : AXES[1];
  const { start, end } = bounds;
  const last = SHEET_LAST[axis];
  if (
    start[across] < from.start[across] ||
    end[across] > from.end[across] ||
    (start[axis] === 0 && end[axis] >= last)
  ) {
    return range;
  }
  const block_start = from.start[axis];
  const landing = to.start[axis];
  const at = Math.min(block_start, landing);
  const span = shifted_span(start[axis], end[axis], at, landing - block_start);
  if (!span || span[0] > last) return null;
  const moved_end = Math.min(span[1], last);
  if (span[0] === start[axis] && moved_end === end[axis]) return range;
  return {
    sheet: bounds.sheet,
    start: { ...start, [axis]: span[0] },
    end: { ...end, [axis]: moved_end },
  };
}

/**
 * The cells a shifting move changes: from where the block starts or lands,
 * whichever is first, to the sheet's edge, in the block's columns (rows,
 * for a move along a row).
 */
function shifted_area(move: CellBlockMove): Range {
  const { from, to } = move;
  const [axis] = from.start.col === to.start.col ? AXES[0] : AXES[1];
  const start = { ...from.start, [axis]: Math.min(from.start[axis], to.start[axis]) };
  const end = { ...from.end, [axis]: SHEET_LAST[axis] };
  return { sheet: from.sheet, start, end };
}
/**
 * The cells a shifting move deletes: those between where the block lands
 * and where it started, when it moves up or left; otherwise `null`.
 */
export function shiftDeletedCells(move: CellBlockMove): Range | null {
  const { from, to } = move;
  if (!move.shift) return null;
  const [axis] = from.start.col === to.start.col ? AXES[0] : AXES[1];
  if (to.start[axis] >= from.start[axis]) return null;
  return {
    sheet: from.sheet,
    start: { ...from.start, [axis]: to.start[axis] },
    end: { ...from.end, [axis]: from.start[axis] - 1 },
  };
}

/** The lists of a sheet that hold items on ranges of cells, which a block move carries. */
export type MovedSheetItems = "notes" | "hyperlinks" | "validationRules" | "conditionalFormats";

/** How `moved_items` reads and moves one kind of item. */
interface ItemKind<T> {
  readonly rangeOf: (item: T) => Range;
  readonly placed: (item: T, range: Range, move: CellBlockMove) => T;
  /**
   * Whether an item that stays goes because the block lands on it. A note
   * or link goes when the block covers any of its cells. A rule goes only
   * when the block covers all of its range: a rule cannot keep part of it.
   */
  readonly replaced: (target: Range, range: Range) => boolean;
}

/**
 * Items of both sheets after the move: an item inside the block moves with
 * it, and an item on the cells it lands on goes. For a move on one sheet,
 * `from_items` and `to_items` are the same list.
 */
function moved_items<T>(
  from_items: readonly T[],
  to_items: readonly T[],
  move: CellBlockMove,
  kind: ItemKind<T>,
): { from: T[]; to: T[] } {
  if (move.shift) {
    // A shift stays on one sheet; each item follows the rule of inserted
    // and deleted cells, and one in deleted cells goes.
    const items: T[] = [];
    for (const item of from_items) {
      const range = kind.rangeOf(item);
      const moved = shift_cell_range(range, move);
      if (moved === range) items.push(item);
      else if (moved) items.push(kind.placed(item, moved, move));
    }
    return { from: items, to: items };
  }
  const moving: T[] = [];
  const kept_from: T[] = [];
  for (const item of from_items) {
    const range = kind.rangeOf(item);
    if (holds_range(move.from, range)) moving.push(kind.placed(item, shifted(range, move), move));
    else if (!kind.replaced(move.to, range)) kept_from.push(item);
  }
  if (move.from.sheet === move.to.sheet) {
    const items = [...kept_from, ...moving];
    return { from: items, to: items };
  }
  const kept_to = to_items.filter((item) => !kind.replaced(move.to, kind.rangeOf(item)));
  return { from: kept_from, to: [...kept_to, ...moving] };
}

const NOTES: ItemKind<CellNote> = {
  rangeOf: (note) => cellRange(note.addr),
  placed: (note, range) => ({ ...note, addr: { sheet: range.sheet, ...range.start } }),
  replaced: meets,
};

const HYPERLINKS: ItemKind<CellHyperlink> = {
  rangeOf: (link) => normalizedRange(link.range),
  placed: (link, range) => ({ ...link, range }),
  replaced: meets,
};

const VALIDATION_RULES: ItemKind<DataValidationRule> = {
  rangeOf: (rule) => normalizedRange(rule.range),
  placed: (rule, range) => ({ ...rule, range }),
  replaced: holds_range,
};

/** Notes of both sheets after the move; see `moved_items`. */
export function movedNotes(
  fromNotes: readonly CellNote[],
  toNotes: readonly CellNote[],
  move: CellBlockMove,
): { from: CellNote[]; to: CellNote[] } {
  return moved_items(fromNotes, toNotes, move, NOTES);
}

/** Hyperlinks of both sheets after the move; see `moved_items`. */
export function movedHyperlinks(
  fromLinks: readonly CellHyperlink[],
  toLinks: readonly CellHyperlink[],
  move: CellBlockMove,
): { from: CellHyperlink[]; to: CellHyperlink[] } {
  return moved_items(fromLinks, toLinks, move, HYPERLINKS);
}

/** Validation rules of both sheets after the move; see `moved_items`. */
export function movedValidationRules(
  fromRules: readonly DataValidationRule[],
  toRules: readonly DataValidationRule[],
  move: CellBlockMove,
): { from: DataValidationRule[]; to: DataValidationRule[] } {
  return moved_items(fromRules, toRules, move, VALIDATION_RULES);
}

/**
 * `rule`'s formulas after the move. A formula is written for the rule's
 * first area's top-left cell, which moves with the block, so its references
 * follow the engine's cut rules as a moved cell's formula does.
 */
function moved_rule_formulas(
  rule: ConditionalFormatRule,
  { from, to, shift }: CellBlockMove,
): ConditionalFormatRule {
  const block = {
    row: from.start.row,
    col: from.start.col,
    rows: from.end.row - from.start.row + 1,
    cols: from.end.col - from.start.col + 1,
  };
  return {
    ...rule,
    when: mapPredicateFormulas(rule.when, (source) =>
      moveFormulaCellRefs(source, block, to.start, shift),
    ),
  };
}

/** A shifting move: each area follows it, and an area in deleted cells goes. */
function shifted_rules(
  rules: readonly ConditionalFormatRule[],
  move: CellBlockMove,
): ConditionalFormatRule[] {
  const shifted_list: ConditionalFormatRule[] = [];
  for (const rule of rules) {
    const areas = ruleAreas(rule).map(normalizedRange);
    const moved = areas.map((area) => shift_cell_range(area, move));
    if (moved.every((area, index) => area === areas[index])) {
      shifted_list.push(rule);
      continue;
    }
    const kept = moved.filter((area): area is Range => area !== null);
    const placed = ruleWithAreas(moved_rule_formulas(rule, move), kept);
    if (placed) shifted_list.push(placed);
  }
  return shifted_list;
}

/**
 * Conditional-format rules of both sheets after the move. Areas inside the
 * block move with it; areas on the cells it lands on go, as the block's own
 * rules take their place; other areas stay. A rule split across sheets
 * keeps its staying areas, and its moving ones become a rule of their own
 * on the target sheet. See `moved_items` for the other items.
 */
export function movedConditionalFormats(
  fromRules: readonly ConditionalFormatRule[],
  toRules: readonly ConditionalFormatRule[],
  move: CellBlockMove,
): { from: ConditionalFormatRule[]; to: ConditionalFormatRule[] } {
  if (move.shift) {
    const rules = shifted_rules(fromRules, move);
    return { from: rules, to: rules };
  }
  const same_sheet = move.from.sheet === move.to.sheet;
  const kept_from: ConditionalFormatRule[] = [];
  const moving: ConditionalFormatRule[] = [];
  for (const rule of fromRules) {
    const areas = ruleAreas(rule).map(normalizedRange);
    const inside = areas.filter((area) => holds_range(move.from, area));
    const outside = areas.filter(
      (area) => !holds_range(move.from, area) && !holds_range(move.to, area),
    );
    if (inside.length === 0) {
      const kept = outside.length === areas.length ? rule : ruleOverAreas(rule, outside);
      if (kept) kept_from.push(kept);
      continue;
    }
    const placed = inside.map((area) => shifted(area, move));
    if (same_sheet) {
      const order = areas.flatMap((area) =>
        holds_range(move.from, area) ? [shifted(area, move)] : outside.includes(area) ? [area] : [],
      );
      const moved = holds_range(move.from, areas[0]!)
        ? ruleWithAreas(moved_rule_formulas(rule, move), order)
        : ruleOverAreas(rule, order);
      if (moved) moving.push(moved);
      continue;
    }
    const stays = ruleOverAreas(rule, outside);
    if (stays) kept_from.push(stays);
    const goes = ruleWithAreas(moved_rule_formulas(ruleOverAreas(rule, inside)!, move), placed);
    if (goes) moving.push(goes);
  }
  if (same_sheet) {
    const rules = [...kept_from, ...moving];
    return { from: rules, to: rules };
  }
  const kept_to: ConditionalFormatRule[] = [];
  for (const rule of toRules) {
    const areas = ruleAreas(rule).map(normalizedRange);
    const left = areas.filter((area) => !holds_range(move.to, area));
    const kept = left.length === areas.length ? rule : ruleOverAreas(rule, left);
    if (kept) kept_to.push(kept);
  }
  return { from: kept_from, to: [...kept_to, ...moving] };
}

function merge_range(sheet: SheetId, merge: MergeRange): Range {
  return {
    sheet,
    start: { row: merge.r0, col: merge.c0 },
    end: { row: merge.r1, col: merge.c1 },
  };
}

/**
 * Merged cells of both sheets after the move, or `null` when the move would
 * cut through a merged cell: one that the source block or the cells it lands
 * on hold only in part ("Cannot change part of a merged cell" in Excel).
 */
export function movedMerges(
  fromSheet: Sheet,
  toSheet: Sheet,
  move: CellBlockMove,
): { from: MergeRange[]; to: MergeRange[] } | null {
  if (move.shift) {
    // A merged cell inside the shifted cells moves whole, one in deleted
    // cells goes, and one the shift would stretch, shrink or split stops it.
    const area = shifted_area(move);
    const size = (range: Range) =>
      `${range.end.row - range.start.row},${range.end.col - range.start.col}`;
    const merges: MergeRange[] = [];
    for (const merge of fromSheet.merges ?? []) {
      const range = merge_range(fromSheet.id, merge);
      if (!meets(area, range)) {
        merges.push(merge);
        continue;
      }
      const moved = shift_cell_range(range, move);
      if (moved === null) continue;
      if (moved === range || size(moved) !== size(range)) return null;
      merges.push({
        ...merge,
        r0: moved.start.row,
        c0: moved.start.col,
        r1: moved.end.row,
        c1: moved.end.col,
      });
    }
    return { from: merges, to: merges };
  }
  const moving: MergeRange[] = [];
  const kept_from: MergeRange[] = [];
  for (const merge of fromSheet.merges ?? []) {
    const range = merge_range(fromSheet.id, merge);
    if (holds_range(move.from, range)) {
      const { start, end } = shifted(range, move);
      moving.push({ ...merge, r0: start.row, c0: start.col, r1: end.row, c1: end.col });
    } else if (meets(move.from, range)) {
      return null;
    } else {
      kept_from.push(merge);
    }
  }

  const keep = (merges: readonly MergeRange[], sheet: SheetId): MergeRange[] | null => {
    const kept: MergeRange[] = [];
    for (const merge of merges) {
      const range = merge_range(sheet, merge);
      if (!meets(move.to, range)) kept.push(merge);
      else if (!holds_range(move.to, range)) return null;
    }
    return kept;
  };
  if (fromSheet === toSheet) {
    const kept = keep(kept_from, fromSheet.id);
    return kept && { from: [...kept, ...moving], to: [...kept, ...moving] };
  }
  const kept_from_sheet = keep(kept_from, fromSheet.id);
  const kept_to = keep(toSheet.merges ?? [], toSheet.id);
  return kept_from_sheet && kept_to && { from: kept_from_sheet, to: [...kept_to, ...moving] };
}
