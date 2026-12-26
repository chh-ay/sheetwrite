import type { DiffKernel, PageCells } from "@sheetwrite/wasm/history";

import { errorMessage } from "../error-text.js";
import { editedCells, movedCellBounds } from "../operation-facts.js";
import type { SheetwriteStore } from "../store.js";
import type { StoreDataEngine } from "../store/data-engine.js";
import { storeEngine } from "../store/engine-registry.js";
import type { CellScalar } from "../types/cell.js";
import type { SheetId } from "../types/coordinates.js";
import type { DocumentOp, Sheet, Workbook } from "../types/document.js";
import type { Style } from "../types/style.js";
import type { CommittedTransaction } from "../types/transaction.js";
import { HistoryError } from "./codec.js";

/** Bits of `HistoryDiffCells.flags`; a change has one or more of them. */
export const HistoryDiffFlag = Object.freeze({
  /** The literal value changed, or a literal and a formula were swapped. */
  value: 1,
  /** A formula source was added, removed or changed. */
  formula: 2,
  /** The style changed, compared by content. */
  style: 4,
  /** The cell had no value or formula before and has one now. */
  added: 8,
  /** The cell had a value or formula before and has none now. */
  removed: 16,
});

/**
 * Author index for a change whose author is not known. No write in the
 * retained log reaches the change: the difference is older than the log. Also
 * the `beforeRow` and `beforeCol` of a cell on a row or column added later.
 * It is never a row or column of a cell that is there.
 */
export const HISTORY_DIFF_NONE = 0xffff_ffff;

/** Largest page a diff returns. */
export const MAX_HISTORY_DIFF_ENTRIES = 1_000;

/** Cells read from each version per window. */
export const WINDOW_CELLS = 65_536;

/** Rectangle of cells, inclusive. */
export interface Rect {
  r0: number;
  c0: number;
  r1: number;
  c1: number;
}

/** Where the next page of a diff starts. Pass it back unchanged. */
export interface HistoryDiffCursor {
  /** Position of the sheet the next page starts in. */
  readonly sheet: number;
  /** First row of the block of rows the next page starts in. */
  readonly row: number;
  /** Index of the rectangle in that block where the next page starts. */
  readonly piece: number;
  /** Position of the next cell in that rectangle. */
  readonly cell: number;
  /** Whether the next page goes on with the removed cells of the sheet, which come last. */
  readonly removed: boolean;
}

/** One diff request between two retained versions. */
export interface HistoryDiffRequest {
  /** The earlier version. */
  from: string;
  /** The later version. */
  to: string;
  /** The `cursor` of the previous page; omit for the first page. */
  cursor?: HistoryDiffCursor;
  /** Changes per page, from 1 to 1,000; default 1,000. */
  maxEntries?: number;
  /** Stops the diff; the call then rejects. */
  signal?: AbortSignal;
  /** Where the diff kernel WASM comes from; see `@sheetwrite/wasm/history`. */
  kernel?: BufferSource | URL | string | Request | WebAssembly.Module;
}

/**
 * Changed cells of one page as parallel typed columns, in sheet order and then
 * row by row. Row and column numbers are those of the later version.
 */
export interface HistoryDiffCells {
  /** Index into `HistoryDiffPage.sheetIds`. */
  readonly sheet: Uint32Array;
  /** Zero-based row of each changed cell. */
  readonly row: Uint32Array;
  /** Zero-based column of each changed cell. */
  readonly col: Uint32Array;
  /** Row in the earlier version, or `HISTORY_DIFF_NONE` on an added row or column. */
  readonly beforeRow: Uint32Array;
  /** Column in the earlier version, or `HISTORY_DIFF_NONE` on an added row or column. */
  readonly beforeCol: Uint32Array;
  /** `HistoryDiffFlag` bits. */
  readonly flags: Uint8Array;
  /** Index into `HistoryDiffPage.authors` of the last writer, or `HISTORY_DIFF_NONE`. */
  readonly author: Uint32Array;
}

/**
 * Filled and formatted cells of removed rows and columns, in the order of
 * `HistoryDiffCells`. Row and column numbers are those of the earlier version.
 */
export interface HistoryDiffRemovedCells {
  /** Index into `HistoryDiffPage.sheetIds`. */
  readonly sheet: Uint32Array;
  /** Zero-based row in the earlier version. */
  readonly row: Uint32Array;
  /** Zero-based column in the earlier version. */
  readonly col: Uint32Array;
  /** `HistoryDiffFlag` bits. */
  readonly flags: Uint8Array;
  /** Index into `HistoryDiffPage.authors` of who removed the row or column, or `HISTORY_DIFF_NONE`. */
  readonly author: Uint32Array;
}

