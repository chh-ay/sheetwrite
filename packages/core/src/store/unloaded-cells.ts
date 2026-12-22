// Which cells of a sheet are known. A datasource sheet starts unread and learns
// its cells page by page; a read over cells no page has brought answers
// `UnloadedCells` instead of cells, so no caller can take a cell that was never
// read for a blank one.

import type { CellStore } from "@sheetwrite/wasm";

import { rangeA1 } from "../a1.js";
import { LOADING_VALUE } from "../cell-error.js";
import { SparseColumnIntervals } from "../datasource-intervals.js";
import { type AxisEditOp, movedCellBounds, pivotWrittenRange } from "../operation-facts.js";
import type { Range, SheetId } from "../types/coordinates.js";
import type { DataSourceColumnBand } from "../types/data.js";
import type { DocumentOp, MutationIssue, Sheet, SheetSnapshot } from "../types/document.js";
import type { ResolvedCell } from "../types/store.js";
import { deleteRemap, insertRemap, moveRemap, normalizedRange } from "./ranges.js";
import type { SheetRegistry } from "./sheet-registry.js";
import { CELL_STATE_LOADED_EMPTY, CELL_STATE_UNLOADED } from "./wire-tags.js";

/** The most ranges an answer names; a caller that loads them learns of the rest when it asks again. */
const MAX_UNLOADED_RANGES = 64;

/** The answer of a read over cells that no page has brought yet: where they are, at least one range. */
export class UnloadedCells {
  constructor(readonly ranges: readonly Range[]) {}
}

/** The refusal of an edit that needs cells the datasource has not delivered yet. */
export type UnloadedIssue = Extract<MutationIssue, { kind: "incomplete-data" }>;

/** Which cells wait, as a message starts: `B4 is still loading`. */
export function stillLoading(cells: UnloadedCells): string {
  const [first, ...others] = cells.ranges;
  const named = first === undefined ? "Part of the sheet" : rangeA1(first.start, first.end);
  if (others.length === 0) return `${named} is still loading`;
  return `${named} and ${others.length} more ${others.length === 1 ? "range" : "ranges"} are still loading`;
}

/** Why an edit that needs `cells` is refused, for its caller and for the person at the grid. */
export function unloadedCellsIssue(cells: UnloadedCells, operationIndex: number): UnloadedIssue {
  return {
    kind: "incomplete-data",
    severity: "error",
    operationIndex,
    ranges: [...cells.ranges],
    message: `${stillLoading(cells)} and can't be changed yet. Try again when the values show.`,
  };
}

/** Gathers unread rows column by column; neighboring columns with the same rows become one range. */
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

/** What each sheet of one store knows of its cells, whichever way the sheet is stored. */
export class CellLoads {
  /** Paged sheets a complete snapshot filled: a cell no page holds is blank. */
  private readonly complete = new Set<SheetId>();
  /**
   * Per sheet, the blank cells that are known although the engine cannot say
   * so. The engine keeps which cells of a paged sheet pages brought, so there
   * these are the cells of rows, columns and sheets made here, until something
   * is written over them. In a dense sheet the engine holds a cell that waits
   * for its page as blank, so there these are all cells a page or an edit
   * brought. `null` in a dense store without a datasource: every cell is known.
   */
  private blanks: Map<SheetId, SparseColumnIntervals> | null;

  constructor(
    private wasm: CellStore,
    private readonly sheets: SheetRegistry,
    /** Whether datasource sheets are paged, so that the engine tracks their pages. */
    private readonly paged: boolean,
  ) {
    this.blanks = paged ? new Map() : null;
  }

  replaceEngine(wasm: CellStore): void {
    this.wasm = wasm;
  }

  /** From now on a datasource fills the store: a blank cell of a dense sheet is known only once a page brought it. */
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

