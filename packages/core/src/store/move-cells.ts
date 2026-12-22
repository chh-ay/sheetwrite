/**
 * The rules that move with a block of cells in a `moveCells` operation, as
 * Excel's Cut and Paste moves them: the block's validation and
 * conditional-format rules go with it and replace those of the cells it lands
 * on. A range elsewhere follows the block by the rule the engine uses for
 * formula references (`moved_range`). A shifting move (Excel's Insert or
 * Delete with Shift cells) moves every rule and range by the rule of inserted
 * and deleted cells instead. Notes, links and merges follow in the engine.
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
import type { ConditionalFormatRule } from "../types/cell.js";
import type { MergeRange, Range, SheetId } from "../types/coordinates.js";
import type {
  DataValidationRule,
  DocumentOp,
  NamedRangeSnapshot,
  Sheet,
  Workbook,
} from "../types/document.js";
import { nameWithoutCells } from "./line-items.js";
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
 * sheet's last row or column, but a rule, name or chart source ends there.
 * Null when a shift pushes all of it off the sheet; as in Excel, a name then
 * reads `#REF!` and a rule goes. See {@link pushesOffSheet} for what stops it.
 */
function moved_range(range: Range, move: CellBlockMove): Range | null {
  const after = range_after_move(range, move);
  if (!move.shift || after === null || after === range) return after;

  const { last } = move;
  if (after.start.row > last.row || after.start.col > last.col) return null;
  if (after.end.row <= last.row && after.end.col <= last.col) return after;

  return {
    ...after,
    end: { row: Math.min(after.end.row, last.row), col: Math.min(after.end.col, last.col) },
  };
}

/** Whether a shift would push a whole note, link or merged cell off the sheet, which Excel refuses. */
export function pushesOffSheet(sheet: Sheet, move: CellBlockMove): boolean {
  const { from, to, shift } = move;
  if (!shift || (to.start.row <= from.start.row && to.start.col <= from.start.col)) return false;

  const ranges = [
    ...(sheet.notes ?? []).map(({ addr }) => cellRange(addr)),
    ...(sheet.hyperlinks ?? []).flatMap((link) => link.ranges),
    ...(sheet.merges ?? []).map((merge) => merge_range(sheet.id, merge)),
  ];

  return ranges.some((range) => moved_range(range, move) === null);
}

/** Validation rules of both sheets after the move. For a move on one sheet both lists are the same. */
function moved_validation_rules(
  from_rules: readonly DataValidationRule[],
  to_rules: readonly DataValidationRule[],
  move: CellBlockMove,
): { from: DataValidationRule[]; to: DataValidationRule[] } {
  if (move.shift) {
    // A shift stays on one sheet, and a rule in deleted cells goes.
    const rules: DataValidationRule[] = [];
    for (const rule of from_rules) {
      const range = normalizedRange(rule.range);
      const moved = moved_range(range, move);
      if (moved === range) rules.push(rule);
      else if (moved) rules.push({ ...rule, range: moved });
    }

    return { from: rules, to: rules };
  }

  const moving: DataValidationRule[] = [];
  const kept_from: DataValidationRule[] = [];
  for (const rule of from_rules) {
    const range = normalizedRange(rule.range);
    // The block must cover a whole rule to replace it: a rule can't keep a part.
    if (holds_range(move.from, range)) moving.push({ ...rule, range: shifted(range, move) });
    else if (!holds_range(move.to, range)) kept_from.push(rule);
  }

  if (move.from.sheet === move.to.sheet) {
    const rules = [...kept_from, ...moving];
    return { from: rules, to: rules };
  }

  const kept_to = to_rules.filter((rule) => !holds_range(move.to, normalizedRange(rule.range)));
  return { from: kept_from, to: [...kept_to, ...moving] };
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
 * on the target sheet.
 */
function moved_conditional_formats(
  from_rules: readonly ConditionalFormatRule[],
  to_rules: readonly ConditionalFormatRule[],
  move: CellBlockMove,
): { from: ConditionalFormatRule[]; to: ConditionalFormatRule[] } {
  if (move.shift) {
    const rules = shifted_rules(from_rules, move);
    return { from: rules, to: rules };
  }
  const same_sheet = move.from.sheet === move.to.sheet;
  const kept_from: ConditionalFormatRule[] = [];
  const moving: ConditionalFormatRule[] = [];
  for (const rule of from_rules) {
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
  for (const rule of to_rules) {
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

/** Moves the rules, names and chart sources of `workbook` with the moved cells. */
export function followCells(workbook: Workbook, move: CellBlockMove): void {
  const from = workbook.sheets.find(({ id }) => id === move.from.sheet);
  const to = workbook.sheets.find(({ id }) => id === move.to.sheet);
  if (!from || !to) return;

  const place = <K extends "validationRules" | "conditionalFormats">(
    key: K,
    lists: { from: Sheet[K]; to: Sheet[K] },
  ) => {
    if (from[key] || lists.from?.length) from[key] = lists.from;
    if (to[key] || lists.to?.length) to[key] = lists.to;
  };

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
