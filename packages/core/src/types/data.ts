// Row, columnar, datasource, and aggregate contracts for @sheetwrite/core.
// No runtime values live here.

import type { SheetwriteError } from "../errors.js";
import type { CellScalar, CellValue } from "./cell.js";
import type { SheetId } from "./coordinates.js";
import type { Style } from "./style.js";

/** Column aggregate operation for `Grid.aggregate` / `Store` data ops. */
export type AggregateOp = "sum" | "avg" | "min" | "max" | "count";

/** Datasource cell value with optional cell-specific styling. */
export type DataCell = CellScalar | CellValue | { value: CellValue; style?: Style };

/** What the texts of a data column are: numbers such as `1,234.5` or `$12`, or dates such as `2026-01-15`. */
export type DataColumnType = "number" | "date";

/**
 * By column key, the columns whose texts are read as numbers or dates, in US
 * English. A text that isn't one stays text, and the grid's `data-problem` event
 * says so. In the other columns, texts stay as they are. How a column shows its
 * numbers is its `numberFormat`.
 */
export type DataColumnTypes = Readonly<Record<string, DataColumnType>>;

/** Object-shaped datasource row keyed by workbook column keys. */
export type RowData = Record<string, DataCell>;

/** Eager column-oriented values used to initialize a sheet. */
export interface ColumnarData {
  /** Number of rows to load; rows past the sheet's own `rowCount` are ignored. */
  rowCount: number;
  /**
   * Values by column key, entry `i` for row `i`. A key the sheet does not
   * define is ignored; a missing key or a short array leaves those cells empty.
   */
  columns: Record<string, ArrayLike<CellScalar | CellValue>>;
  /** The columns whose texts are numbers or dates. */
  columnTypes?: DataColumnTypes;
}

/** One half-open run of workbook columns, in stable sheet order. */
export interface DataSourceColumnBand {
  /** Zero-based workbook column index of the first key. */
  start: number;
  /** Exclusive workbook column index after the last key. */
  end: number;
  /** Stable workbook column keys for every index in `[start, end)`. */
  keys: readonly string[];
}

/** Cancellable sheet rectangle requested from a DataSource. */
export interface DataSourceRequest {
  /** Stable ID of the sheet the rows are for. */
  sheet: SheetId;
  /** Inclusive row index. */
  start: number;
  /** Exclusive row index. */
  end: number;
  /** Exact visible, frozen, or prefetched column runs required by the Grid. */
  columns: readonly DataSourceColumnBand[];
  /** Aborts when the grid no longer needs the rows, for example after a scroll away. */
  signal: AbortSignal;
  /**
   * The grid's data revision when it asked; cells changed after it keep their
   * local value when the page arrives.
   */
  revision: number;
}

/** One resolved rectangular page returned by a DataSource. */
export interface DataSourcePage {
  /** Inclusive row index of the first returned row. */
  start: number;
  /** Exact column runs represented by every returned row. */
  columns: readonly DataSourceColumnBand[];
  /** One object per row from `start` on, keyed by the column keys in `columns`. */
  rows: readonly RowData[];
  /** Your own version tag for the data the page was read from; the grid does not read it. */
  revision?: string | number;
}

/** Declares whether a source can load only the requested column runs. */
export interface DataSourceCapabilities {
  /**
   * Whether `getRows` can return only some columns. `"windowed"` when `getRows`
   * can return only the requested column runs; `"full-width"` when every
   * request must cover all columns.
   */
  columns: "windowed" | "full-width";
}

/**
 * Your callback that loads pages of cells as the user scrolls; each request can be cancelled.
 *
 * @example
 * ```ts
 * import type { DataSource, RowData } from "@sheetwrite/core";
 *
 * const rows: RowData[] = [{ amount: 12 }, { amount: 18 }];
 * const datasource: DataSource = {
 *   capabilities: { columns: "windowed" },
 *   async getRows(request) {
 *     request.signal.throwIfAborted();
 *     return {
 *       start: request.start, columns: request.columns,
 *       rows: rows.slice(request.start, request.end).map((row) =>
 *         Object.fromEntries(request.columns.flatMap((band) =>
 *           band.keys.map((key) => [key, row[key] ?? null])))),
 *     };
 *   },
 * };
 * ```
 * @see GridOptions.datasource
 * @see DataSourceRequest
 */
export interface DataSource {
  /** Which requests this source can answer. */
  readonly capabilities: DataSourceCapabilities;
  /** The columns whose texts are numbers or dates. */
  readonly columnTypes?: DataColumnTypes;
  /**
   * Whether the grid asks again by itself when `getRows` fails: after 1, 2, 4,
   * 8 and 16 seconds, while it still needs the rows. Defaults to `true`; set
   * `false` when `getRows` has its own retries. It never asks again after an
   * error whose `retryable` is `false`.
   */
  readonly retry?: boolean;
  /** Loads the requested rows and columns; implementations should stop work when its signal aborts. */
  getRows(request: DataSourceRequest): Promise<DataSourcePage>;
}

/** A failed `DataSource.getRows` request, as the `datasource-error` event reports it. */
export interface DataSourceErrorEvent {
  /** The request that failed. */
  request: Omit<DataSourceRequest, "signal">;
  /** Why it failed; `cause` is what `getRows` threw. */
  error: SheetwriteError;
  /**
   * Milliseconds until the grid asks for the rows again, or `null` when it does
   * not do so by itself. `grid.refresh()` asks at once.
   */
  retryInMs: number | null;
}

/** Dense or allocation-lazy paged storage policy for datasource cells. */
export interface DataSourceStorageOptions {
  /** Storage engine. Dense is the default. */
  mode?: "dense" | "paged";
  /** Paged row chunk size; defaults to 4,096 and is normalized to a power of two. */
  chunkRows?: number;
  /** Per-sheet clean-chunk cache budget; defaults to 32 MiB. Sparse local edits are accounted separately; dirty and visible chunks may exceed it. */
  cacheBytes?: number;
  /**
   * How many changed cells a paged sheet holds until they are confirmed as saved; defaults to
   * 1,000,000. An edit that would hold more is refused. Undo and redo never are.
   */
  dirtyCellLimit?: number;
}
