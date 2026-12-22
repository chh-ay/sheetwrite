/**
 * Sheet metadata that moves with a block of cells in a `moveCells`
 * operation, as Excel's Cut and Paste moves it: the block's notes,
 * hyperlinks, validation and conditional-format rules and merged cells go
 * with it and replace those of the cells it lands on. A range elsewhere
 * follows the block by the rule the engine uses for formula references
 * (`moved_range`). A shifting move (Excel's Insert or Delete with Shift
 * cells) moves every item and range by the rule of inserted and deleted
 * cells instead, and refuses to cut through a merged
 * cell.
 */
import { moveFormulaCellRefs } from "../a1.js";
import { mapChartSources } from "../chart-definition.js";
import {
  mapPredicateFormulas,
  ruleAreas,
  ruleOverAreas,
  ruleWithAreas,
} from "../conditional-format.js";
import { getEngine } from "../engine.js";
import { movedBlock } from "../operation-facts.js";
import type { CellHyperlink, ConditionalFormatRule } from "../types/cell.js";
import type { MergeRange, Range, SheetId } from "../types/coordinates.js";
import type {
  CellNote,
  DataValidationRule,
  DocumentOp,
  NamedRangeSnapshot,
  Sheet,
  Workbook,
} from "../types/document.js";
import { nameWithoutCells } from "./line-items.js";
import { cellRange, normalizedRange, SHEET_LAST } from "./ranges.js";

export type MoveCellsOperation = Extract<DocumentOp, { op: "moveCells" }>;

/**
 * The normalized source block of a move, the block it lands on, and whether
 * it is Excel's Insert or Delete with Shift cells.
 */
export interface CellBlockMove {
  readonly from: Range;
  readonly to: Range;
  readonly shift: boolean;
  /** The last row and column of the source sheet, past which a shift puts nothing. */
  readonly last: { readonly row: number; readonly col: number };
}