/**
 * Neighbouring rows or columns that one person added, removed or moved. Rows
 * that two people removed side by side are two entries. `first` counts in the
 * later version and `beforeFirst` in the earlier one, both from zero.
 */
export type HistoryDiffLines = {
  /** Stable ID of the sheet. */
  readonly sheet: SheetId;
} & SheetLines;

/** The rows or columns of one entry of `HistoryDiffPage.lines`, without their sheet. */
export type SheetLines = {
  /** Whether these are rows or columns. */
  readonly axis: "row" | "column";
  /** How many. */
  readonly count: number;
  /** Index into `HistoryDiffPage.authors`, or `HISTORY_DIFF_NONE`. */
  readonly author: number;
} & (
  | { readonly change: "added"; readonly first: number }
  | { readonly change: "removed"; readonly beforeFirst: number }
  | { readonly change: "moved"; readonly first: number; readonly beforeFirst: number }
);

/** Source and style of one cell in one version. */
export interface HistoryDiffCell {
  /** Calculated value in that version, for preview. */
  value: CellScalar;
  /** Formula source, when the cell held a formula. */
  formula?: string;
  /** The cell's own format, when it had one. */
  style?: Style;
}

/** Before and after of one changed cell of the page. */
export interface HistoryDiffDetail {
  /** `null` on a row or column that the earlier version did not have. */
  before: HistoryDiffCell | null;
  /** The cell in the later version. */
  after: HistoryDiffCell;
  /** Everyone who wrote the cell between the versions, as `authors` indexes, first writer first. */
  writers: readonly number[];
}

/** A cell on a removed row or column. */
export interface HistoryDiffRemovedDetail {
  /** The cell in the earlier version. */
  before: HistoryDiffCell;
}

/** A sheet that was added, removed, or changed outside its cell values. */
export interface HistoryDiffSheet {
  /** Stable ID of the sheet. */
  sheet: SheetId;
  /** Name in the later version, or in the earlier one for a removed sheet. */
  name: string;
  /** Whether the later version added, removed or changed the sheet. */
  change: "added" | "removed" | "changed";
  /** For `changed`: the sheet fields that differ, such as `name`, `rowCount` or `merges`. */
  fields: readonly string[];
  /** Last writer of a structural or sheet setting change, or `HISTORY_DIFF_NONE`. */
  author: number;
}

/** One bounded page of the difference between two versions. */
export interface HistoryDiffPage {
  /** Sheets added, removed or changed outside their cells; the same on every page. */
  sheets: readonly HistoryDiffSheet[];
  /** Workbook fields that differ, such as `namedRanges` or `calculation`. */
  workbook: readonly string[];
  /** Rows and columns added, removed or moved; the same on every page. */
  lines: readonly HistoryDiffLines[];
  /** Sheet IDs that `cells.sheet` indexes. */
  sheetIds: readonly SheetId[];
  /** Author IDs that the `author` and `writers` indexes name. */
  authors: readonly string[];
  /** The changed cells of this page; with `removedCells`, at most `maxEntries`. */
  cells: HistoryDiffCells;
  /** Before and after of each changed cell, in `cells` order. */
  details: readonly HistoryDiffDetail[];
  /** The cells of this page that were on removed rows and columns. */
  removedCells: HistoryDiffRemovedCells;
  /** What each removed cell held, in `removedCells` order. */
  removedDetails: readonly HistoryDiffRemovedDetail[];
  /**
   * Whether the whole log between the versions is still retained. When
   * `false`, rows and columns are compared by position before the retained
   * part, and changes there have no known author.
   */
  logComplete: boolean;
  /** Present when more changes follow; pass it to the next request. */
  cursor?: HistoryDiffCursor;
}

/** Both versions, rebuilt, and the log between them. */
export interface DiffInput {
  before: SheetwriteStore;
  after: SheetwriteStore;
  /** Transactions after the earlier version up to the later one, in order. */
  commits: AsyncIterable<CommittedTransaction>;
  logComplete: boolean;
  request: HistoryDiffRequest;
}

