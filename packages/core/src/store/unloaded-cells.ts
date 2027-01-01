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
  partInSheet,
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

/** A cell that a page skipped although the grid doesn't know it completely. */
export interface SkippedCell {
  readonly row: number;
  readonly col: number;
  /** Otherwise only its format is unknown. */
  readonly isUnread: boolean;
}

function moved_blocks(patch: Extract<DocumentOp, { op: "moveCells" | "permuteRows" }>): Range[] {
  return patch.op === "moveCells" ? movedCellBounds(patch) : [normalizedRange(patch.range)];
}

type CellsBySheet = Map<SheetId, SparseColumnIntervals>;

/** What a {@link CellLoads} knew at one moment. */
export interface KnownCells {
  readonly complete: ReadonlySet<SheetId>;
  readonly blanks: CellsBySheet | null;
  readonly unformatted: CellsBySheet;
  readonly awaitsPages: boolean;
}

function copy_of(cells: CellsBySheet): CellsBySheet {
  return new Map([...cells].map(([sheet, columns]) => [sheet, columns.copy()]));
}

/**
 * Which cells of each sheet came from its data source or an edit. The engine and a snapshot show a
 * blank cell and a row that never came alike; only this knows the difference.
 */
export class CellLoads {
  private complete = new Set<SheetId>();
  /**
   * Cells that are known although the engine cannot say so: in a paged sheet the blank ones
   * made here that nothing wrote yet, in a dense one every cell a page or an edit brought. In a
   * dense sheet from a snapshot, no other cell is from the data source, which still has to be
   * asked for it. `null` when every cell is known.
   */
  private blanks: CellsBySheet | null;
  /** Cells whose value someone else wrote before their page came, so their format is unknown. */
  private unformatted: CellsBySheet = new Map();
  /** Whether the cut or sort that applies now moves and covers only known cells. */
  private moves_known_cells = false;
  /** Whether it moves or covers a cell whose format is unknown. */
  private moves_unformatted_cells = false;
  private awaits_pages = false;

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

  copyKnown(): KnownCells {
    const { complete, blanks, unformatted } = this;
    return {
      complete: new Set(complete),
      blanks: blanks && copy_of(blanks),
      unformatted: copy_of(unformatted),
      awaitsPages: this.awaits_pages,
    };
  }

  /** For an engine that took the state in which `known` was copied. */
  takeKnown({ complete, blanks, unformatted, awaitsPages }: KnownCells): void {
    this.complete = new Set(complete);
    this.blanks = blanks && copy_of(blanks);
    this.unformatted = copy_of(unformatted);
    this.awaits_pages = awaitsPages;
  }

  /** No cell counts as known any more. */
  forgetAll(): void {
    this.takeKnown({
      complete: new Set(),
      blanks: new Map(),
      unformatted: new Map(),
      awaitsPages: this.awaits_pages,
    });
  }

  /** Whether a grid asks its data source for the rows that aren't here. */
  get awaitsPages(): boolean {
    return this.awaits_pages;
  }

  /** A blank cell of a dense sheet is known only once a page brought it. */
  awaitPages(): void {
    this.awaits_pages = true;
    this.blanks ??= new Map(
      this.sheets.workbook.sheets.map((sheet) => [sheet.id, new SparseColumnIntervals()]),
    );
  }

  /**
   * Adds to `loaded` what a page or an edit brought into a dense sheet, which keeps all of it.
   * Asking for it again would put the source's values over edits that it hasn't saved.
   */
  addArrived(
    loaded: SparseColumnIntervals,
    sheet: SheetId,
    columns: readonly number[],
    start: number,
    end: number,
  ): void {
    const arrived = this.blanks?.get(sheet);
    if (!arrived) return;
    for (const column of columns) {
      for (const rows of arrived.rows(column)?.intersections(start, end) ?? []) {
        loaded.add([column], rows.start, rows.end);
      }
    }
    this.removeUnformatted(loaded, sheet, columns, start, end);
  }

  snapshotLoaded(sheet: SheetId): void {
    this.complete.add(sheet);
  }

  isComplete(sheet: SheetId): boolean {
    return this.complete.has(sheet);
  }

