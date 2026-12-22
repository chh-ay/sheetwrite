/**
 * What an edit that moves cells takes from the workbook besides the cells:
 * notes it deletes, rules it shortens, names it breaks. The record takes the
 * edit back on a copy of the lists and compares it with the workbook before.
 */
import type { LostFormulas } from "@sheetwrite/wasm";

import { axisResize, isResizeOperation, type ResizeOperation } from "../axis-resize.js";
import type { MergeRange, Range, SheetId } from "../types/coordinates.js";
import type { DocumentOp, NamedRangeSnapshot, Sheet, Workbook } from "../types/document.js";
import type { WorkbookTable } from "../types/table.js";
import {
  followLines,
  type LineEdit,
  lineMove,
  type MoveLinesOperation,
  rangeAfterLines,
} from "./line-items.js";
import { cellBlockMove, followCells, type MoveCellsOperation } from "./move-cells.js";
import { deleteRemap, insertRemap } from "./ranges.js";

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

function lost_sheet_meta(before: Sheet, back: Sheet, undoing: LineEdit | null): DocumentOp[] {
  // The inverse of a delete restores the filter itself, with the rows that it hid.
  const filter_is_lost =
    undoing?.formulas.kind === "move" && !same(before.autoFilter, back.autoFilter);

  const patch = defined_only({
    autoFilter: filter_is_lost ? before.autoFilter : undefined,
    filters: filter_is_lost ? (before.filters ?? []) : undefined,
    conditionalFormats: same(before.conditionalFormats, back.conditionalFormats)
      ? undefined
      : before.conditionalFormats,
    rowGroups: same(before.rowGroups, back.rowGroups) ? undefined : before.rowGroups,
    frozenRows: before.frozenRows === back.frozenRows ? undefined : before.frozenRows,
    frozenCols: before.frozenCols === back.frozenCols ? undefined : before.frozenCols,
  });

  return Object.keys(patch).length > 0 ? [{ op: "setSheetMeta", sheet: before.id, patch }] : [];
}