/** Validated page size of a request. */
export function diffPageSize(request: HistoryDiffRequest): number {
  const size = request.maxEntries ?? MAX_HISTORY_DIFF_ENTRIES;
  if (!Number.isInteger(size) || size < 1 || size > MAX_HISTORY_DIFF_ENTRIES) {
    throw new HistoryError(
      "invalid-scope",
      errorMessage(
        "history-diff-page-holds-1-1000-changes",
        "A diff page holds 1 to 1,000 changes",
      ),
    );
  }

  return size;
}

function engine_of(store: SheetwriteStore): StoreDataEngine {
  const engine = storeEngine(store);
  if (!engine) {
    throw new HistoryError(
      "integrity",
      errorMessage(
        "history-rebuilt-version-no-document-engine",
        "A rebuilt version has no document engine",
      ),
    );
  }

  return engine;
}

/** Index of `id` in `list`, added at the end when new. */
function intern(list: string[], index: Map<string, number>, id: string): number {
  let at = index.get(id);
  if (at === undefined) {
    at = list.length;
    list.push(id);
    index.set(id, at);
  }

  return at;
}

/** Log state of one diff: sheet slots in the kernel and who last changed sheet settings. */
export interface Tracking {
  kernel: DiffKernel;
  slots: Map<SheetId, number>;
  /** The sheets of the earlier version. */
  earlier: ReadonlyMap<SheetId, SheetShape>;
  lines: HistoryDiffLines[];
  authors: string[];
  authorIndex: Map<string, number>;
  sheetAuthors: Map<SheetId, number>;
  workbookAuthor: number;
}

/** A version's sheet as the diff kernel sees it. */
export interface SheetShape {
  id: SheetId;
  rowCount: number;
  colCount: number;
}

function sheet_of(operation: DocumentOp): SheetId | undefined {
  if ("addr" in operation) {
    return operation.addr.sheet;
  }

  if ("range" in operation && operation.range) {
    return operation.range.sheet;
  }

  if ("sheet" in operation) {
    return typeof operation.sheet === "string" ? operation.sheet : operation.sheet.id;
  }

  return undefined;
}

/** Cells that an operation writes, as a rectangle, or `null` for other operations. */
export function writtenCells(
  operation: DocumentOp,
): { sheet: SheetId; r0: number; c0: number; r1: number; c1: number } | null {
  const range = operation.op === "setNote" ? null : editedCells(operation);
  if (!range) return null;
  const { start, end } = range;
  return {
    sheet: range.sheet,
    r0: Math.min(start.row, end.row),
    c0: Math.min(start.col, end.col),
    r1: Math.max(start.row, end.row),
    c1: Math.max(start.col, end.col),
  };
}

/** Feed one logged operation to the kernel: writes, structure and sheet lifecycle. */
function track(state: Tracking, operation: DocumentOp, author: number): void {
  const { kernel, slots } = state;

  // A block move writes the cells it leaves and the cells it lands on, and a
  // shift every cell between them.
  if (operation.op === "moveCells") {
    for (const block of movedCellBounds(operation)) {
      const slot = slots.get(block.sheet);
      if (slot === undefined) continue;
      kernel.touch(slot, block.start.row, block.start.col, block.end.row, block.end.col, author);
    }

    return;
  }

  const written = writtenCells(operation);
  if (written) {
    const slot = slots.get(written.sheet);
    if (slot !== undefined) {
      kernel.touch(slot, written.r0, written.c0, written.r1, written.c1, author);
    }

    return;
  }

  const sheet = sheet_of(operation);
  if (sheet === undefined) {
    state.workbookAuthor = author;
    return;
  }

  state.sheetAuthors.set(sheet, author);
  const slot = slots.get(sheet);

  switch (operation.op) {
    case "addSheet": {
      const { rowCount: row_count, columns } = operation.sheet;
      const replaced = state.earlier.get(sheet);
      slots.set(
        sheet,
        replaced
          ? kernel.addReplacedSheet(replaced.rowCount, replaced.colCount, row_count, columns.length)
          : kernel.addNewSheet(row_count, columns.length),
      );
      break;
    }
    case "removeSheet":
      if (slot !== undefined) {
        kernel.removeSheet(slot);
      }
      slots.delete(operation.sheet);
      break;
    case "addRows":
      if (slot !== undefined) kernel.insertRows(slot, operation.at, operation.count, author);
      break;
    case "removeRows":
      if (slot !== undefined) kernel.removeRows(slot, operation.at, operation.count, author);
      break;
    case "moveRows":
      if (slot !== undefined) {
        kernel.moveRows(slot, operation.from, operation.count, operation.to, author);
      }
      break;
    case "addColumns":
      if (slot !== undefined) {
        kernel.insertCols(slot, operation.at, operation.columns.length, author);
      }
      break;
    case "removeColumns":
      if (slot !== undefined) kernel.removeCols(slot, operation.at, operation.count, author);
      break;
    case "moveColumns":
      if (slot !== undefined) {
        kernel.moveCols(slot, operation.from, operation.count, operation.to, author);
      }
      break;
    default:
      break;
  }
}

