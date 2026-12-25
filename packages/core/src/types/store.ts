// Visible-window and storage contracts for @sheetwrite/core.
// No runtime values live here.

import type { CellErrorCode, CellScalar, Column } from "./cell.js";
import type { ChartRenderer, ChartViewProvider } from "./chart.js";
import type { CellAddress, SheetId } from "./coordinates.js";
import type {
  DocumentOp,
  MutationPolicyMode,
  ProtectionResolver,
  Workbook,
  WorkbookSnapshot,
} from "./document.js";
import type { PaintedStyle } from "./painted-style.js";
import type { Style } from "./style.js";
import type {
  ApplyTransactionResult,
  ChangeEvent,
  Transaction,
  TransactionApplicationOptions,
} from "./transaction.js";

/** Creates a chart provider owned and disposed by one renderer or app. */
export type ChartViewProviderFactory = (store: Store) => ChartViewProvider;

/**
 * Creates the chart renderer of one grid. The grid disposes it. It lives next
 * to `ChartViewProviderFactory` because the chart type domain cannot read `Store`.
 */
export type ChartRendererFactory = (store: Store) => ChartRenderer;

/** Retained logical payload and allocated capacity attributed to one exclusive owner. */
export interface ResourceOwnerBytes {
  /** Name of the part of the engine that owns the memory, such as a cell store. */
  readonly owner: string;
  /** Bytes containing live logical payload. Never includes runtime observations. */
  readonly logicalBytes: number;
  /** Container capacity owned exclusively by this owner. */
  readonly allocatedBytes: number;
  /** Number of items the owner holds, such as cells or strings. */
  readonly entries: number;
  /** How the byte counts were measured, from exact capacity to an entry count only. */
  readonly measurement:
    | "exact-capacity"
    | "hash-capacity-v1"
    | "typed-array-byte-length"
    | "utf16-upper-bound"
    | "entry-count-only";
}

/**
 * One rectangular window of resolved cells, returned by `Store.getVisibleWindow`
 * in a single call. The renderer paints from this view and MUST NOT call
 * `Store.getCell` per cell. `styleIds` are view-local indices into this view's
 * compact `styles` dictionary; on the worker renderer path, `styleIds.buffer` is
 * transferred during paint, so main-thread code must not read it after `paint`.
 *
 * Lifetime: valid until the next store mutation or window refresh.
 */
export interface VisibleWindowView {
  /** Stable ID of the sheet the window is read from. */
  sheet: SheetId;
  /** end-exclusive row range */
  rows: { start: number; end: number };
  /** visible column indices, in paint order */
  cols: readonly number[];
  /** row-major resolved values, length `(end-start) * cols.length` */
  values: ArrayLike<CellScalar>;
  /** row-major view-local style ids, same length as `values` */
  styleIds: Uint32Array;
  /** How the cells look, that of their column included; indexed by `styleIds`. */
  styles: readonly PaintedStyle[];
  /** Raw cell tags for worker transfer; internal fast path. */
  valueKinds?: Uint8Array;
  /** Raw numeric payloads for worker transfer; internal fast path. */
  numberValues?: Float64Array;
  /** Store-wide u32 epoch issuing the raw IDs; clear ID caches whenever it changes. */
  stringPoolEpoch: number;
  /** Raw string-pool ids valid only in `stringPoolEpoch`; `0xffffffff` means none. */
  stringPoolIds?: Uint32Array;
  /** Raw local-string indices for formula errors; `-1` means none. */
  stringLocalIds?: Int32Array;
  /** IDs resolved in `stringPoolEpoch`, safe for cache updates after epoch invalidation. */
  stringPoolUpdateIds?: Uint32Array;
  /** String values parallel to `stringPoolUpdateIds`. */
  stringPoolUpdateValues?: readonly string[];
  /** Local non-pooled strings, currently formula error sentinels. */
  localStrings?: readonly string[];
  /** Internal count of WASM boundary calls used to produce this window. */
  ffiCalls?: number;
  /** Every wasm-bindgen method/accessor/free crossing used by diagnostics. */
  ffiBoundaryCalls?: number;
  /** Exact copied input bytes for this packed boundary operation. */
  ffiInputBytes?: number;
  /** Exact copied output bytes for this packed boundary operation. */
  ffiOutputBytes?: number;
  /** Largest individual copied buffer/string payload in this operation. */
  ffiLargestTransferBytes?: number;
}

