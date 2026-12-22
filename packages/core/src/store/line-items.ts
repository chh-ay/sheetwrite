import type { LostFormulas } from "@sheetwrite/wasm";

/**
 * What rows and columns carry besides their cells: row heights, merges, notes,
 * hyperlinks, rules, protected ranges and defined names. They follow inserted
 * and deleted rows and columns here, and undo gets back what the edit took.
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
import { mapValidationFormulas } from "../validation-rule.js";
import {
  deleteRemap,
  insertRemap,
  rebaseRangeAxis,
  rebaseRangeItems,
  rebaseRangeSpan,
  remapSpan,
  type SheetAxis,
} from "./ranges.js";

type Remap = (index: number) => number | null;

/** One insert or delete of rows or columns, and where it puts an index. */
export interface LineEdit {
  readonly sheet: SheetId;
  readonly axis: SheetAxis;
  readonly remap: Remap;
  readonly formulas: FormulaAxisEdit;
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
export function rebaseRowMeta(meta: Sheet, remap: (row: number) => number | null): void {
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
export function rebaseNotes(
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
export function rebaseHyperlinks(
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
export function rebaseConditionalFormats(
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
export function rebaseValidationRules(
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

/** A name whose cells the edit deleted stays and reads `#REF!`, as in Excel. */
function name_after(
  name: NamedRangeSnapshot,
  sheet_name: string,
  edit: LineEdit,
): NamedRangeSnapshot {
  if (name.range === undefined) {
    const formula = formulaAfterLines(name.formula, sheet_name, false, edit.axis, edit.formulas);

    return formula === name.formula ? name : { ...name, formula };
  }

  const moved = rebaseRangeAxis(name, edit.sheet, edit.axis, edit.remap);
  if (moved) return moved;

  const { range: _deleted, ...rest } = name;

  return { ...rest, formula: "=#REF!" };
}

/** Moves everything but cells and tables in `workbook` with the edited lines. */
export function followLines(workbook: Workbook, edit: LineEdit): void {
  const { sheet: id, axis, remap, formulas } = edit;
  const sheet = workbook.sheets.find((candidate) => candidate.id === id);
  if (!sheet) return;

  if (axis === "row") rebaseRowMeta(sheet, remap);

  sheet.merges = sheet.merges
    ?.map((merge) => rebaseMerge(merge, axis, remap))
    .filter((merge): merge is MergeRange => merge !== null);

  sheet.conditionalFormats =
    sheet.conditionalFormats &&
    rebaseConditionalFormats(sheet.conditionalFormats, id, axis, remap, formulas);

  sheet.validationRules =
    sheet.validationRules &&
    rebaseValidationRules(sheet.validationRules, id, axis, remap, formulas);

  sheet.protectedRanges =
    sheet.protectedRanges && rebaseRangeItems(sheet.protectedRanges, id, axis, remap);

  sheet.notes = sheet.notes && rebaseNotes(sheet.notes, id, axis, remap);

  if (axis === "row" && sheet.frozenRows) {
    sheet.frozenRows = frozen_count_after(sheet.frozenRows, remap);
  }

  if (axis === "column" && sheet.frozenCols) {
    sheet.frozenCols = frozen_count_after(sheet.frozenCols, remap);
  }

  for (const owner of workbook.sheets) {
    owner.hyperlinks = owner.hyperlinks && rebaseHyperlinks(owner.hyperlinks, id, axis, remap);
  }

  workbook.namedRanges = workbook.namedRanges?.map((name) => name_after(name, sheet.name, edit));
}

/** A workbook whose lists stay as they are: an edit replaces lists, never their items. */
function keep_lists(workbook: Workbook): Workbook {
  return { ...workbook, sheets: workbook.sheets.map((sheet) => ({ ...sheet })) };
}

const same = (one: unknown, other: unknown): boolean =>
  one === other || JSON.stringify(one) === JSON.stringify(other);

/** The items of `before` that `back` does not hold as they were. */
function lost<T>(
  before: readonly T[] | undefined,
  back: readonly T[] | undefined,
  key: (item: T) => string,
): T[] {
  const held = new Map(back?.map((item) => [key(item), item]));

  return (before ?? []).filter((item) => !same(item, held.get(key(item))));
}

const merge_key = (merge: MergeRange): string => `${merge.r0},${merge.c0},${merge.r1},${merge.c1}`;

function lost_merges(before: Sheet, back: Sheet): DocumentOp[] {
  const missing = lost(before.merges, back.merges, merge_key);
  const wrong = lost(back.merges, before.merges, merge_key);

  return [
    ...wrong.map((merge): DocumentOp => ({ op: "removeMerge", sheet: before.id, merge })),
    ...missing.map((merge): DocumentOp => ({ op: "addMerge", sheet: before.id, merge })),
  ];
}

function lost_row_meta(before: Sheet, back: Sheet): DocumentOp[] {
  const rows = new Set([...(before.rowHeights?.keys() ?? []), ...(before.hiddenRows ?? [])]);
  const meta = (sheet: Sheet, row: number) => ({
    height: sheet.rowHeights?.get(row),
    hidden: sheet.hiddenRows?.has(row) || undefined,
  });

  return [...rows]
    .filter((row) => !same(meta(before, row), meta(back, row)))
    .map((row) => ({
      op: "setRowMeta",
      sheet: before.id,
      row,
      meta: defined_only(meta(before, row)),
    }));
}

/** `value` without its undefined members, which an operation cannot carry. */
function defined_only<T extends object>(value: T): T {
  return Object.fromEntries(
    Object.entries(value).filter(([, member]) => member !== undefined),
  ) as T;
}

function lost_sheet_meta(before: Sheet, back: Sheet): DocumentOp[] {
  const patch = defined_only({
    conditionalFormats: same(before.conditionalFormats, back.conditionalFormats)
      ? undefined
      : before.conditionalFormats,
    rowGroups: same(before.rowGroups, back.rowGroups) ? undefined : before.rowGroups,
    frozenRows: before.frozenRows === back.frozenRows ? undefined : before.frozenRows,
    frozenCols: before.frozenCols === back.frozenCols ? undefined : before.frozenCols,
  });

  return Object.keys(patch).length > 0 ? [{ op: "setSheetMeta", sheet: before.id, patch }] : [];
}

function lost_tables(before: Sheet, after: Sheet, back: Sheet, edit: LineEdit): DocumentOp[] {
  return (before.tables ?? []).flatMap((table): DocumentOp[] => {
    const kept = after.tables?.find((candidate) => candidate.id === table.id);
    if (!kept) return [{ op: "addTable", table }];

    const range = rebaseRangeSpan(kept.range, edit.axis, edit.remap);
    const has_its_columns = kept.columns.length >= table.columns.length;
    if (same(range, table.range) && has_its_columns) return [];

    return [
      {
        op: "updateTable",
        sheet: back.id,
        tableId: table.id,
        patch: {
          range: table.range,
          columns: table.columns,
          autoFilter: table.autoFilter ?? null,
          sortState: table.sortState ?? null,
        },
      },
    ];
  });
}

/**
 * The operations that restore what `back` does not. `before` is the workbook
 * before an edit, `after` the one after it, and `undoing` the edit that takes
 * it back. Tables come first, because names and formulas can read them.
 */
function lost_items(before: Workbook, after: Workbook, undoing: LineEdit): DocumentOp[] {
  const back = keep_lists(after);
  followLines(back, undoing);

  const sheet_in = (workbook: Workbook) =>
    workbook.sheets.find((sheet) => sheet.id === undoing.sheet)!;
  const [sheet, sheet_after, sheet_back] = [sheet_in(before), sheet_in(after), sheet_in(back)];
  const id = sheet.id;
  const by_id = (item: { id: string }) => item.id;
  const name_key = (name: NamedRangeSnapshot) => `${name.scope ?? ""}\n${name.name.toLowerCase()}`;

  return [
    ...lost_tables(sheet, sheet_after, sheet_back, undoing),
    ...lost(before.namedRanges, back.namedRanges, name_key).map((name): DocumentOp => ({
      op: "setNamedRange",
      namedRange: name,
    })),
    ...lost_row_meta(sheet, sheet_back),
    ...lost_merges(sheet, sheet_back),
    ...lost_sheet_meta(sheet, sheet_back),
    ...lost(sheet.validationRules, sheet_back.validationRules, by_id).map((rule): DocumentOp => ({
      op: "setValidationRule",
      sheet: id,
      rule,
    })),
    ...lost(sheet.protectedRanges, sheet_back.protectedRanges, by_id).map((range): DocumentOp => ({
      op: "setProtectedRange",
      sheet: id,
      protectedRange: range,
    })),
    ...lost(sheet.notes, sheet_back.notes, (note) => `${note.addr.row},${note.addr.col}`).map(
      (note): DocumentOp => ({ op: "setNote", ...note }),
    ),
    ...before.sheets.flatMap((owner, index) =>
      lost(owner.hyperlinks, back.sheets[index]?.hyperlinks, by_id).map(
        (hyperlink): DocumentOp => ({ op: "setHyperlink", sheet: owner.id, hyperlink }),
      ),
    ),
  ];
}

type LineOperation = Extract<
  DocumentOp,
  { op: "addRows" | "removeRows" | "addColumns" | "removeColumns" }
>;

export function isLineOperation(operation: DocumentOp): operation is LineOperation {
  return (
    operation.op === "addRows" ||
    operation.op === "removeRows" ||
    operation.op === "addColumns" ||
    operation.op === "removeColumns"
  );
}

/** The edit that takes `operation` back. */
function undoing(operation: LineOperation): LineEdit {
  const { sheet, at } = operation;
  const axis = operation.op === "addRows" || operation.op === "removeRows" ? "row" : "column";
  const count = operation.op === "addColumns" ? operation.columns.length : operation.count;
  const inserted = operation.op === "addRows" || operation.op === "addColumns";

  return {
    sheet,
    axis,
    remap: inserted ? deleteRemap(at, count) : insertRemap(at, count),
    formulas: { kind: "shift", at, delta: inserted ? -count : count },
  };
}

/** The fourth number of a cell in `LostFormulas.cells` that holds a formula. */
const NO_TARGET = 0xffff_ffff;

/**
 * What one insert or delete of rows or columns takes from the workbook around
 * its cells. Made before the edit, it gives the operations that undo needs
 * besides the edit back.
 */
export class LineRecord {
  private readonly before: Workbook;
  private readonly formulas: DocumentOp[] = [];

  constructor(workbook: Workbook) {
    this.before = keep_lists(workbook);
  }

  /** `sheets` gives the sheet of each engine handle; a removed sheet has none. */
  addFormulas(lost_formulas: LostFormulas, sheets: readonly SheetId[]): void {
    const cells = lost_formulas.cells();

    for (const [index, src] of lost_formulas.sources().entries()) {
      const [handle, row, col, target_handle, target_row, target_col] = cells.subarray(index * 6);
      const sheet = sheets[handle!];
      if (sheet === undefined) continue;

      const addr = { sheet, row: row!, col: col! };
      const target = sheets[target_handle!];

      if (target_handle === NO_TARGET) {
        this.formulas.push({ op: "set", addr, value: { kind: "formula", src } });
      } else if (target !== undefined) {
        const shown = { sheet: target, row: target_row!, col: target_col! };
        this.formulas.push({ op: "set", addr, value: { kind: "ref", target: shown } });
      }
    }
  }

  /** The operations for `operation`, once `after` is the workbook it left. */
  finish(operation: LineOperation, after: Workbook): DocumentOp[] {
    return [...lost_items(this.before, after, undoing(operation)), ...this.formulas];
  }
}
