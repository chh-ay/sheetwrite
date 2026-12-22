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
  deleteRemap,
  insertRemap,
  moveRemap,
  rebaseMovedRange,
  rebaseRangeItems,
  rebaseRangeSpan,
  rebaseSheetAutoFilter,
  remapSpan,
  type SheetAxis,
} from "./ranges.js";

type Remap = (index: number) => number | null;

type MovedLines = { readonly from: number; readonly count: number; readonly to: number };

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

function table_after_row_move(table: WorkbookTable, move: MovedLines): WorkbookTable {
  const { start, end } = table.range;
  const place = moveRemap(move.from, move.count, move.to);

  if (tableAllowsRowMove(table, move)) {
    // Rows of the table that move trade places inside it.
    if (meets_part({ start: start.row, end: end.row }, move)) return table;

    const first = place(start.row)!;
    if (first === start.row) return table;

    const last = first + end.row - start.row;
    const range = { ...table.range, start: { ...start, row: first }, end: { ...end, row: last } };
    return { ...table, range };
  }

  // Someone else's move pulled the table apart: it goes on with the rows that stayed.
  const closed = rebaseRangeSpan(table.range, "row", deleteRemap(move.from, move.count));
  const range = closed && rebaseRangeSpan(closed, "row", insertRemap(move.to, move.count));
  if (!range) return table;

  return {
    ...table,
    range,
    headerRow: table.headerRow && place(start.row) === range.start.row,
    totalsRow: table.totalsRow && place(end.row) === range.end.row,
  };
}

/** `table` after a move that keeps its lines together; its columns can change places. */
export function tableAfterMove(table: WorkbookTable, move: LineEdit): WorkbookTable {
  if (move.axis === "row") {
    return move.formulas.kind === "move" ? table_after_row_move(table, move.formulas) : table;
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

/** Whether deleting the rows takes the table's header but not the whole table, which Excel refuses. */
export function losesOnlyItsHeader(
  { headerRow, range }: WorkbookTable,
  { at, count }: { readonly at: number; readonly count: number },
): boolean {
  const { start, end } = range;
  return headerRow && at <= start.row && start.row < at + count && at + count <= end.row;
}

/** `table` after rows were inserted or deleted; null when all of its rows are gone. */
export function tableAfterRows(table: WorkbookTable, remap: Remap): WorkbookTable | null {
  const range = rebaseRangeSpan(table.range, "row", remap);
  if (range === null) return null;

  return {
    ...table,
    range,
    headerRow: table.headerRow && remap(table.range.start.row) !== null,
    totalsRow: table.totalsRow && remap(table.range.end.row) !== null,
  };
}

function same_size(left: MergeRange, right: MergeRange): boolean {
  return left.r1 - left.r0 === right.r1 - right.r0 && left.c1 - left.c0 === right.c1 - right.c0;
}

/** Whether a block of lines holds some of the lines from `start` to `end`, but not all. */
function meets_part(
  { start, end }: { readonly start: number; readonly end: number },
  { from, count }: { readonly from: number; readonly count: number },
): boolean {
  const after = from + count;
  return start < after && from <= end && !(from <= start && end < after);
}

/** Whether a move takes some lines of the merge along but not all, which Excel refuses. */
export function movesPartOfMerge(
  merge: MergeRange,
  axis: SheetAxis,
  move: { readonly from: number; readonly count: number },
): boolean {
  const [start, end] = axis === "row" ? [merge.r0, merge.r1] : [merge.c0, merge.c1];
  return meets_part({ start, end }, move);
}

/**
 * Whether a table keeps exactly its own rows when rows move: they trade places
 * among the rows of data only, and the header and totals rows never move alone.
 */
export function tableAllowsRowMove(
  { range, headerRow, totalsRow }: WorkbookTable,
  { from, count, to }: MovedLines,
): boolean {
  const [start, end] = [range.start.row, range.end.row];
  if (!meets_part({ start, end }, { from, count })) {
    const place = moveRemap(from, count, to);
    return place(end)! - place(start)! === end - start;
  }

  const first_of_data = start + (headerRow ? 1 : 0);
  const last_of_data = end - (totalsRow ? 1 : 0);
  return first_of_data <= Math.min(from, to) && Math.max(from, to) + count - 1 <= last_of_data;
}

/** Moves everything but cells and tables in `workbook` with the edited lines. */
export function followLines(workbook: Workbook, edit: LineEdit): void {
  const { sheet: id, axis, remap, formulas } = edit;
  const sheet = workbook.sheets.find((candidate) => candidate.id === id);
  if (!sheet) return;

  if (axis === "row") rebase_row_meta(sheet, remap);

  sheet.merges = sheet.merges
    ?.map((merge) => {
      const moved = rebaseMerge(merge, axis, remap);
      // A line that lands inside a merged cell takes it apart, as in Excel.
      const is_apart = formulas.kind === "move" && moved && !same_size(moved, merge);
      return is_apart ? null : moved;
    })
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
