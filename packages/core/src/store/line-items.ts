/**
 * What rows and columns carry besides their cells: row heights, merges, notes,
 * hyperlinks, rules, protected ranges and defined names. They follow inserted,
 * deleted and moved rows and columns here; `undo-record.ts` gives undo what the
 * edit took.
 */
import { type FormulaAxisEdit, formulaAfterLines, remapFormulaA1Refs } from "../a1.js";
import { ruleThroughEdit } from "../conditional-format.js";
import type { CellHyperlink, ConditionalFormatRule } from "../types/cell.js";
import type { MergeRange, Range, SheetId } from "../types/coordinates.js";
import type {
  DataValidationRule,
  DocumentOp,
  NamedRangeSnapshot,
  RowGroup,
  Sheet,
  Workbook,
} from "../types/document.js";
import type { WorkbookTable } from "../types/table.js";
import { mapValidationFormulas } from "../validation-rule.js";
import { remapWorkbookTableRuleColumns } from "../workbook-table.js";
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
export function rangeAfterLines(
  range: Range,
  { sheet, axis, remap, formulas }: LineEdit,
): Range | null {
  if (range.sheet !== sheet) return range;

  return formulas.kind === "move"
    ? rebaseMovedRange(range, axis, { sheet, ...formulas })
    : rebaseRangeSpan(range, axis, remap);
}

function rebase_hyperlink_axis(
  hyperlink: CellHyperlink,
  edited_sheet: SheetId,
  axis: SheetAxis,
  remap: (index: number) => number | null,
): CellHyperlink | null {
  const rebase_range = (range: Range): Range | null =>
    range.sheet === edited_sheet ? rebaseRangeSpan(range, axis, remap) : range;

  const range = rebase_range(hyperlink.range);
  if (!range) return null;
  if (hyperlink.target.kind === "external") {
    return range === hyperlink.range ? hyperlink : { ...hyperlink, range };
  }

  const target_range = rebase_range(hyperlink.target.range);
  if (!target_range) return null;
  return {
    ...hyperlink,
    range,
    target:
      target_range === hyperlink.target.range
        ? hyperlink.target
        : { kind: "internal", range: target_range },
  };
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

/** `merge` after the edit; null when none of its cells, or only one, is left. */
export function rebaseMerge(merge: MergeRange, axis: SheetAxis, remap: Remap): MergeRange | null {
  const rows = axis === "row" ? remapSpan(merge.r0, merge.r1, remap) : [merge.r0, merge.r1];
  const columns = axis === "column" ? remapSpan(merge.c0, merge.c1, remap) : [merge.c0, merge.c1];
  if (!rows || !columns) return null;

  const [r0, r1] = [rows[0]!, rows[1]!];
  const [c0, c1] = [columns[0]!, columns[1]!];

  return r0 === r1 && c0 === c1 ? null : { ...merge, r0, c0, r1, c1 };
}

/** Frozen rows or columns after an axis edit: up to the last frozen index that survives. */
function frozen_count_after(count: number, remap: (index: number) => number | null): number {
  const boundary = remapSpan(0, count - 1, remap);
  return boundary ? boundary[1] + 1 : 0;
}

/** Notes on `sheet` moved along `axis`; a note whose cell is removed is dropped. */
function rebase_notes(
  notes: NonNullable<Sheet["notes"]>,
  sheet: SheetId,
  axis: SheetAxis,
  remap: (index: number) => number | null,
): NonNullable<Sheet["notes"]> {
  const key = axis === "row" ? "row" : "col";
  const rebased: NonNullable<Sheet["notes"]> = [];
  for (const note of notes) {
    if (note.addr.sheet !== sheet) {
      rebased.push(note);
      continue;
    }

    const index = remap(note.addr[key]);
    if (index !== null) rebased.push({ ...note, addr: { ...note.addr, [key]: index } });
  }
  return rebased;
}

/** Hyperlinks rebased with `rebase_hyperlink_axis`, dropping the removed ones. */
function rebase_hyperlinks(
  hyperlinks: readonly CellHyperlink[],
  sheet: SheetId,
  axis: SheetAxis,
  remap: (index: number) => number | null,
): CellHyperlink[] {
  return hyperlinks
    .map((hyperlink) => rebase_hyperlink_axis(hyperlink, sheet, axis, remap))
    .filter((hyperlink): hyperlink is CellHyperlink => hyperlink !== null);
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

  const range = rangeAfterLines(name.range, edit);
  if (range === null) return nameWithoutCells(name);

  return range === name.range ? name : { ...name, range };
}

/** A move leaves the frozen lines and the AutoFilter's header where they are. */
function follow_sheet_settings(sheet: Sheet, edit: LineEdit): void {
  const { axis, remap } = edit;

  if (edit.formulas.kind === "move") {
    const filtered = sheet.autoFilter && rangeAfterLines(sheet.autoFilter.range, edit);
    if (filtered) sheet.autoFilter = { range: filtered };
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

/** `table` after a move that keeps its lines together; its columns can change places. */
export function tableAfterMove(table: WorkbookTable, move: LineEdit): WorkbookTable {
  if (move.axis === "row") {
    const range = rangeAfterLines(table.range, move);
    return range === null || range === table.range ? table : { ...table, range };
  }

  const { start } = table.range;
  const placed = table.columns.map((column, offset) => ({
    column,
    col: move.remap(start.col + offset) ?? start.col + offset,
  }));
  if (placed.every(({ col }, offset) => col === start.col + offset)) return table;

  placed.sort((left, right) => left.col - right.col);
  const first = placed[0]!.col;
  const last = placed.at(-1)!.col;

  const { autoFilter: _filter, sortState: _sort, ...rest } = table;
  return {
    ...rest,
    columns: placed.map(({ column }) => column),
    range: {
      ...table.range,
      start: { ...start, col: first },
      end: { ...table.range.end, col: last },
    },
    ...remapWorkbookTableRuleColumns(table, move.remap, first, last),
  };
}

/** Moves everything but cells and tables in `workbook` with the edited lines. */
export function followLines(workbook: Workbook, edit: LineEdit): void {
  const { sheet: id, axis, remap, formulas } = edit;
  const sheet = workbook.sheets.find((candidate) => candidate.id === id);
  if (!sheet) return;

  if (axis === "row") rebase_row_meta(sheet, remap);

  sheet.merges = sheet.merges
    ?.map((merge) => rebaseMerge(merge, axis, remap))
    .filter((merge): merge is MergeRange => merge !== null);

  sheet.conditionalFormats =
    sheet.conditionalFormats &&
    rebase_conditional_formats(sheet.conditionalFormats, id, axis, remap, formulas);

  sheet.validationRules =
    sheet.validationRules &&
    rebase_validation_rules(sheet.validationRules, id, axis, remap, formulas);

  sheet.protectedRanges =
    sheet.protectedRanges && rebaseRangeItems(sheet.protectedRanges, id, axis, remap);

  sheet.notes = sheet.notes && rebase_notes(sheet.notes, id, axis, remap);

  follow_sheet_settings(sheet, edit);

  for (const owner of workbook.sheets) {
    owner.hyperlinks = owner.hyperlinks && rebase_hyperlinks(owner.hyperlinks, id, axis, remap);
  }

  workbook.namedRanges = workbook.namedRanges?.map((name) => name_after(name, sheet.name, edit));
}
