/**
 * What rows and columns carry besides their cells: row heights, rules and
 * defined names. They follow inserted, deleted and moved rows and columns here;
 * `undo-record.ts` gives undo what the edit took. Tables, notes, hyperlinks, merges
 * and protected ranges follow in the engine, see `sheet-objects.slop.ts`.
 */
import { type FormulaAxisEdit, formulaAfterLines, remapFormulaA1Refs } from "../a1.js";
import { ruleThroughEdit } from "../conditional-format.js";
import type { ConditionalFormatRule } from "../types/cell.js";
import type { Range, SheetId } from "../types/coordinates.js";
import type {
  DataValidationRule,
  DocumentOp,
  NamedRangeSnapshot,
  RowGroup,
  Sheet,
  Workbook,
} from "../types/document.js";
import type { WorkbookTableXmlElement } from "../types/table.js";
import { mapValidationFormulas } from "../validation-rule.js";
import {
  moveRemap,
  rebaseMovedRange,
  rebaseRangeItems,
  rebaseRangeSpan,
  rebaseSheetAutoFilter,
  remapSpan,
  type SheetAxis,
} from "./ranges.js";

type Remap = (index: number) => number | null;

export type MoveLinesOperation = Extract<DocumentOp, { op: "moveRows" | "moveColumns" }>;

/** One insert, delete or move of rows or columns, and where it puts an index. */
export interface LineEdit {
  readonly sheet: SheetId;
  readonly axis: SheetAxis;
  readonly remap: Remap;
  readonly formulas: FormulaAxisEdit;
}

export function lineMove({ op, sheet, from, count, to }: MoveLinesOperation): LineEdit {
  return {
    sheet,
    axis: op === "moveRows" ? "row" : "column",
    remap: moveRemap(from, count, to),
    formulas: { kind: "move", from, count, to },
  };
}

/** `range` after the edit, as a formula's range changes; null when none of it is left. */
function range_after_lines(range: Range, { sheet, axis, remap, formulas }: LineEdit): Range | null {
  if (range.sheet !== sheet) return range;

  return formulas.kind === "move"
    ? rebaseMovedRange(range, axis, { sheet, ...formulas })
    : rebaseRangeSpan(range, axis, remap);
}

/** Row heights, hidden rows and row groups after a row insert or delete. */
function rebase_row_meta(meta: Sheet, remap: (row: number) => number | null): void {
  if (meta.rowHeights) {
    const next = new Map<number, number>();
    for (const [row, height] of meta.rowHeights) {
      const mapped = remap(row);
      if (mapped !== null) next.set(mapped, height);
    }

    meta.rowHeights = next;
  }

  if (meta.hiddenRows) {
    const next = new Set<number>();
    for (const row of meta.hiddenRows) {
      const mapped = remap(row);
      if (mapped !== null) next.add(mapped);
    }

    meta.hiddenRows = next;
  }

  meta.rowGroups = meta.rowGroups
    ?.map((group) => {
      const span = remapSpan(group.start, group.end, remap);
      return span ? { ...group, start: span[0], end: span[1] } : null;
    })
    .filter((group): group is RowGroup => group !== null);
}

/** Frozen rows or columns after an axis edit: up to the last frozen index that survives. */
function frozen_count_after(count: number, remap: (index: number) => number | null): number {
  const boundary = remapSpan(0, count - 1, remap);
  return boundary ? boundary[1] + 1 : 0;
}

/**
 * Carry the conditional formats of `edited_sheet` through a row or column
 * edit: each area moves with `remap` and each formula rule's references
 * follow `formula_edit`. An area the edit removes goes, and a rule with no
 * area left is dropped.
 */
function rebase_conditional_formats(
  rules: readonly ConditionalFormatRule[],
  edited_sheet: SheetId,
  axis: SheetAxis,
  remap: (index: number) => number | null,
  formula_edit: FormulaAxisEdit,
): ConditionalFormatRule[] {
  const rebased: ConditionalFormatRule[] = [];
  for (const rule of rules) {
    if (rule.range.sheet !== edited_sheet) {
      rebased.push(rule);
      continue;
    }
    const moved = ruleThroughEdit(
      rule,
      (area) => rebaseRangeSpan(area, axis, remap),
      (source) => remapFormulaA1Refs(source, axis, formula_edit),
    );
    if (moved) rebased.push(moved);
  }
  return rebased;
}

