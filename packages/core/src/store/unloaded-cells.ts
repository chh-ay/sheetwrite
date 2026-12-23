// `UnloadedCells` is its own type so that no caller can take a cell never read for a blank one.

import type { CellStore } from "@sheetwrite/wasm";

import { rangeA1 } from "../a1.js";
import { LOADING_VALUE } from "../cell-error.js";
import { type RowBand, SparseColumnIntervals } from "../datasource-intervals.js";
import {
  type AxisEditOp,
  cellsReadToApply,
  movedCellBounds,
  patchSheetId,
} from "../operation-facts.js";
import type { Range, SheetId } from "../types/coordinates.js";
import type { DataSourceColumnBand } from "../types/data.js";
import type {
  DocumentOp,
  MutationIssue,
  Sheet,
  SheetSnapshot,
  SnapshotCell,
} from "../types/document.js";
import type { QueryCapability, ResolvedCell } from "../types/store.js";
import {
  cellRange,
  deleteRemap,
  insertRemap,
  moveRemap,
  normalizedRange,
  rangeInSheet,
} from "./ranges.js";
import type { SheetRegistry } from "./sheet-registry.js";
import { CELL_STATE_LOADED_EMPTY, CELL_STATE_UNLOADED } from "./wire-tags.js";

const MAX_UNLOADED_RANGES = 64;

export class UnloadedCells {
  constructor(readonly ranges: readonly Range[]) {}
}

export type UnloadedIssue = Extract<MutationIssue, { kind: "incomplete-data" }>;

export function stillLoading(cells: UnloadedCells): string {
  const [first, ...others] = cells.ranges;
  const named = first === undefined ? "Part of the sheet" : rangeA1(first.start, first.end);
  if (others.length === 0) return `${named} is still loading`;
  return `${named} and ${others.length} more ${others.length === 1 ? "range" : "ranges"} are still loading`;
}

export function unloadedCellsIssue(cells: UnloadedCells, operationIndex: number): UnloadedIssue {
  return {
    kind: "incomplete-data",
    severity: "error",
    operationIndex,
    ranges: cells.ranges.slice(0, MAX_UNLOADED_RANGES),
    message: `${stillLoading(cells)} and can't be changed yet. Try again when the values show.`,
  };
}

class RangeCollector {
  private readonly ranges: Range[] = [];
  private previous: Range[] = [];
  private current: Range[] = [];

  constructor(
    private readonly sheet: SheetId,
    private readonly limit: number,
  ) {}

  get isFull(): boolean {
    return this.ranges.length + this.current.length >= this.limit;
  }

  add(col: number, start: number, end: number): void {
    if (this.isFull) return;
    this.current.push({
      sheet: this.sheet,
      start: { row: start, col },
      end: { row: end - 1, col },
    });
  }

  endColumn(col: number): void {
    const { previous, current } = this;
    const widens =
      current.length > 0 &&
      current.length === previous.length &&
      current.every((range, index) => {
        const left = previous[index];
        return (
          left?.end.col === col - 1 &&
          left.start.row === range.start.row &&
          left.end.row === range.end.row
        );
      });
    if (widens) {
      for (const range of previous) range.end.col = col;
    } else {
      this.ranges.push(...current);
      this.previous = current;
    }
    this.current = [];
  }

  result(): UnloadedCells | null {
    return this.ranges.length === 0 ? null : new UnloadedCells(this.ranges);
  }
}

export class CellLoads {
  private readonly complete = new Set<SheetId>();
  /**
   * Blank cells that are known although the engine cannot say so: in a paged sheet the cells
   * made here that nothing wrote yet, in a dense one every cell a page or an edit brought.
   * `null` when every cell is known.
   */
  private blanks: Map<SheetId, SparseColumnIntervals> | null;

  constructor(
    private wasm: CellStore,
    private readonly sheets: SheetRegistry,
    private readonly paged: boolean,
  ) {
    this.blanks = paged ? new Map() : null;
  }

  replaceEngine(wasm: CellStore): void {
    this.wasm = wasm;
  }

  /** A blank cell of a dense sheet is known only once a page brought it. */
  awaitPages(): void {
    this.blanks ??= new Map(
      this.sheets.workbook.sheets
        .filter((sheet) => !this.complete.has(sheet.id))
        .map((sheet) => [sheet.id, new SparseColumnIntervals()]),
    );
  }

  snapshotLoaded(sheet: SheetId): void {
    this.complete.add(sheet);
  }