/** JSON text of a field value. Map entries and set items are sorted, so they compare by content. */
function plain(value: unknown): string {
  if (value instanceof Map) {
    return JSON.stringify([...value.entries()].sort(([a], [b]) => (a < b ? -1 : 1)));
  }

  if (value instanceof Set) {
    return JSON.stringify([...value].sort());
  }

  return JSON.stringify(value ?? null);
}

/**
 * Content IDs for the style IDs of both stores: two stores intern styles
 * independently, so equal styles are matched by content.
 */
export function styleTables(
  before: StoreDataEngine,
  after: StoreDataEngine,
): [Uint32Array, Uint32Array] {
  const ids = new Map<string, number>();
  const table = (engine: StoreDataEngine) => {
    const styles = engine.styleTable();
    const out = new Uint32Array(styles.length);
    for (let id = 0; id < styles.length; id++) {
      // The engine writes equal styles as equal texts. 0 is a cell without a format of its own.
      const key = id === 0 ? "" : JSON.stringify(styles[id]);
      let content = ids.get(key);
      if (content === undefined) {
        content = ids.size;
        ids.set(key, content);
      }

      out[id] = content;
    }

    return out;
  };

  return [table(before), table(after)];
}

/** Fields of two objects whose values differ, ignoring `skip`. */
function changed_fields(
  before: object,
  after: object,
  skip: Readonly<Record<string, true>>,
): string[] {
  const keys = new Set([...Object.keys(before), ...Object.keys(after)]);
  const fields: string[] = [];

  for (const key of [...keys].sort()) {
    if (skip[key]) {
      continue;
    }

    const left: unknown = Reflect.get(before, key);
    const right: unknown = Reflect.get(after, key);
    if (plain(left) !== plain(right)) {
      fields.push(key);
    }
  }

  return fields;
}

const SHEET_SKIP: Readonly<Record<string, true>> = { id: true };
const WORKBOOK_SKIP: Readonly<Record<string, true>> = {
  sheets: true,
  activeSheet: true,
  xlsxSource: true,
};

/** Sheets that were added, removed, or changed outside their cell values. */
function sheet_changes(before: Workbook, after: Workbook, state: Tracking): HistoryDiffSheet[] {
  const changes: HistoryDiffSheet[] = [];
  const earlier = new Map(before.sheets.map((sheet, order) => [sheet.id, { sheet, order }]));
  const later = new Set(after.sheets.map((sheet) => sheet.id));
  const author = (sheet: SheetId) => state.sheetAuthors.get(sheet) ?? HISTORY_DIFF_NONE;

  after.sheets.forEach((sheet: Sheet, order) => {
    const previous = earlier.get(sheet.id);
    if (!previous) {
      changes.push({
        sheet: sheet.id,
        name: sheet.name,
        change: "added",
        fields: [],
        author: author(sheet.id),
      });
      return;
    }

    const fields = changed_fields(previous.sheet, sheet, SHEET_SKIP);
    if (previous.order !== order) {
      fields.push("order");
    }

    if (fields.length > 0) {
      changes.push({
        sheet: sheet.id,
        name: sheet.name,
        change: "changed",
        fields,
        author: author(sheet.id),
      });
    }
  });

  for (const { sheet } of earlier.values()) {
    if (!later.has(sheet.id)) {
      changes.push({
        sheet: sheet.id,
        name: sheet.name,
        change: "removed",
        fields: [],
        author: author(sheet.id),
      });
    }
  }

  return changes;
}

/** A rectangle piece of one window. It lies inside one row segment and one column segment. */
export interface Piece {
  /** Offsets inside the window. */
  row: number;
  col: number;
  rows: number;
  cols: number;
  /** Earlier position, or `HISTORY_DIFF_NONE` on an added row or column. */
  beforeRow: number;
  beforeCol: number;
}