/** What a window's numbers show, by the offset of their cell in `values`. */
export interface WindowNumbers {
  /**
   * The text of each number, and of each text its format changes; `#` fills the
   * cell, as for a date Excel cannot show.
   */
  readonly texts: readonly (string | undefined)[];
  /** Excel's color number of the format's section, 1 to 56, or 0. */
  readonly colors: Uint8Array;
  /**
   * For General numbers that may not fit their column: their texts in less
   * room, first for one character besides a minus sign, then for two, and so on.
   */
  readonly narrow: Map<number, readonly string[]>;
}

/** A window ready to paint: its numbers have their texts. */
export interface PaintedWindow extends VisibleWindowView {
  readonly numbers: WindowNumbers;
}

interface ClipboardFormulaEntry {
  readonly offset: number;
  readonly source: string;
}

/** Packed base-state selection read used by clipboard serialization. */
export interface ClipboardWindowView {
  readonly sheet: SheetId;
  readonly viewRows: { start: number; end: number };
  readonly dataRows: Uint32Array;
  readonly cols: readonly number[];
  readonly values: ArrayLike<CellScalar>;
  readonly styleIds: Uint32Array;
  readonly styles: readonly Style[];
  /** `1` for runtime spill children that have no independent clipboard identity. */
  readonly spillDerived: Uint8Array;
  readonly formulas: readonly ClipboardFormulaEntry[];
  /**
   * The cells that hold a typed error constant, such as `#N/A`, by offset.
   * Absent from a store that reads no typed errors.
   */
  readonly errors?: readonly { readonly offset: number; readonly error: CellErrorCode }[];
  readonly ffiCalls: number;
  readonly transferredElements: number;
}

/** The value a cell shows and the cell's own format. */
export interface ResolvedCell {
  /** The value shown in the cell: a formula's result, or the literal itself. */
  resolved: CellScalar;
  /** The cell's own format, or `null` where it shows that of its column. */
  style: Style | null;
  /**
   * The typed error constant the cell holds, such as `#N/A`; `resolved` is
   * its text. Absent for any other cell, a formula's error result included.
   */
  error?: CellErrorCode;
}

/** Datasource loading state for a resolved cell. */
export type CellLoadState = "unloaded" | "loaded-empty" | "loaded-value" | "local-edit";

/** Allocation and load statistics for one paged datasource sheet. */
export interface PagedStoreStats {
  /** Number of row chunks currently held in memory. */
  chunks: number;
  /** Number of cells loaded from the data source. */
  loadedCells: number;
  /** Number of cells edited locally and not yet acknowledged. */
  dirtyCells: number;
  /** Bytes allocated for the loaded chunks. */
  allocatedBytes: number;
  /** Sparse local-edit overlay bytes, excluded from the clean chunk cache budget. */
  dirtyAllocatedBytes: number;
  /** `true` when every row of the sheet is loaded. */
  fullyLoaded: boolean;
}

/** Whether a query is complete for the currently loaded datasource pages. */
export type QueryCapability =
  | { status: "complete" }
  | { status: "incomplete"; loadedCells: number; totalCells: number };