/**
 * Validation rules after a row or column edit on `edited_sheet`: their ranges
 * follow it, and so do the references of their formulas.
 */
function rebase_validation_rules(
  rules: readonly DataValidationRule[],
  edited_sheet: SheetId,
  axis: SheetAxis,
  remap: (index: number) => number | null,
  formula_edit: FormulaAxisEdit,
): DataValidationRule[] {
  return rebaseRangeItems(rules, edited_sheet, axis, remap).map((rule) =>
    rule.range.sheet === edited_sheet
      ? {
          ...rule,
          condition: mapValidationFormulas(rule.condition, (formula) =>
            remapFormulaA1Refs(formula, axis, formula_edit),
          ),
        }
      : rule,
  );
}

/** A name whose cells an edit took stays and reads `#REF!`, as in Excel. */
export function nameWithoutCells({
  range: _taken,
  ...name
}: NamedRangeSnapshot): NamedRangeSnapshot {
  return { ...name, formula: "=#REF!" };
}

function name_after(
  name: NamedRangeSnapshot,
  sheet_name: string,
  edit: LineEdit,
): NamedRangeSnapshot {
  if (name.range === undefined) {
    const formula = formulaAfterLines(name.formula, sheet_name, false, edit.axis, edit.formulas);

    return formula === name.formula ? name : { ...name, formula };
  }

  const range = range_after_lines(name.range, edit);
  if (range === null) return nameWithoutCells(name);

  return range === name.range ? name : { ...name, range };
}

/** A kept sort whose cells an edit took reads `#REF!`, and export leaves it out with a warning. */
function sort_after_lines(
  rule: WorkbookTableXmlElement,
  { axis, formulas }: LineEdit,
): WorkbookTableXmlElement {
  const follow = (element: WorkbookTableXmlElement): WorkbookTableXmlElement => {
    const { ref } = element.attributes;
    const moved = ref && { ref: remapFormulaA1Refs(`=${ref}`, axis, formulas).slice(1) };
    return {
      ...element,
      attributes: { ...element.attributes, ...moved },
      children: element.children.map(follow),
    };
  };
  return follow(rule);
}

/** A move leaves the frozen lines and the AutoFilter's header where they are. */
function follow_sheet_settings(sheet: Sheet, edit: LineEdit): void {
  const { axis, remap } = edit;

  const sort_state = sheet.autoFilter?.sortState;
  if (sheet.autoFilter && sort_state) {
    sheet.autoFilter = { ...sheet.autoFilter, sortState: sort_after_lines(sort_state, edit) };
  }

  if (edit.formulas.kind === "move") {
    const filtered = sheet.autoFilter && range_after_lines(sheet.autoFilter.range, edit);
    if (filtered) sheet.autoFilter = { ...sheet.autoFilter, range: filtered };
    return;
  }

  rebaseSheetAutoFilter(sheet, axis, remap);

  if (axis === "row" && sheet.frozenRows) {
    sheet.frozenRows = frozen_count_after(sheet.frozenRows, remap);
  }

  if (axis === "column" && sheet.frozenCols) {
    sheet.frozenCols = frozen_count_after(sheet.frozenCols, remap);
  }
}

/** Moves everything but cells and tables in `workbook` with the edited lines. */
export function followLines(workbook: Workbook, edit: LineEdit): void {
  const { sheet: id, axis, remap, formulas } = edit;
  const sheet = workbook.sheets.find((candidate) => candidate.id === id);
  if (!sheet) return;

  if (axis === "row") rebase_row_meta(sheet, remap);

  sheet.conditionalFormats =
    sheet.conditionalFormats &&
    rebase_conditional_formats(sheet.conditionalFormats, id, axis, remap, formulas);

  sheet.validationRules =
    sheet.validationRules &&
    rebase_validation_rules(sheet.validationRules, id, axis, remap, formulas);

  follow_sheet_settings(sheet, edit);

  workbook.namedRanges = workbook.namedRanges?.map((name) => name_after(name, sheet.name, edit));
}