/** Split lines `first..first + count` along `segments` (`[start, length, origin]*`). */
function spans(
  segments: Uint32Array,
  first: number,
  count: number,
): Array<[number, number, number]> {
  const out: Array<[number, number, number]> = [];
  const end = first + count;

  for (let at = 0; at + 2 < segments.length; at += 3) {
    const start = segments[at] ?? 0;
    const length = segments[at + 1] ?? 0;
    const origin = segments[at + 2] ?? HISTORY_DIFF_NONE;
    const lo = Math.max(start, first);
    const hi = Math.min(start + length, end);
    if (lo < hi) {
      out.push([lo, hi - lo, origin === HISTORY_DIFF_NONE ? origin : origin + (lo - start)]);
    }
  }

  return out;
}

function pieces(
  row_segments: Uint32Array,
  col_segments: Uint32Array,
  row0: number,
  rows: number,
  cols: number,
): Piece[] {
  const out: Piece[] = [];

  for (const [row, row_count, before_row] of spans(row_segments, row0, rows)) {
    for (const [col, col_count, before_col] of spans(col_segments, 0, cols)) {
      const known = before_row !== HISTORY_DIFF_NONE && before_col !== HISTORY_DIFF_NONE;

      out.push({
        row: row - row0,
        col,
        rows: row_count,
        cols: col_count,
        beforeRow: known ? before_row : HISTORY_DIFF_NONE,
        beforeCol: known ? before_col : HISTORY_DIFF_NONE,
      });
    }
  }

  return out;
}

/** Rows of the later version that one scan window holds. */
function window_rows(cols: number): number {
  return Math.max(1, Math.floor(WINDOW_CELLS / cols));
}

/**
 * Every piece that a scan of `later` compares, in scan order, with `row` as
 * the later sheet row. Callers use it to know which earlier cells each later
 * cell is compared with.
 */
export function comparedPieces(state: Tracking, later: SheetShape): Piece[] {
  const slot = state.slots.get(later.id);
  if (slot === undefined || later.rowCount === 0 || later.colCount === 0) {
    return [];
  }

  const row_segments = Uint32Array.from(state.kernel.rowSegments(slot));
  const col_segments = Uint32Array.from(state.kernel.colSegments(slot));
  const step = window_rows(later.colCount);
  const out: Piece[] = [];

  for (let row0 = 0; row0 < later.rowCount; row0 += step) {
    const rows = Math.min(step, later.rowCount - row0);
    for (const part of pieces(row_segments, col_segments, row0, rows, later.colCount)) {
      out.push({ ...part, row: row0 + part.row });
    }
  }

  return out;
}

export function transferOf(
  engine: StoreDataEngine,
  sheet: SheetId,
  row: number,
  col: number,
  rows: number,
  cols: number,
): Uint8Array {
  const bytes = engine.captureRangeTransfer({
    sheet,
    start: { row, col },
    end: { row: row + rows - 1, col: col + cols - 1 },
  });
  if (!bytes) {
    throw new HistoryError(
      "integrity",
      errorMessage("history-rebuilt-version-not-read", "A rebuilt version could not be read"),
    );
  }

  return bytes;
}

/** Validate a cursor against the later version's sheets. */
function start_at(cursor: HistoryDiffCursor | undefined, sheets: number): HistoryDiffCursor {
  if (!cursor) {
    return { sheet: 0, row: 0, piece: 0, cell: 0, removed: false };
  }

  const valid =
    [cursor.sheet, cursor.row, cursor.piece, cursor.cell].every(
      (value) => Number.isInteger(value) && value >= 0,
    ) && cursor.sheet < sheets;
  if (!valid) {
    throw new HistoryError(
      "invalid-scope",
      errorMessage(
        "history-diff-cursor-not-belong-versions",
        "The diff cursor does not belong to these versions",
      ),
    );
  }

  return cursor;
}

/** One sheet to scan: its slot in the kernel, its two shapes and where the page starts in it. */
interface SheetScan {
  state: Tracking;
  slot: number;
  index: number;
  sheet: SheetShape;
  before: StoreDataEngine;
  after: StoreDataEngine;
  start: HistoryDiffCursor;
  signal: AbortSignal | undefined;
}