function lost_tables(before: Sheet, after: Sheet, edit: LineEdit): DocumentOp[] {
  return (before.tables ?? []).flatMap((table): DocumentOp[] => {
    const kept = after.tables?.find((candidate) => candidate.id === table.id);
    if (!kept) return [{ op: "addTable", table }];

    const range = rangeAfterLines(kept.range, edit);
    const has_its_columns = kept.columns.length >= table.columns.length;
    if (same(range, table.range) && has_its_columns) return [];

    return [
      {
        op: "updateTable",
        sheet: before.id,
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

/** The operations that restore what `back`, a sheet with its edit taken back, does not hold. */
function lost_in_sheet(before: Sheet, back: Sheet, undoing: LineEdit | null): DocumentOp[] {
  const { id } = before;
  const by_id = (item: { id: string }) => item.id;

  return [
    ...lost_row_meta(before, back),
    ...lost_merges(before, back),
    ...lost_sheet_meta(before, back, undoing),
    ...lost(before.validationRules, back.validationRules, by_id).map((rule): DocumentOp => ({
      op: "setValidationRule",
      sheet: id,
      rule,
    })),
    ...lost(before.protectedRanges, back.protectedRanges, by_id).map((range): DocumentOp => ({
      op: "setProtectedRange",
      sheet: id,
      protectedRange: range,
    })),
    ...lost(before.notes, back.notes, (note) => `${note.addr.row},${note.addr.col}`).map(
      (note): DocumentOp => ({ op: "setNote", ...note }),
    ),
  ];
}

/** The same for the workbook: its names, the sheets of the edit, and links, which any sheet can hold. */
function lost_items(
  before: Workbook,
  back: Workbook,
  sheets: ReadonlySet<SheetId>,
  undoing: LineEdit | null,
): DocumentOp[] {
  const name_key = (name: NamedRangeSnapshot) => `${name.scope ?? ""}\n${name.name.toLowerCase()}`;
  const pairs = before.sheets.map((sheet, index) => [sheet, back.sheets[index]!] as const);

  return [
    ...lost(before.namedRanges, back.namedRanges, name_key).map((name): DocumentOp => ({
      op: "setNamedRange",
      namedRange: name,
    })),
    ...pairs
      .filter(([sheet]) => sheets.has(sheet.id))
      .flatMap(([sheet, sheet_back]) => lost_in_sheet(sheet, sheet_back, undoing)),
    ...pairs.flatMap(([owner, owner_back]) =>
      lost(owner.hyperlinks, owner_back.hyperlinks, (link) => link.id).map(
        (hyperlink): DocumentOp => ({ op: "setHyperlink", sheet: owner.id, hyperlink }),
      ),
    ),
  ];
}

/** Tables come first, because names and formulas can read them. */
function lost_with_lines(before: Workbook, after: Workbook, undoing: LineEdit): DocumentOp[] {
  const back = keep_lists(after);
  followLines(back, undoing);

  const index = before.sheets.findIndex(({ id }) => id === undoing.sheet);
  const [sheet, sheet_after] = [before.sheets[index]!, after.sheets[index]!];

  return [
    ...lost_tables(sheet, sheet_after, undoing),
    ...lost_items(before, back, new Set([undoing.sheet]), undoing),
  ];
}

function lost_with_cells(
  before: Workbook,
  after: Workbook,
  operation: MoveCellsOperation,
): DocumentOp[] {
  const { from, to } = cellBlockMove(operation, before);
  const move_back = { ...operation, range: to, to: { sheet: from.sheet, ...from.start } };
  const back = keep_lists(after);
  followCells(back, cellBlockMove(move_back, back));

  // Only the engine can move a name's formula with cells; `moveLosses` gives those names.
  const ranges = (names: Workbook["namedRanges"]) => names?.filter((name) => name.range);
  const [ranges_before, ranges_back] = [before, back].map((workbook) => ({
    ...workbook,
    namedRanges: ranges(workbook.namedRanges),
  }));

  return [
    ...lost_items(ranges_before!, ranges_back!, new Set([from.sheet, to.sheet]), null),
    ...before.sheets.flatMap((owner, index) =>
      lost(owner.charts, back.sheets[index]?.charts, ({ id }) => id).map((chart): DocumentOp => ({
        op: "setChart",
        sheet: owner.id,
        chart,
      })),
    ),
  ];
}

/** An edit of whole rows or columns. */
type LineOperation = ResizeOperation | MoveLinesOperation;

/** An edit that moves cells, whose undo needs an {@link UndoRecord}. */
export type RecordedOperation = LineOperation | MoveCellsOperation;

export function isRecorded(operation: DocumentOp): operation is RecordedOperation {
  return (
    isResizeOperation(operation) ||
    operation.op === "moveRows" ||
    operation.op === "moveColumns" ||
    operation.op === "moveCells"
  );
}

/** The edit that takes `operation` back. */
function undoing(operation: LineOperation): LineEdit {
  if (!isResizeOperation(operation)) {
    return lineMove({ ...operation, from: operation.to, to: operation.from });
  }

  const { sheet, axis, at, delta } = axisResize(operation);

  return {
    sheet,
    axis: axis === "row" ? "row" : "column",
    remap: delta > 0 ? deleteRemap(at, delta) : insertRemap(at, -delta),
    // At the sheet's end no formula changes.
    formulas: { kind: "shift", at, delta: operation.atEnd ? 0 : -delta },
  };
}

/**
 * What one edit that moves cells takes from the workbook around those cells. Made before the edit, it gives the operations that undo needs
 * besides the edit back.
 */
export class UndoRecord {
  private readonly before: Workbook;
  private readonly formulas: DocumentOp[] = [];

  constructor(workbook: Workbook) {
    this.before = keep_lists(workbook);
  }

  /** `sheets` gives the sheet of each engine handle; a removed sheet has none. */
  addFormulas(lost_formulas: LostFormulas, sheets: readonly SheetId[]): void {
    const cells = lost_formulas.cells();

    for (const [index, src] of lost_formulas.sources().entries()) {
      const [handle, row, col] = cells.subarray(index * 3);
      const sheet = sheets[handle!];
      if (sheet === undefined) continue;

      const addr = { sheet, row: row!, col: col! };
      this.formulas.push({ op: "set", addr, value: { kind: "formula", src } });
    }
  }

  /** The operations for `operation`, once `after` is the workbook it left. */
  finish(operation: RecordedOperation, after: Workbook): DocumentOp[] {
    const lost_around =
      operation.op === "moveCells"
        ? lost_with_cells(this.before, after, operation)
        : lost_with_lines(this.before, after, undoing(operation));

    return [...lost_around, ...this.formulas];
  }
}

/** `range` over every place its rows have after the move, which keeps them together. */
function with_all_rows(range: Range, remap: LineEdit["remap"]): Range {
  let first = Number.POSITIVE_INFINITY;
  let last = Number.NEGATIVE_INFINITY;
  for (let row = range.start.row; row <= range.end.row; row++) {
    const moved = remap(row) ?? row;
    first = Math.min(first, moved);
    last = Math.max(last, moved);
  }

  return {
    ...range,
    start: { ...range.start, row: first },
    end: { ...range.end, row: last },
  };
}

/**
 * What has to apply before the move back: a table that lost a row at its edge
 * takes it again. Without that row, the move back would split the table.
 */
export function tablesBeforeMoveBack(
  tables: readonly WorkbookTable[],
  operation: MoveLinesOperation,
): DocumentOp[] {
  const move = lineMove(operation);
  if (move.axis === "column") return [];

  return tables.flatMap((table): DocumentOp[] => {
    const whole = with_all_rows(table.range, move.remap);
    if (same(rangeAfterLines(table.range, move), whole)) return [];

    return [{ op: "updateTable", sheet: move.sheet, tableId: table.id, patch: { range: whole } }];
  });
}