export function cellBlockMove(patch: MoveCellsOperation, workbook: Workbook): CellBlockMove {
  const from = normalizedRange(patch.range);
  const sheet = workbook.sheets.find(({ id }) => id === from.sheet);

  return {
    from,
    to: movedBlock(patch),
    shift: patch.shift === true,
    last: { row: (sheet?.rowCount ?? 0) - 1, col: (sheet?.columns.length ?? 0) - 1 },
  };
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

/** The axis a block moves along, then the axis it must cover the range on. */
const AXES = [
  ["row", "col"],
  ["col", "row"],
] as const;

/**
 * Where `range` is after `move`, by the rule of the engine's formula
 * references; `null` when all its cells were deleted or pasted over, which a
 * formula shows as `#REF!`. Returns `range` itself when it keeps its place.
 */
function range_after_move(range: Range, move: CellBlockMove): Range | null {
  const { from, to, shift } = move;
  if (range.sheet !== from.sheet && range.sheet !== to.sheet) return range;

  const { start, end } = normalizedRange(range);
  const sheet_number = (sheet: SheetId) => (sheet === from.sheet ? 0 : 1);
  const after = getEngine().rangeAfterCellMove(
    Uint32Array.of(sheet_number(range.sheet), start.row, start.col, end.row, end.col),
    Uint32Array.of(
      from.start.row,
      from.start.col,
      from.end.row - from.start.row + 1,
      from.end.col - from.start.col + 1,
      sheet_number(to.sheet),
      to.start.row,
      to.start.col,
    ),
    shift,
  );
  if (after === undefined) return range;
  if (after.length === 0) return null;

  return {
    sheet: after[0] === 0 ? from.sheet : to.sheet,
    start: { row: after[1]!, col: after[2]! },
    end: { row: after[3]!, col: after[4]! },
  };
}

/**
 * `range` after `move`, as the document keeps it: a formula may read past the
 * sheet's last row or column, but a rule, name or note ends there. See
 * {@link pushesOffSheet} for a range that would start past it.
 */
function moved_range(range: Range, move: CellBlockMove): Range | null {
  const after = range_after_move(range, move);
  if (!move.shift || after === null || after === range) return after;

  const { last } = move;
  if (after.end.row <= last.row && after.end.col <= last.col) return after;

  return {
    ...after,
    end: { row: Math.min(after.end.row, last.row), col: Math.min(after.end.col, last.col) },
  };
}

/** Whether a shift would push a note, link, rule, merged cell or named range off the sheet as a whole. */
export function pushesOffSheet(workbook: Workbook, move: CellBlockMove): boolean {
  const { from, to, shift, last } = move;
  if (!shift || (to.start.row <= from.start.row && to.start.col <= from.start.col)) return false;

  const sheet = workbook.sheets.find(({ id }) => id === from.sheet);
  if (!sheet) return false;

  const ranges = [
    ...(sheet.notes ?? []).map(({ addr }) => cellRange(addr)),
    ...(sheet.hyperlinks ?? []).map((link) => link.range),
    ...(sheet.validationRules ?? []).map((rule) => rule.range),
    ...(sheet.conditionalFormats ?? []).flatMap(ruleAreas),
    ...(sheet.merges ?? []).map((merge) => merge_range(sheet.id, merge)),
    ...(workbook.namedRanges ?? []).flatMap(({ range }) =>
      range?.sheet === sheet.id ? [range] : [],
    ),
  ];

  return ranges.some((range) => {
    const after = range_after_move(range, move);
    return after !== null && (after.start.row > last.row || after.start.col > last.col);
  });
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
type MovedSheetItems = "notes" | "hyperlinks" | "validationRules" | "conditionalFormats";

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
      const moved = moved_range(range, move);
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
function moved_notes(
  fromNotes: readonly CellNote[],
  toNotes: readonly CellNote[],
  move: CellBlockMove,
): { from: CellNote[]; to: CellNote[] } {
  return moved_items(fromNotes, toNotes, move, NOTES);
}

/** Hyperlinks of both sheets after the move; see `moved_items`. */
function moved_hyperlinks(
  fromLinks: readonly CellHyperlink[],
  toLinks: readonly CellHyperlink[],
  move: CellBlockMove,
): { from: CellHyperlink[]; to: CellHyperlink[] } {
  return moved_items(fromLinks, toLinks, move, HYPERLINKS);
}

/** Validation rules of both sheets after the move; see `moved_items`. */
function moved_validation_rules(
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
    const moved = areas.map((area) => moved_range(area, move));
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
function moved_conditional_formats(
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

/** A name's range follows as a formula's range does. */
function moved_name(name: NamedRangeSnapshot, move: CellBlockMove): NamedRangeSnapshot {
  if (!name.range) return name;

  const range = moved_range(name.range, move);
  if (!range) return nameWithoutCells(name);

  return range === name.range ? name : { ...name, range };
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
      const moved = moved_range(range, move);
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

/** Moves everything but cells and merged cells in `workbook` with the moved cells. */
function follow_lists(workbook: Workbook, from: Sheet, to: Sheet, move: CellBlockMove): void {
  const place = <K extends MovedSheetItems>(key: K, lists: { from: Sheet[K]; to: Sheet[K] }) => {
    if (from[key] || lists.from?.length) from[key] = lists.from;
    if (to[key] || lists.to?.length) to[key] = lists.to;
  };

  place("notes", moved_notes(from.notes ?? [], to.notes ?? [], move));
  place("hyperlinks", moved_hyperlinks(from.hyperlinks ?? [], to.hyperlinks ?? [], move));
  place(
    "validationRules",
    moved_validation_rules(from.validationRules ?? [], to.validationRules ?? [], move),
  );
  place(
    "conditionalFormats",
    moved_conditional_formats(from.conditionalFormats ?? [], to.conditionalFormats ?? [], move),
  );

  workbook.namedRanges = workbook.namedRanges?.map((name) => moved_name(name, move));

  for (const owner of workbook.sheets) {
    const charts = owner.charts?.map((chart) =>
      mapChartSources(chart, (range) => moved_range(range, move) ?? "#REF!"),
    );
    // A list that stays the same keeps its identity, which the chart layer compares.
    if (charts?.some((chart, index) => chart !== owner.charts?.[index])) owner.charts = charts;
  }
}

/**
 * Moves everything but cells in `workbook` with the moved cells.
 * Merged cells that the move would cut through stay; the store refuses such a
 * move before it calls this.
 */
export function followCells(workbook: Workbook, move: CellBlockMove): void {
  const from = workbook.sheets.find(({ id }) => id === move.from.sheet);
  const to = workbook.sheets.find(({ id }) => id === move.to.sheet);
  if (!from || !to) return;

  const merges = movedMerges(from, to, move);
  if (merges && (from.merges || merges.from.length > 0)) from.merges = merges.from;
  if (merges && (to.merges || merges.to.length > 0)) to.merges = merges.to;

  follow_lists(workbook, from, to, move);
}