/** Compare the cells of the later sheet, window by window, until the page is full. */
function scan_changed(scan: SheetScan): HistoryDiffCursor | undefined {
  const { state, slot, sheet, start } = scan;
  const { kernel } = state;
  if (sheet.rowCount === 0 || sheet.colCount === 0) {
    return undefined;
  }

  const step = window_rows(sheet.colCount);
  const row_segments = Uint32Array.from(kernel.rowSegments(slot));
  const col_segments = Uint32Array.from(kernel.colSegments(slot));

  for (let row0 = start.row; row0 < sheet.rowCount; row0 += step) {
    scan.signal?.throwIfAborted();

    const rows = Math.min(step, sheet.rowCount - row0);
    kernel.loadAfter(
      slot,
      row0,
      0,
      transferOf(scan.after, sheet.id, row0, 0, rows, sheet.colCount),
    );

    const parts = pieces(row_segments, col_segments, row0, rows, sheet.colCount);
    const resuming = row0 === start.row;
    for (const [at, part] of parts.entries()) {
      if (resuming && at < start.piece) {
        continue;
      }

      if (part.beforeRow !== HISTORY_DIFF_NONE) {
        kernel.loadBefore(
          slot,
          part.beforeRow,
          part.beforeCol,
          transferOf(scan.before, sheet.id, part.beforeRow, part.beforeCol, part.rows, part.cols),
        );
      }

      const from = resuming && at === start.piece ? start.cell : 0;
      const next = kernel.compare(slot, row0 + part.row, part.col, part.rows, part.cols, from);
      if (next < part.rows * part.cols) {
        return { sheet: scan.index, row: row0, piece: at, cell: next, removed: false };
      }
    }
  }

  return undefined;
}

/** The rectangles of the earlier sheet whose rows or columns were removed. */
export function removedRects(state: Tracking, earlier: SheetShape): Rect[] {
  const last_row = earlier.rowCount - 1;
  const last_col = earlier.colCount - 1;

  return state.lines.flatMap((lines) => {
    if (lines.sheet !== earlier.id || lines.change !== "removed") {
      return [];
    }

    const first = lines.beforeFirst;
    const last = first + lines.count - 1;
    return lines.axis === "row"
      ? [{ r0: first, c0: 0, r1: last, c1: last_col }]
      : [{ r0: 0, c0: first, r1: last_row, c1: last }];
  });
}

/** List the cells of removed rows and columns, window by window, until the page is full. */
function scan_removed(scan: SheetScan): HistoryDiffCursor | undefined {
  const { state, slot, start } = scan;
  const earlier = state.earlier.get(scan.sheet.id);
  const removed = earlier ? removedRects(state, earlier) : [];
  if (!earlier || removed.length === 0) {
    return undefined;
  }

  // Rows come first, in order, and a removed column reaches every window.
  const has_removed_columns = removed.some((rect) => rect.c0 > 0 || rect.c1 < earlier.colCount - 1);
  const step = window_rows(earlier.colCount);
  let next_rect = 0;

  for (let row0 = start.row; row0 < earlier.rowCount; row0 += step) {
    scan.signal?.throwIfAborted();

    const rows = Math.min(step, earlier.rowCount - row0);
    while (next_rect < removed.length && (removed[next_rect]?.r1 ?? 0) < row0) {
      next_rect++;
    }
    const reaches = (removed[next_rect]?.r0 ?? earlier.rowCount) < row0 + rows;
    if (!has_removed_columns && !reaches) {
      continue;
    }

    state.kernel.loadBefore(
      slot,
      row0,
      0,
      transferOf(scan.before, earlier.id, row0, 0, rows, earlier.colCount),
    );
    const from = row0 === start.row ? start.cell : 0;
    const next = state.kernel.findRemoved(slot, row0, 0, rows, earlier.colCount, from);
    if (next < rows * earlier.colCount) {
      return { sheet: scan.index, row: row0, piece: 0, cell: next, removed: true };
    }
  }

  return undefined;
}

/**
 * Scan both versions from `start` until the page is full: for each sheet the
 * cells of the later version, then the removed ones of the earlier version.
 * Returns the cursor of the next page, or `undefined` at the end.
 */
function scan(
  state: Tracking,
  before: StoreDataEngine,
  after: StoreDataEngine,
  later: Workbook,
  start: HistoryDiffCursor,
  signal: AbortSignal | undefined,
): HistoryDiffCursor | undefined {
  for (const [index, sheet] of shapes_of(later).entries()) {
    const slot = state.slots.get(sheet.id);
    if (index < start.sheet || slot === undefined) {
      continue;
    }

    const beginning = { sheet: index, row: 0, piece: 0, cell: 0, removed: false };
    const own_start = index === start.sheet ? start : beginning;
    const base = { state, slot, index, sheet, before, after, signal };
    const changed = own_start.removed ? undefined : scan_changed({ ...base, start: own_start });
    if (changed) {
      return changed;
    }

    const removed = scan_removed({ ...base, start: own_start.removed ? own_start : beginning });
    if (removed) {
      return removed;
    }
  }

  return undefined;
}

