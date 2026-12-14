// Row, columnar, datasource, and aggregate contracts for @sheetwrite/core.
// No runtime values live here.

import type { CellScalar, CellStyle, CellValue } from "./cell.js";
import type { SheetId } from "./coordinates.js";

/** Column aggregate operation for `Grid.aggregate` / `Store` data ops. */
export type AggregateOp = "sum" | "avg" | "min" | "max" | "count";

/** Datasource cell value with optional cell-specific styling. */
export type DataCell = CellScalar | CellValue | { value: CellValue; style?: CellStyle };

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
  /** Version of the paging API. */
  protocol: 2;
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
  /** Version of the paging API. */
  protocol: 2;
  /** Inclusive row index of the first returned row. */
  start: number;
  /** Exact column runs represented by every returned row. */
  columns: readonly DataSourceColumnBand[];
  /** One object per row from `start` on, keyed by the column keys in `columns`. */
  rows: RowData[];
  /** Your own version tag for the data the page was read from; the grid does not read it. */
  revision?: string | number;
}

/** Declares whether a source can load only the requested column runs. */
export interface DataSourceCapabilities {
  /** Version of the paging API; must be `2`. */
  protocol: 2;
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
 *   capabilities: { protocol: 2, columns: "windowed" },
 *   async getRows(request) {
 *     request.signal.throwIfAborted();
 *     return {
 *       protocol: 2, start: request.start, columns: request.columns,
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
  /** Loads the requested rows and columns; implementations should stop work when its signal aborts. */
  getRows(request: DataSourceRequest): Promise<DataSourcePage>;
}

/** Dense or allocation-lazy paged storage policy for datasource cells. */
export interface DataSourceStorageOptions {
  /** Storage engine. Dense is the default. */
  mode?: "dense" | "paged";
  /** Paged row chunk size; defaults to 4,096 and is normalized to a power of two. */
  chunkRows?: number;
  /** Per-sheet clean-chunk cache budget; defaults to 32 MiB. Sparse local edits are accounted separately; dirty and visible chunks may exceed it. */
  cacheBytes?: number;
  /** Maximum sparse local edits retained outside the clean page cache. Defaults to 1,000,000. */
  dirtyCellLimit?: number;
}