  /** `skipped` are cells of the page that changed since it was asked for, and stay incomplete. */
  pageLoaded(
    sheet: SheetId,
    bands: readonly DataSourceColumnBand[],
    start: number,
    end: number,
    skipped: readonly SkippedCell[] = [],
  ): void {
    const blanks = this.blanks?.get(sheet);
    const unformatted = this.unformatted.get(sheet);
    for (const band of bands) {
      if (blanks) this.written(blanks, band.start, band.end, start, end);
      unformatted?.remove(column_indices(band.start, band.end), start, end);
    }

    for (const { row, col, isUnread: is_unread } of skipped) {
      if (!is_unread) unformatted?.add([col], row, row + 1);
      else if (!this.paged) blanks?.removeColumn(col, row, row + 1);
    }
  }

  /** Null for a cell that is known with its value and its format. */
  incomplete(sheet: SheetId, row: number, col: number): SkippedCell | null {
    if (this.isUnread(sheet, row, col)) return { row, col, isUnread: true };
    const rows = this.unformatted.get(sheet)?.rows(col);
    return rows?.intersects(row, row + 1) ? { row, col, isUnread: false } : null;
  }

  /** Takes the cells that a loaded page left incomplete out of `loaded`. */
  removeIncomplete(
    loaded: SparseColumnIntervals,
    sheet: SheetId,
    bands: readonly DataSourceColumnBand[],
    start: number,
    end: number,
  ): void {
    for (const band of bands) {
      const range = {
        sheet,
        start: { row: start, col: band.start },
        end: { row: end - 1, col: band.end - 1 },
      };
      for (const unread of this.within(range, Number.POSITIVE_INFINITY)?.ranges ?? []) {
        const columns = column_indices(unread.start.col, unread.end.col + 1);
        loaded.remove(columns, unread.start.row, unread.end.row + 1);
      }

      this.removeUnformatted(loaded, sheet, column_indices(band.start, band.end), start, end);
    }
  }

  /** Whether an edit wrote the value of a cell in a dense sheet whose format is still unknown. */
  needsFormatOnly(sheet: SheetId, row: number, col: number): boolean {
    const rows = this.paged ? undefined : this.unformatted.get(sheet)?.rows(col);
    // A sort marks its whole block, also the cells in it that no page has brought.
    return rows?.intersects(row, row + 1) === true && !this.isUnread(sheet, row, col);
  }

  /** Takes the cells whose value is known and whose format is not out of `loaded`. */
  removeUnformatted(
    loaded: SparseColumnIntervals,
    sheet: SheetId,
    columns: readonly number[],
    start: number,
    end: number,
  ): void {
    const unformatted = this.unformatted.get(sheet);
    if (!unformatted) return;
    for (const column of columns) {
      for (const rows of unformatted.rows(column)?.intersections(start, end) ?? []) {
        loaded.removeColumn(column, rows.start, rows.end);
      }
    }
  }

  /** Before `patch` applies: a value it writes into an unread cell comes without the format. */
  beforeWrite(patch: DocumentOp): void {
    if (this.blanks === null) return;
    if (patch.op === "moveCells" || patch.op === "permuteRows") {
      const blocks = moved_blocks(patch);
      this.moves_known_cells = blocks.every((block) => this.within(block, 1) === null);
      this.moves_unformatted_cells = blocks.some((block) => this.has_unformatted(block));
      return;
    }

    // `setRange` and `setBlock` replace the format too, also when they name none.
    if (patch.op === "set") {
      const { sheet, row, col } = patch.addr;
      if (patch.style !== undefined || !this.isUnread(sheet, row, col)) return;
      this.unformatted_in(sheet).add([col], row, row + 1);
      return;
    }

    if (patch.op !== "clearRange" || patch.contents === false || patch.style !== false) return;
    for (const { sheet, start, end } of this.within(patch.range, Number.POSITIVE_INFINITY)
      ?.ranges ?? []) {
      const columns = column_indices(start.col, end.col + 1);
      this.unformatted_in(sheet).add(columns, start.row, end.row + 1);
    }
  }

