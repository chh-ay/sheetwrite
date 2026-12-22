/**
 * The rules that move with a block of cells in a `moveCells` operation, as
 * Excel's Cut and Paste moves them: the block's validation and
 * conditional-format rules go with it and replace those of the cells it lands
 * on. A range elsewhere follows the block by the rule the engine uses for
 * formula references (`moveCellRange`). A shifting move (Excel's Insert or
 * Delete with Shift cells) moves every rule and range by the rule of inserted
 * and deleted cells instead.
 */
import { moveFormulaCellRefs } from "../a1.js";
import {
  mapPredicateFormulas,
  ruleAreas,
  ruleOverAreas,
  ruleWithAreas,
} from "../conditional-format.js";
import { getEngine } from "../engine.js";
import { movedBlock } from "../operation-facts.js";
import type { ConditionalFormatRule } from "../types/cell.js";
import type { Range, SheetId } from "../types/coordinates.js";
import type { DataValidationRule, DocumentOp, NamedRangeSnapshot } from "../types/document.js";
import { nameWithoutCells } from "./line-items.js";
import { normalizedRange } from "./ranges.js";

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
export function moveCellRange(range: Range, move: CellBlockMove): Range | null {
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

/** The lists of a sheet that hold rules on ranges of cells, which a block move carries. */
export type MovedSheetRules = "validationRules" | "conditionalFormats";

/**
 * Validation rules of both sheets after the move: a rule inside the block
 * moves with it, and a rule goes when the block covers all of its range. For a
 * move on one sheet, both lists are the same.
 */
export function movedValidationRules(
  fromRules: readonly DataValidationRule[],
  toRules: readonly DataValidationRule[],
  move: CellBlockMove,
): { from: DataValidationRule[]; to: DataValidationRule[] } {
  if (move.shift) {
    // A shift stays on one sheet.
    const rules: DataValidationRule[] = [];
    for (const rule of fromRules) {
      const range = normalizedRange(rule.range);
      const moved = moveCellRange(range, move);
      if (moved === range) rules.push(rule);
      else if (moved) rules.push({ ...rule, range: moved });
    }

    return { from: rules, to: rules };
  }

  const moving: DataValidationRule[] = [];
  const kept_from: DataValidationRule[] = [];
  for (const rule of fromRules) {
    const range = normalizedRange(rule.range);
    if (holds_range(move.from, range)) moving.push({ ...rule, range: shifted(range, move) });
    else if (!holds_range(move.to, range)) kept_from.push(rule);
  }

  if (move.from.sheet === move.to.sheet) {
    const rules = [...kept_from, ...moving];

    return { from: rules, to: rules };
  }

  const kept_to = toRules.filter((rule) => !holds_range(move.to, normalizedRange(rule.range)));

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
    const moved = areas.map((area) => moveCellRange(area, move));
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

/** A name's range follows as a formula's range does. */
export function movedName(name: NamedRangeSnapshot, move: CellBlockMove): NamedRangeSnapshot {
  if (!name.range) return name;

  const range = moveCellRange(name.range, move);
  if (!range) return nameWithoutCells(name);

  return range === name.range ? name : { ...name, range };
}