/** Runs `answer`; a fault of the kernel means that something was not compared, which no page may hide. */
export function compared<T>(answer: () => T): T {
  try {
    return answer();
  } catch (cause) {
    if (cause instanceof Error && !(cause instanceof HistoryError) && cause.name === "Error") {
      throw new HistoryError(
        "integrity",
        errorMessage(
          "history-versions-not-compared",
          "The versions could not be compared completely",
        ),
        { cause },
      );
    }

    throw cause;
  }
}

/** One cell of a rebuilt version as a diff detail. */
export function cellIn(
  store: SheetwriteStore,
  sheet: SheetId,
  row: number,
  col: number,
): HistoryDiffCell {
  const addr = { sheet, row, col };
  const cell = store.getCell(addr);
  const formula = store.getFormula(addr);

  return {
    value: cell.resolved,
    ...(formula !== null ? { formula } : {}),
    ...(cell.style === null ? {} : { style: cell.style }),
  };
}

/** The sheets of a rebuilt version, as the diff kernel sees them. */
function shapes_of(workbook: Workbook): SheetShape[] {
  return workbook.sheets.map((sheet) => ({
    id: sheet.id,
    rowCount: sheet.rowCount,
    colCount: sheet.columns.length,
  }));
}

/**
 * Load the kernel module and feed it the log between two versions with the
 * sheets `earlier` and `later`: sheet slots, row and column axis maps, and
 * who wrote what. The caller frees `kernel` of the result.
 */
export async function trackLog(
  earlier: readonly SheetShape[],
  later: readonly SheetShape[],
  log: { commits: AsyncIterable<CommittedTransaction>; logComplete: boolean },
  request: HistoryDiffRequest,
): Promise<Tracking> {
  const size = diffPageSize(request);
  const { DiffKernel, loadHistoryKernel: load_history_kernel } =
    await import("@sheetwrite/wasm/history");
  await load_history_kernel(request.kernel);
  request.signal?.throwIfAborted();

  const state: Tracking = {
    kernel: new DiffKernel(size),
    slots: new Map(),
    earlier: new Map(earlier.map((sheet) => [sheet.id, sheet])),
    lines: [],
    authors: [],
    authorIndex: new Map(),
    sheetAuthors: new Map(),
    workbookAuthor: HISTORY_DIFF_NONE,
  };

  try {
    compared(() => {
      for (const { id, rowCount: rows, colCount: cols } of earlier) {
        state.slots.set(id, state.kernel.addEarlierSheet(rows, cols, log.logComplete));
      }
    });

    for await (const commit of log.commits) {
      const author = intern(state.authors, state.authorIndex, commit.authorId);
      compared(() => {
        for (const operation of commit.operations) {
          track(state, operation, author);
        }
      });
      request.signal?.throwIfAborted();
    }

    compared(() => {
      for (const sheet of later) finish_sheet(state, sheet, log.logComplete);
    });
  } catch (error) {
    state.kernel.free();
    throw error;
  }

  return state;
}

/** Ends the log of a sheet of the later version, and takes the lines that changed in it. */
function finish_sheet(state: Tracking, sheet: SheetShape, log_complete: boolean): void {
  const { kernel, slots } = state;
  let slot = slots.get(sheet.id);
  if (slot === undefined) {
    if (log_complete) {
      throw new Error(`The log does not say where sheet "${sheet.id}" comes from`);
    }

    slot = kernel.addUnloggedSheet();
    slots.set(sheet.id, slot);
  }

  kernel.finishSheet(slot, sheet.rowCount, sheet.colCount);
  const changes: readonly SheetLines[] = JSON.parse(kernel.lineChanges(slot));
  for (const change of changes) {
    state.lines.push({ sheet: sheet.id, ...change });
  }
}

/** Two rebuilt versions, whole or sparse, compared under one tracked log. */
export interface TrackedInput {
  before: SheetwriteStore;
  after: SheetwriteStore;
  logComplete: boolean;
  request: HistoryDiffRequest;
}

/**
 * One page of the difference between two rebuilt versions whose log `state`
 * holds. Both stores and the kernel stay owned by the caller.
 */