  isComplete(sheet: SheetId): boolean {
    return this.complete.has(sheet);
  }

  pageLoaded(
    sheet: SheetId,
    bands: readonly DataSourceColumnBand[],
    start: number,
    end: number,
  ): void {
    const blanks = this.blanks?.get(sheet);
    if (blanks) for (const band of bands) this.written(blanks, band.start, band.end, start, end);
  }

  isUnread(sheet: SheetId, row: number, col: number): boolean {
    const { blanks } = this;
    if (blanks === null || this.complete.has(sheet)) return false;
    const state = this.wasm.cellState(this.sheets.handleOf(sheet), row, col);
    if (state !== CELL_STATE_UNLOADED && (this.paged || state !== CELL_STATE_LOADED_EMPTY)) {
      return false;
    }
    if (
      blanks
        .get(sheet)
        ?.rows(col)
        ?.intersects(row, row + 1)
    )
      return false;
    const meta = this.sheets.find(sheet);
    return meta !== undefined && row < meta.rowCount && col < meta.columns.length;
  }

  known(sheet: SheetId, row: number, col: number, cell: ResolvedCell): ResolvedCell | null {
    // The engine reads an unread cell as its loading text when paged, which a waiting formula also shows, and as blank when dense.
    if (cell.resolved === LOADING_VALUE && cell.error === undefined) {
      const state = this.wasm.cellState(this.sheets.handleOf(sheet), row, col);
      if (state !== CELL_STATE_UNLOADED) return cell;
      return this.isUnread(sheet, row, col) ? null : { resolved: null, style: {} };
    }
    return cell.resolved === null && this.isUnread(sheet, row, col) ? null : cell;
  }

  within(input: Range, limit = MAX_UNLOADED_RANGES): UnloadedCells | null {
    const { sheet, start, end } = normalizedRange(input);
    const { blanks } = this;
    if (blanks === null || this.complete.has(sheet)) return null;
    const handle = this.sheets.handleOf(sheet);
    if (this.paged && this.wasm.rangeFullyLoaded(handle, start.row, start.col, end.row, end.col)) {
      return null;
    }

    const known = blanks.get(sheet);
    const found = new RangeCollector(sheet, limit);
    for (let col = start.col; col <= end.col && !found.isFull; col++) {
      const rows = known?.rows(col);
      if (rows?.covers(start.row, end.row + 1)) {
        found.endColumn(col);
        continue;
      }
      const missing = (from: number, to: number): void => {
        if (from >= to) return;
        if (rows) rows.forEachGap(from, to, (first, last) => found.add(col, first, last));
        else found.add(col, from, to);
      };
      const spans = this.wasm.readSpans(handle, start.row, end.row + 1, col);
      let cursor = start.row;
      for (let index = 0; index < spans.length && !found.isFull; index += 2) {
        missing(cursor, spans[index]!);
        cursor = spans[index + 1]!;
      }
      missing(cursor, end.row + 1);
      found.endColumn(col);
    }
    return found.result();
  }

  inSheet(sheet: Sheet, limit = MAX_UNLOADED_RANGES): UnloadedCells | null {
    if (sheet.rowCount === 0 || sheet.columns.length === 0) return null;
    const end = { row: sheet.rowCount - 1, col: sheet.columns.length - 1 };
    return this.within({ sheet: sheet.id, start: { row: 0, col: 0 }, end }, limit);
  }

  among(
    sheet: SheetId,
    cells: readonly { row: number; col: number }[],
    limit = MAX_UNLOADED_RANGES,
  ): UnloadedCells | null {
    if (this.blanks === null || this.complete.has(sheet)) return null;
    const unread = cells.filter(({ row, col }) => this.isUnread(sheet, row, col));
    unread.sort((left, right) => left.col - right.col || left.row - right.row);
    const found = new RangeCollector(sheet, limit);
    for (let index = 0; index < unread.length && !found.isFull;) {
      const first = unread[index]!;
      let end = first.row + 1;
      while (unread[++index]?.col === first.col && unread[index]!.row <= end) {
        end = unread[index]!.row + 1;
      }
      found.add(first.col, first.row, end);
      if (unread[index]?.col !== first.col) found.endColumn(first.col);
    }
    return found.result();
  }

  /** Why the first of `patches` that needs unread cells is refused. */
  refusal(patches: readonly DocumentOp[]): UnloadedIssue | null {
    for (const [index, patch] of patches.entries()) {
      const cells = this.missing_for(patch);
      if (cells) return unloadedCellsIssue(cells, index);
    }
    return null;
  }

