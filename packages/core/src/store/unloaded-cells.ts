// Which cells of a sheet are known. A datasource sheet starts unread and learns
// its cells page by page; a read over cells no page has brought answers
// `UnloadedCells` instead of cells, so no caller can take a cell that was never
// read for a blank one.

import type { CellStore } from "@sheetwrite/wasm";

import { rangeA1 } from "../a1.js";
import { LOADING_VALUE } from "../cell-error.js";
import { SparseColumnIntervals } from "../datasource-intervals.js";
import { movedCellBounds } from "../operation-facts.js";
import type { Range, SheetId } from "../types/coordinates.js";
import type { DataSourceColumnBand } from "../types/data.js";
import type { DocumentOp, MutationIssue, Sheet } from "../types/document.js";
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
   * Per dense sheet of a store with a datasource, the cells pages brought. The
   * engine keeps this for paged sheets. `null` without a datasource: every
   * cell of a dense sheet is then known.
   */
  private dense: Map<SheetId, SparseColumnIntervals> | null = null;

  constructor(
    private wasm: CellStore,
    private readonly sheets: SheetRegistry,
  ) {}

  replaceEngine(wasm: CellStore): void {
    this.wasm = wasm;
  }

  /** From now on a datasource fills the dense sheets: a blank cell is known only once a page brought it. */
  awaitPages(): void {
    this.dense ??= new Map(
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
    const loaded = this.dense?.get(sheet);
    if (!loaded) return;
    for (const band of bands) loaded.add(column_indices(band.start, band.end), start, end);
  }

  /** Whether no page has brought the cell, so that nothing is known of it. */
  isUnread(sheet: SheetId, row: number, col: number): boolean {
    const state = this.wasm.cellState(this.sheets.handleOf(sheet), row, col);
    if (state === CELL_STATE_UNLOADED)
      return !this.complete.has(sheet) && this.holds(sheet, row, col);
    if (state !== CELL_STATE_LOADED_EMPTY) return false;
    const loaded = this.dense?.get(sheet);
    return loaded !== undefined && loaded.rows(col)?.intersects(row, row + 1) !== true;
  }

  /** The cell read at an address, or `null` when no page has brought it. */
  known(sheet: SheetId, row: number, col: number, cell: ResolvedCell): ResolvedCell | null {
    // The engine reads a cell it has no page for as its loading text, which a
    // formula also shows while it waits, and a dense one as blank.
    if (cell.resolved === LOADING_VALUE && cell.error === undefined) {
      const state = this.wasm.cellState(this.sheets.handleOf(sheet), row, col);
      if (state !== CELL_STATE_UNLOADED) return cell;
      return this.complete.has(sheet) ? { resolved: null, style: {} } : null;
    }
    const may_be_unread = cell.resolved === null && this.dense?.has(sheet);
    return may_be_unread && this.isUnread(sheet, row, col) ? null : cell;
  }

  /** The unread cells of `input`, at most `limit` ranges, or `null` when every cell is known. */
  within(input: Range, limit = MAX_UNLOADED_RANGES): UnloadedCells | null {
    const range = normalizedRange(input);
    const { sheet, start, end } = range;
    const loaded = this.dense?.get(sheet);
    const handle = this.sheets.handleOf(sheet);
    const engine_knows =
      this.complete.has(sheet) ||
      this.wasm.rangeFullyLoaded(handle, start.row, start.col, end.row, end.col);
    if (!loaded && engine_knows) return null;

    const found = new RangeCollector(sheet, limit);
    for (let col = start.col; col <= end.col && !found.isFull; col++) {
      if (loaded) {
        const rows = loaded.rows(col);
        const visit = (from: number, to: number) =>
          this.add_blank_runs(found, sheet, col, from, to);
        if (rows) rows.forEachGap(start.row, end.row + 1, visit);
        else visit(start.row, end.row + 1);
      } else {
        const spans = this.wasm.loadedSpans(handle, start.row, end.row + 1, col);
        let cursor = start.row;
        for (let index = 0; index + 1 < spans.length; index += 2) {
          const span_start = spans[index] ?? cursor;
          if (span_start > cursor) found.add(col, cursor, span_start);
          cursor = spans[index + 1] ?? cursor;
        }
        if (cursor <= end.row) found.add(col, cursor, end.row + 1);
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
    if (!this.dense?.has(sheet) && !this.awaits_engine_pages(sheet)) return null;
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

  /** Keep the known cells of dense sheets in step with an applied operation. */
  follow(patch: DocumentOp): void {
    const { dense } = this;
    if (dense === null) return;
    if (patch.op === "addSheet") {
      // The operation carries every cell of the sheet it adds.
      const { id, columns, rowCount: row_count } = patch.sheet;
      const loaded = new SparseColumnIntervals();
      loaded.add(column_indices(0, columns.length), 0, row_count);
      dense.set(id, loaded);
      return;
    }
    if (patch.op === "removeSheet") {
      dense.delete(patch.sheet);
      return;
    }
    if (patch.op === "permuteRows") {
      this.follow_moved_cells([normalizedRange(patch.range)]);
      return;
    }
    if (patch.op === "moveCells") {
      this.follow_moved_cells(movedCellBounds(patch));
      return;
    }
    if (
      patch.op !== "addRows" &&
      patch.op !== "removeRows" &&
      patch.op !== "moveRows" &&
      patch.op !== "addColumns" &&
      patch.op !== "removeColumns" &&
      patch.op !== "moveColumns"
    ) {
      return;
    }
    const loaded = dense.get(patch.sheet);
    if (!loaded) return;
    const { rowCount: row_count, columns } = this.sheets.sheetMeta(patch.sheet);
    switch (patch.op) {
      case "addRows":
        loaded.changeRows((rows) => rows.insert(patch.at, patch.count));
        loaded.add(column_indices(0, columns.length), patch.at, patch.at + patch.count);
        break;
      case "removeRows":
        loaded.changeRows((rows) => rows.delete(patch.at, patch.count));
        break;
      case "moveRows":
        loaded.changeRows((rows) => rows.move(patch.from, patch.count, patch.to));
        break;
      case "addColumns":
        loaded.remapColumns(insertRemap(patch.at, patch.columns.length));
        loaded.add(column_indices(patch.at, patch.at + patch.columns.length), 0, row_count);
        break;
      case "removeColumns":
        loaded.remapColumns(deleteRemap(patch.at, patch.count));
        break;
      case "moveColumns":
        loaded.remapColumns(moveRemap(patch.from, patch.count, patch.to));
        break;
    }
  }

  /** Make the cells of `range` unread again, as a rollback of a write over them must. */
  forget(range: Range): void {
    const { sheet, start, end } = range;
    const loaded = this.dense?.get(sheet);
    if (loaded) loaded.remove(column_indices(start.col, end.col + 1), start.row, end.row + 1);
    else {
      this.wasm.unloadRange(this.sheets.handleOf(sheet), start.row, start.col, end.row, end.col);
    }
  }

  removeSheet(sheet: SheetId): void {
    this.complete.delete(sheet);
  }

  clear(): void {
    this.complete.clear();
    this.dense?.clear();
  }

  /** Cells changed places inside `blocks`: where any was unread, none of their blanks is known. */
  private follow_moved_cells(blocks: readonly Range[]): void {
    const known = blocks.every(({ sheet, start, end }) =>
      this.dense
        ?.get(sheet)
        ?.covers(start.row, end.row + 1, column_indices(start.col, end.col + 1)),
    );
    if (known) return;
    for (const { sheet, start, end } of blocks) {
      this.dense
        ?.get(sheet)
        ?.remove(column_indices(start.col, end.col + 1), start.row, end.row + 1);
    }
  }

  /** Whether the cell is inside its sheet; an edit can also write rows it adds itself. */
  private holds(id: SheetId, row: number, col: number): boolean {
    const sheet = this.sheets.find(id);
    return sheet !== undefined && row < sheet.rowCount && col < sheet.columns.length;
  }

  private awaits_engine_pages(sheet: SheetId): boolean {
    return !this.complete.has(sheet) && !this.wasm.isFullyLoaded(this.sheets.handleOf(sheet));
  }

  /** The blank cells of `start..end` in `col`, which no page brought; a cell with a value is known. */
  private add_blank_runs(
    found: RangeCollector,
    sheet: SheetId,
    col: number,
    start: number,
    end: number,
  ): void {
    const handle = this.sheets.handleOf(sheet);
    let run_start = start;
    for (let row = start; row < end && !found.isFull; row++) {
      if (this.wasm.cellState(handle, row, col) === CELL_STATE_LOADED_EMPTY) continue;
      if (row > run_start) found.add(col, run_start, row);
      run_start = row + 1;
    }
    if (run_start < end) found.add(col, run_start, end);
  }
}

function column_indices(start: number, end: number): number[] {
  return Array.from({ length: end - start }, (_, index) => start + index);
}