export function diffTracked(state: Tracking, input: TrackedInput): HistoryDiffPage {
  const { request } = input;
  const before = engine_of(input.before);
  const after = engine_of(input.after);
  const earlier = input.before.getWorkbook();
  const later = input.after.getWorkbook();
  const start = start_at(request.cursor, later.sheets.length);

  const [before_styles, after_styles] = styleTables(before, after);
  state.kernel.setStyles(before_styles, after_styles);

  return compared(() => {
    const cursor = scan(state, before, after, later, start, request.signal);

    return page(state, input, later, earlier, cursor);
  });
}

/**
 * One page of the difference between two rebuilt versions. The kernel module
 * loads on the first call; both stores stay owned by the caller.
 */
export async function diffStores(input: DiffInput): Promise<HistoryDiffPage> {
  const state = await trackLog(
    shapes_of(input.before.getWorkbook()),
    shapes_of(input.after.getWorkbook()),
    input,
    input.request,
  );

  try {
    return diffTracked(state, input);
  } finally {
    state.kernel.free();
  }
}

/** Takes the columns out of a page of the kernel, and frees it. */
function read_and_free<Slots, Columns>(
  cells: PageCells,
  read: (cells: PageCells) => [Slots, Columns],
): [Slots, Columns] {
  try {
    return read(cells);
  } finally {
    cells.free();
  }
}

/** Read the page out of the kernel, with details for its cells. */
function page(
  state: Tracking,
  input: TrackedInput,
  later: Workbook,
  earlier: Workbook,
  cursor: HistoryDiffCursor | undefined,
): HistoryDiffPage {
  const { kernel } = state;
  const slot_sheets = new Map([...state.slots].map(([sheet, slot]) => [slot, sheet]));
  const sheet_ids: SheetId[] = [];
  const sheet_index = new Map<string, number>();

  /** Calls `visit` with the sheet of each cell, and answers the sheets' places in `sheet_ids`. */
  const place_sheets = (
    slots: Uint32Array,
    visit: (sheet: SheetId, slot: number, at: number) => void,
  ): Uint32Array =>
    slots.map((slot, at) => {
      const sheet = slot_sheets.get(slot);
      if (sheet === undefined) {
        throw new Error(`The comparison answered for the unknown sheet ${slot}`);
      }

      visit(sheet, slot, at);
      return intern(sheet_ids, sheet_index, sheet);
    });

  const [changed_slots, cells] = read_and_free(kernel.takeChanged(), (changed) => [
    changed.takeSheets(),
    {
      row: changed.takeRows(),
      col: changed.takeCols(),
      beforeRow: changed.takeBeforeRows(),
      beforeCol: changed.takeBeforeCols(),
      flags: changed.takeFlags(),
      author: changed.takeAuthors(),
    },
  ]);
  const details: HistoryDiffDetail[] = [];
  const cell_sheets = place_sheets(changed_slots, (sheet, slot, at) => {
    const row = cells.row[at] ?? 0;
    const col = cells.col[at] ?? 0;
    const before_row = cells.beforeRow[at] ?? HISTORY_DIFF_NONE;
    const before_col = cells.beforeCol[at] ?? HISTORY_DIFF_NONE;

    details.push({
      before:
        before_row === HISTORY_DIFF_NONE
          ? null
          : cellIn(input.before, sheet, before_row, before_col),
      after: cellIn(input.after, sheet, row, col),
      writers: [...kernel.cellAuthors(slot, row, col)],
    });
  });

  const [removed_slots, removed_cells] = read_and_free(kernel.takeRemoved(), (removed) => [
    removed.takeSheets(),
    {
      row: removed.takeRows(),
      col: removed.takeCols(),
      flags: removed.takeFlags(),
      author: removed.takeAuthors(),
    },
  ]);
  const removed_details: HistoryDiffRemovedDetail[] = [];
  const removed_sheets = place_sheets(removed_slots, (sheet, _slot, at) => {
    removed_details.push({
      before: cellIn(input.before, sheet, removed_cells.row[at] ?? 0, removed_cells.col[at] ?? 0),
    });
  });

  return {
    sheets: sheet_changes(earlier, later, state),
    workbook: changed_fields(earlier, later, WORKBOOK_SKIP),
    lines: state.lines,
    sheetIds: sheet_ids,
    authors: state.authors,
    cells: { sheet: cell_sheets, ...cells },
    details,
    removedCells: { sheet: removed_sheets, ...removed_cells },
    removedDetails: removed_details,
    logComplete: input.logComplete,
    ...(cursor ? { cursor } : {}),
  };
}