  private missing_for(patch: DocumentOp): UnloadedCells | null {
    const read = cellsReadToApply(patch);
    if (read === "sheet") {
      const id = patchSheetId(patch);
      const sheet = id === null ? undefined : this.sheets.find(id);
      const handle = sheet && this.sheets.handles.get(sheet.id);
      return handle !== undefined && this.wasm.isPaged(handle) ? this.inSheet(sheet!) : null;
    }
    for (const range of read) {
      const sheet = this.sheets.find(range.sheet);
      if (!sheet || !this.sheets.handles.has(range.sheet) || !rangeInSheet(range, sheet)) continue;
      const cells = this.within(range);
      if (cells) return cells;
    }
    return null;
  }

  incompleteQuery(sheet: SheetId): Extract<QueryCapability, { status: "incomplete" }> {
    const meta = this.sheets.sheetMeta(sheet);
    const total_cells = meta.rowCount * meta.columns.length;
    let loaded_cells = total_cells;
    for (const { start, end } of this.inSheet(meta, Number.POSITIVE_INFINITY)?.ranges ?? []) {
      loaded_cells -= (end.row - start.row + 1) * (end.col - start.col + 1);
    }
    return { status: "incomplete", loadedCells: loaded_cells, totalCells: total_cells };
  }

  follow(patch: DocumentOp): void {
    const { blanks } = this;
    if (blanks === null) return;
    switch (patch.op) {
      case "addSheet":
        blanks.set(patch.sheet.id, this.added_sheet_blanks(patch.sheet));
        return;
      case "permuteRows":
        this.follow_moved_cells([normalizedRange(patch.range)]);
        return;
      case "moveCells":
        this.follow_moved_cells(movedCellBounds(patch));
        return;
      case "setRange": {
        const known = blanks.get(patch.range.sheet);
        const { start } = normalizedRange(patch.range);
        if (!known) return;
        for (const [column, runs] of row_runs(patch.cells)) {
          const col = start.col + column;
          for (const rows of runs) {
            this.written(known, col, col + 1, start.row + rows.start, start.row + rows.end);
          }
        }
        return;
      }
      case "set":
      case "setBlock":
      case "restoreBlock":
      case "clearRange": {
        // Clearing writes blank cells that the engine of a paged sheet knows as edits.
        if (patch.op === "clearRange" && (this.paged || patch.contents === false)) return;
        this.blanksWritten(
          patch.op === "set" ? cellRange(patch.addr) : normalizedRange(patch.range),
        );
        return;
      }
      case "addRows":
      case "removeRows":
      case "moveRows":
      case "addColumns":
      case "removeColumns":
      case "moveColumns":
        this.follow_axis_edit(patch);
        return;
      case "setRangeStyle":
      case "setSheetMeta":
      case "updateTable":
      case "setNote":
      case "setColumn":
      case "setRowMeta":
      case "addMerge":
      case "removeMerge":
      case "removeSheet":
      case "renameSheet":
      case "moveSheet":
      case "setSheetVisibility":
      case "addTable":
      case "removeTable":
      case "setValidationRule":
      case "removeValidationRule":
      case "setHyperlink":
      case "removeHyperlink":
      case "setProtectedRange":
      case "removeProtectedRange":
      case "setSpillHolders":
      case "setNamedRange":
      case "removeNamedRange":
      case "setCalculation":
      case "setExternalLinks":
      case "setRelationship":
      case "removeRelationship":
      case "setMeasure":
      case "removeMeasure":
      case "setDateTable":
      case "removeDateTable":
      case "setCalculatedColumn":
      case "removeCalculatedColumn":
      case "setHierarchy":
      case "removeHierarchy":
      case "setQuery":
      case "removeQuery":
      case "setChart":
      case "removeChart":
      case "setPivot":
      case "removePivot":
      case "setSlicer":
      case "removeSlicer":
      case "addMedia":
      case "setPicture":
      case "removePicture":
      case "setDashboardItem":
      case "removeDashboardItem":
        return;
      default:
        patch satisfies never;
    }
  }

  /** Blank cells the engine holds nothing for: what reads or formats them writes them first. */
  madeBlanksReadBy(patch: DocumentOp): Range[] {
    const read = cellsReadToApply(patch);
    return read === "sheet" ? [] : read.flatMap((range) => this.made_blanks(range));
  }