  private has_unformatted({ sheet, start, end }: Range): boolean {
    const unformatted = this.unformatted.get(sheet);
    return column_indices(start.col, end.col + 1).some((column) =>
      unformatted?.rows(column)?.intersects(start.row, end.row + 1),
    );
  }

  private unformatted_in(sheet: SheetId): SparseColumnIntervals {
    let cells = this.unformatted.get(sheet);
    if (!cells) {
      cells = new SparseColumnIntervals();
      this.unformatted.set(sheet, cells);
    }
    return cells;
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
      return this.isUnread(sheet, row, col) ? null : { resolved: null, style: null };
    }
    return cell.resolved === null && this.isUnread(sheet, row, col) ? null : cell;
  }

  within(input: Range, limit = MAX_UNLOADED_RANGES): UnloadedCells | null {
    const { sheet } = input;
    const { blanks } = this;
    if (blanks === null || this.complete.has(sheet)) return null;
    const range = partInSheet(input, this.sheets.sheetMeta(sheet));
    if (!range) return null;
    const { start, end } = range;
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
      case "moveCells":
        this.follow_moved_cells(moved_blocks(patch));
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
    const columns = column_indices(start.col, end.col + 1);
    this.blanks?.get(sheet)?.remove(columns, start.row, end.row + 1);
    this.unformatted.get(sheet)?.remove(columns, start.row, end.row + 1);
    if (this.paged) {
      this.wasm.unloadRange(this.sheets.handleOf(sheet), start.row, start.col, end.row, end.col);
    }
  }

  removeSheet(sheet: SheetId): void {
    this.complete.delete(sheet);
    this.blanks?.delete(sheet);
    this.unformatted.delete(sheet);
  }

  clear(): void {
    this.complete.clear();
    this.blanks?.clear();
    this.unformatted.clear();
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

    shift_cells(known, patch);
    const unformatted = this.unformatted.get(patch.sheet);
    if (unformatted) shift_cells(unformatted, patch);

    if (patch.op === "addRows") {
      known.add(column_indices(0, columns.length), patch.at, patch.at + patch.count);
    } else if (patch.op === "addColumns") {
      known.add(column_indices(patch.at, patch.at + patch.columns.length), 0, row_count);
    }
  }

  /** Where any cell of `blocks` was unread, none of their blanks is known any more. */
  private follow_moved_cells(blocks: readonly Range[]): void {
    for (const block of blocks) {
      const { sheet, start, end } = block;
      const columns = column_indices(start.col, end.col + 1);
      // Asking again for a whole block is simpler than following each cell, and rare.
      if (this.moves_unformatted_cells) {
        this.unformatted_in(sheet).add(columns, start.row, end.row + 1);
      }

      if (this.moves_known_cells) {
        this.blanksWritten(block);
        continue;
      }
      this.blanks?.get(sheet)?.remove(columns, start.row, end.row + 1);
      if (this.paged) continue;
      // What moved with its value stays; only the others can be asked for again.
      const unread = this.within(block, Number.POSITIVE_INFINITY)?.ranges ?? [];
      this.blanksWritten(block);
      for (const { start: from, end: to } of unread) {
        const unread_columns = column_indices(from.col, to.col + 1);
        this.blanks?.get(sheet)?.remove(unread_columns, from.row, to.row + 1);
      }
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

/** Moves the places in `cells` with the lines that `patch` inserts, removes or moves. */
function shift_cells(cells: SparseColumnIntervals, patch: AxisEditOp): void {
  switch (patch.op) {
    case "addRows":
      cells.changeRows((rows) => rows.insert(patch.at, patch.count));
      return;
    case "removeRows":
      cells.changeRows((rows) => rows.delete(patch.at, patch.count));
      return;
    case "moveRows":
      cells.changeRows((rows) => rows.move(patch.from, patch.count, patch.to));
      return;
    case "addColumns":
      cells.remapColumns(insertRemap(patch.at, patch.columns.length));
      return;
    case "removeColumns":
      cells.remapColumns(deleteRemap(patch.at, patch.count));
      return;
    case "moveColumns":
      cells.remapColumns(moveRemap(patch.from, patch.count, patch.to));
      return;
  }
}

function column_indices(start: number, end: number): number[] {
  return Array.from({ length: end - start }, (_, index) => start + index);
}