/** The workbook's columnar storage: read cells, apply transactions and subscribe to changes. */
export interface Store {
  /** The workbook model: its sheets, columns and metadata, without cell values. */
  getWorkbook(): Workbook;
  /**
   * Read one cell. For interactions, API reads, and tests.
   * NOT for the render hot path — renderers use `getVisibleWindow`.
   */
  getCell(addr: CellAddress): ResolvedCell;
  /** Formula source at `addr`, or null when the cell is not a formula. */
  getFormula(addr: CellAddress): string | null;
  /** Owning dynamic-array formula cell, or null when `addr` is not spilled. */
  getSpillAnchor(addr: CellAddress): CellAddress | null;
  /**
   * The circular references of the workbook: each loop's cells, sheet by
   * sheet in row-major order. A formula on a loop, or one that reads a loop,
   * shows 0 while iterative calculation is off, as in Excel; a formula that
   * only reads a loop is in none of them. Empty when there is none.
   *
   * @example
   * ```ts
   * import type { Store } from "@sheetwrite/core";
   *
   * function describeLoops(store: Store): string[] {
   *   return store
   *     .circularReferences()
   *     .map((cells) => cells.map((cell) => `${cell.sheet}!R${cell.row + 1}C${cell.col + 1}`).join(", "));
   * }
   * ```
   */
  circularReferences(): readonly (readonly CellAddress[])[];
  /**
   * Recompute volatile formulas (`TODAY`, `NOW`, `RAND`, `RANDBETWEEN`, `RANDARRAY`,
   * `OFFSET`, `INDIRECT`) from one captured instant. `TODAY` and `NOW` show it in local time, as in Excel.
   * Edits already recompute volatile formulas and read the clock once per
   * recalculation; this call uses `now` instead, until the next edit.
   */
  recalculateVolatile(now?: Date): void;
  /** Bulk read of a visible window; the only read a renderer should use per frame. */
  getVisibleWindow(
    sheet: SheetId,
    rows: { start: number; end: number },
    cols: readonly number[],
  ): VisibleWindowView;
  /**
   * Optional packed window of rows in data order, used by file export. Unlike
   * `getVisibleWindow`, sort/filter state never remaps `rows`.
   */
  getDataWindow?(
    sheet: SheetId,
    rows: { start: number; end: number },
    cols: readonly number[],
  ): VisibleWindowView;
  /**
   * Optional packed clipboard read. A custom store may omit it; copy then
   * reads each cell through the per-cell `Store` reads. With `dataRows`,
   * `viewRows` are data rows, read in sheet order with the rows the view
   * hides, as a copy over rows hidden by hand takes them.
   */
  getClipboardWindow?(
    sheet: SheetId,
    viewRows: { start: number; end: number },
    cols: readonly number[],
    options?: { readonly dataRows?: boolean },
  ): ClipboardWindowView;
  /**
   * Ensure a sheet can address at least `columns.length` columns without
   * producing user changes or dirty patches. Used for presentation padding.
   */
  ensureColumns(sheet: SheetId, columns: readonly Column[]): void;
  /**
   * Apply a low-level storage transaction.
   *
   * This bypasses Grid read-only checks and Grid undo/redo history. Use
   * `Grid.applyTransaction` for normal edits from your code.
   * Queued and flushed at a barrier — never reentrant.
   */
  applyTransaction(
    tx: Transaction,
    options?: TransactionApplicationOptions,
  ): ApplyTransactionResult;
  /**
   * Set your own rule for edits to protected ranges. The resolver is synchronous
   * so every local mutation ingress shares one atomic commit barrier.
   */
  setProtectionResolver?(resolver: ProtectionResolver | undefined, mode?: MutationPolicyMode): void;
  /** Calls `fn` after each committed transaction; returns a function that removes it. */
  on(evt: "change", fn: (event: ChangeEvent) => void): () => void;
  /**
   * Opt in to per-cell before/after capture for `setBlock`, `restoreBlock`,
   * `clearRange`, `moveCells`, `moveRows`, `moveColumns` and `permuteRows`, so
   * {@link ChangeEvent.changes} lists every cell they change. Capture reads
   * each cell before the write, so it is off unless the grid has a row
   * bridge: `Sheetwrite` with `getRowId`, or `SheetwriteGrid` with `rowBridge`.
   */
  setDetailedChangeCapture?(enabled: boolean): void;
  /** Explicit partial-data state for paged datasource stores. */
  queryCapability?(sheet: SheetId): QueryCapability;
  /**
   * Loaded/empty/local state. A cell the grid shows loading is `"unloaded"`:
   * on a dense sheet, an empty cell of the active sheet whose datasource page
   * has not arrived; without a datasource, a dense store reports it loaded.
   */
  getCellLoadState?(addr: CellAddress): CellLoadState;
  /** Release sparse paged edits after server acknowledgement. */
  acknowledgeOperations?(operations: readonly DocumentOp[], storageRevision?: bigint): void;
  /** The document as plain JSON, the same for the same workbook every time. */
  exportSnapshot?(): WorkbookSnapshot;
  /** Displayed row count after any active sort/filter view. */
  viewRowCount(sheet: SheetId): number;
}