  private made_blanks({ sheet, start, end }: Range): Range[] {
    const known = this.paged ? this.blanks?.get(sheet) : undefined;
    if (!known) return [];
    const made: Range[] = [];
    for (let col = start.col; col <= end.col; col++) {
      for (const rows of known.rows(col)?.intersections(start.row, end.row + 1) ?? []) {
        made.push({ sheet, start: { row: rows.start, col }, end: { row: rows.end - 1, col } });
      }
    }
    return made;
  }

  blanksWritten({ sheet, start, end }: Range): void {
    const known = this.blanks?.get(sheet);
    if (known) this.written(known, start.col, end.col + 1, start.row, end.row + 1);
  }

  forget({ sheet, start, end }: Range): void {
    this.blanks?.get(sheet)?.remove(column_indices(start.col, end.col + 1), start.row, end.row + 1);
    if (this.paged) {
      this.wasm.unloadRange(this.sheets.handleOf(sheet), start.row, start.col, end.row, end.col);
    }
  }

  removeSheet(sheet: SheetId): void {
    this.complete.delete(sheet);
    this.blanks?.delete(sheet);
  }

  clear(): void {
    this.complete.clear();
    this.blanks?.clear();
  }

  private written(
    known: SparseColumnIntervals,
    start_col: number,
    end_col: number,
    start_row: number,
    end_row: number,
  ): void {
    const columns = column_indices(start_col, end_col);
    if (this.paged) known.remove(columns, start_row, end_row);
    else if (!known.covers(start_row, end_row, columns)) known.add(columns, start_row, end_row);
  }

  private added_sheet_blanks(sheet: SheetSnapshot): SparseColumnIntervals {
    const blanks = new SparseColumnIntervals();
    blanks.add(column_indices(0, sheet.columns.length), 0, sheet.rowCount);
    if (!this.paged) return blanks;
    for (const { startRow: start_row, startCol: start_col, cells } of sheet.cells) {
      for (const { rowOffset: row_offset, colOffset: col_offset } of cells) {
        const row = start_row + row_offset;
        blanks.removeColumn(start_col + col_offset, row, row + 1);
      }
    }
    return blanks;
  }

  private follow_axis_edit(patch: AxisEditOp): void {
    const { blanks } = this;
    const { rowCount: row_count, columns } = this.sheets.sheetMeta(patch.sheet);
    let known = blanks?.get(patch.sheet);
    if (!known) {
      known = new SparseColumnIntervals();
      blanks?.set(patch.sheet, known);
    }
    switch (patch.op) {
      case "addRows":
        known.changeRows((rows) => rows.insert(patch.at, patch.count));
        known.add(column_indices(0, columns.length), patch.at, patch.at + patch.count);
        return;
      case "removeRows":
        known.changeRows((rows) => rows.delete(patch.at, patch.count));
        return;
      case "moveRows":
        known.changeRows((rows) => rows.move(patch.from, patch.count, patch.to));
        return;
      case "addColumns":
        known.remapColumns(insertRemap(patch.at, patch.columns.length));
        known.add(column_indices(patch.at, patch.at + patch.columns.length), 0, row_count);
        return;
      case "removeColumns":
        known.remapColumns(deleteRemap(patch.at, patch.count));
        return;
      case "moveColumns":
        known.remapColumns(moveRemap(patch.from, patch.count, patch.to));
        return;
    }
  }

  /** Where any cell of `blocks` was unread, none of their blanks is known any more. */
  private follow_moved_cells(blocks: readonly Range[]): void {
    const { blanks } = this;
    const is_known = ({ sheet, start, end }: Range): boolean =>
      blanks?.get(sheet)?.covers(start.row, end.row + 1, column_indices(start.col, end.col + 1)) ===
      true;
    if (blocks.every(is_known)) return;
    for (const { sheet, start, end } of blocks) {
      blanks?.get(sheet)?.remove(column_indices(start.col, end.col + 1), start.row, end.row + 1);
    }
  }
}

/** The rows of `cells` in runs, by column; cells come row by row. */
function row_runs(cells: readonly SnapshotCell[]): Map<number, RowBand[]> {
  const columns = new Map<number, RowBand[]>();
  for (const { rowOffset: row, colOffset: col } of cells) {
    let runs = columns.get(col);
    if (!runs) columns.set(col, (runs = []));
    const last = runs.at(-1);
    if (last?.end === row) last.end = row + 1;
    else runs.push({ start: row, end: row + 1 });
  }
  return columns;
}

function column_indices(start: number, end: number): number[] {
  return Array.from({ length: end - start }, (_, index) => start + index);
}