  /** Whether no page has brought the cell, so that nothing is known of it. */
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
    // An edit can also write rows that it adds itself.
    const meta = this.sheets.find(sheet);
    return meta !== undefined && row < meta.rowCount && col < meta.columns.length;
  }

  /** The cell read at an address, or `null` when no page has brought it. */
  known(sheet: SheetId, row: number, col: number, cell: ResolvedCell): ResolvedCell | null {
    // The engine reads a cell it has no page for as its loading text, which a
    // formula also shows while it waits, and a dense one as blank.
    if (cell.resolved === LOADING_VALUE && cell.error === undefined) {
      const state = this.wasm.cellState(this.sheets.handleOf(sheet), row, col);
      if (state !== CELL_STATE_UNLOADED) return cell;
      return this.isUnread(sheet, row, col) ? null : { resolved: null, style: {} };
    }
    return cell.resolved === null && this.isUnread(sheet, row, col) ? null : cell;
  }

  /** The unread cells of `input`, at most `limit` ranges, or `null` when every cell is known. */
  within(input: Range, limit = MAX_UNLOADED_RANGES): UnloadedCells | null {
    const { sheet, start, end } = normalizedRange(input);
    const { blanks, paged } = this;
    if (blanks === null || this.complete.has(sheet)) return null;
    const handle = this.sheets.handleOf(sheet);
    if (paged && this.wasm.rangeFullyLoaded(handle, start.row, start.col, end.row, end.col)) {
      return null;
    }

    const known = blanks.get(sheet);
    const found = new RangeCollector(sheet, limit);
    for (let col = start.col; col <= end.col && !found.isFull; col++) {
      const rows = known?.rows(col);
      /** Rows the engine has nothing for; what `blanks` lists of them is known. */
      const missing = (from: number, to: number): void => {
        if (rows) rows.forEachGap(from, to, (first, last) => found.add(col, first, last));
        else found.add(col, from, to);
      };
      if (paged) {
        const spans = this.wasm.loadedSpans(handle, start.row, end.row + 1, col);
        let cursor = start.row;
        for (let index = 0; index + 1 < spans.length; index += 2) {
          const span_start = spans[index] ?? cursor;
          if (span_start > cursor) missing(cursor, span_start);
          cursor = spans[index + 1] ?? cursor;
        }
        if (cursor <= end.row) missing(cursor, end.row + 1);
      } else if (!rows?.covers(start.row, end.row + 1)) {
        this.for_each_blank_run(sheet, col, start.row, end.row + 1, missing);
      }
      found.endColumn(col);
    }
    return found.result();
  }

  /** The unread cells of the whole of `sheet`, or `null` when every cell is known. */
  inSheet(sheet: Sheet, limit = MAX_UNLOADED_RANGES): UnloadedCells | null {
    if (sheet.rowCount === 0 || sheet.columns.length === 0) return null;
    const end = { row: sheet.rowCount - 1, col: sheet.columns.length - 1 };
    return this.within({ sheet: sheet.id, start: { row: 0, col: 0 }, end }, limit);
  }

  /** The unread cells among `cells`, or `null` when every one is known. */
  among(
    sheet: SheetId,
    cells: readonly { row: number; col: number }[],
    limit = MAX_UNLOADED_RANGES,
  ): UnloadedCells | null {
    if (this.blanks === null || this.complete.has(sheet)) return null;
    if (this.paged && this.wasm.isFullyLoaded(this.sheets.handleOf(sheet))) return null;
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

  /** Keep `blanks` in step with an applied operation. */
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
        const { start, end } = normalizedRange(patch.range);
        const columns = column_indices(start.col, end.col + 1);
        if (!known || (!this.paged && known.covers(start.row, end.row + 1, columns))) return;
        // The operation lists its cells; the rest of its range is not written.
        for (const { rowOffset: row_offset, colOffset: col_offset } of patch.cells) {
          const row = start.row + row_offset;
          const col = start.col + col_offset;
          this.written(known, col, col + 1, row, row + 1);
        }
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
      default: {
        // The engine clears no cell of a paged sheet that it holds nothing for.
        if (this.paged && patch.op === "clearRange") return;
        const range = pivotWrittenRange(patch);
        const known = range && blanks.get(range.sheet);
        if (!known) return;
        const { start, end } = normalizedRange(range);
        this.written(known, start.col, end.col + 1, start.row, end.row + 1);
      }
    }
  }

  /**
   * The cells of a paged sheet in `range` that are blank because they were
   * made here. The engine holds none of them, so what reads or formats them
   * writes them first.
   */
  madeBlanks({ sheet, start, end }: Range): Range[] {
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

  /** The engine now holds the cells of `range`, which {@link madeBlanks} listed. */
  blanksWritten({ sheet, start, end }: Range): void {
    const known = this.blanks?.get(sheet);
    if (known) this.written(known, start.col, end.col + 1, start.row, end.row + 1);
  }

  /** Make the cells of `range` unread again, as a rollback of a write over them must. */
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

  /** A page or an edit brought cells: from now on the engine knows them in a paged sheet, and here in a dense one. */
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

  /** The operation carries every cell of the sheet it adds, so the cells it leaves out are blank. */
  private added_sheet_blanks(sheet: SheetSnapshot): SparseColumnIntervals {
    const blanks = new SparseColumnIntervals();
    blanks.add(column_indices(0, sheet.columns.length), 0, sheet.rowCount);
    // In a dense sheet a cell the snapshot fills counts too, for when it is cleared.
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

  /** Cells changed places inside `blocks`: where any was unread, none of their blanks is known. */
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

  /** The runs of blank cells of a dense column; a cell with a value is known. */
  private for_each_blank_run(
    sheet: SheetId,
    col: number,
    start: number,
    end: number,
    visit: (start: number, end: number) => void,
  ): void {
    const handle = this.sheets.handleOf(sheet);
    let run_start = start;
    for (let row = start; row < end; row++) {
      if (this.wasm.cellState(handle, row, col) === CELL_STATE_LOADED_EMPTY) continue;
      if (row > run_start) visit(run_start, row);
      run_start = row + 1;
    }
    if (run_start < end) visit(run_start, end);
  }
}

function column_indices(start: number, end: number): number[] {
  return Array.from({ length: end - start }, (_, index) => start + index);
}
