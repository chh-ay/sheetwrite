// XLSX backend contracts shared by core's XLSX bridge and the XLSX add-on.
// No runtime values live here.

import type { CheckedSnapshot } from "../snapshot-check.js";
import type { CellScalar } from "./cell.js";
import type { ChartView } from "./chart.js";
import type { SheetId } from "./coordinates.js";
import type { DashboardExport } from "./dashboard.js";
import type { DecodedStoredTable, StoredTable } from "./data-model.js";
import type { ColumnarData } from "./data.js";
import type { Workbook, WorkbookSnapshot, XlsxSourcePart } from "./document.js";
import type { PowerQueryCodec } from "./query.js";
import type { Store } from "./store.js";

/** Resource dimensions bounded by every XLSX import and export path. */
export interface XlsxResourceLimits {
  /** Compressed workbook input bytes; defaults to 32 MiB. */
  maxInputBytes: number;
  /** Encoded workbook output bytes; defaults to 128 MiB. */
  maxOutputBytes: number;
  /** ZIP archive entries; defaults to 1,024. */
  maxArchiveEntries: number;
  /** Uncompressed bytes in any one ZIP entry; defaults to 256 MiB. */
  maxEntryUncompressedBytes: number;
  /** Aggregate uncompressed ZIP entry bytes; defaults to 512 MiB. */
  maxTotalUncompressedBytes: number;
  /** Compressed bytes of parts kept as they are; defaults to 64 MiB. */
  maxPreservedBytes: number;
  /** Uncompressed-to-compressed ratio for one ZIP entry; defaults to 100. */
  maxCompressionRatio: number;
  /** Workbook worksheets; defaults to 256. */
  maxSheets: number;
  /** Rows in any worksheet; 1,048,576 by default and at most. */
  maxRowsPerSheet: number;
  /** Columns in any worksheet; 16,384 by default and at most. */
  maxColumnsPerSheet: number;
  /** Cells accounted by the active conversion path; defaults to 4,194,304. */
  maxCells: number;
  /** Aggregate merged ranges; defaults to 100,000. */
  maxMerges: number;
  /** Shared-string table entries; defaults to 1,000,000. */
  maxSharedStrings: number;
  /** Style-related records; defaults to 65,536. */
  maxStyles: number;
  /**
   * Elements held at once in any one XML part; defaults to 2,000,000. A
   * worksheet's rows are released once read.
   */
  maxXmlElements: number;
  /** Element nesting depth in any one XML part; defaults to 64. */
  maxXmlDepth: number;
  /** Attributes on any one XML element; defaults to 128. */
  maxXmlAttributesPerElement: number;
  /** UTF-8 text bytes in one XML element or attribute; defaults to 16 MiB. */
  maxXmlTextBytes: number;
}

/** Pluggable XLSX table export backend. */
export interface XlsxTableExportBackend {
  /** Short backend name; failures carry it in their `context.backend`. */
  name: string;
  /** Writes the workbook's active sheet as a one-sheet `.xlsx` table, header row first. */
  toXlsxTable(workbook: Workbook, store: Store, options?: XlsxWorkbookOptions): Promise<Uint8Array>;
  /** The same file as `toXlsxTable`, yielded in chunks; without it, `toXlsxTableStream` throws. */
  toXlsxTableStream?(
    workbook: Workbook,
    store: Store,
    options?: XlsxWorkbookOptions,
  ): AsyncIterable<Uint8Array>;
}

/**
 * Pluggable table import backend. Parses raw `.xlsx` bytes into the same
 * `ColumnarData` shape `fromCsv` returns, so your import code can stay
 * format-agnostic.
 */
export interface XlsxTableImportBackend {
  /** Short backend name; failures carry it in their `context.backend`. */
  name: string;
  /** Reads the first sheet, using the first row's text as column keys. */
  fromXlsxTable(
    data: ArrayBuffer | Uint8Array,
    options?: XlsxWorkbookOptions,
  ): Promise<ColumnarData>;
}

/** Structured fidelity warning emitted during XLSX conversion. */
export interface XlsxWorkbookWarning {
  /**
   * What was lost or changed, such as `rich-text` when formatted runs became
   * plain text, or `formula-loss` when a formula Excel refuses was dropped and
   * its cell kept its value. `model-loss` names a table of Excel's data model
   * that the file held but the export does not write: after an edit, the
   * export writes Sheetwrite's data model, which cannot hold it.
   */
  code:
    | "boolean-literal"
    | "rich-text"
    | "hyperlink"
    | "unsupported-cell-value"
    | "unsupported-feature"
    | "external-relationship"
    | "external-formula"
    | "format-loss"
    | "formula-loss"
    | "validation-loss"
    | "invalid-metadata"
    | "query-loss"
    | "model-loss";
  /** One English sentence for logs; match on `code`, not on this text. */
  message: string;
  /** Name of the worksheet the warning is about, when it is about one. */
  sheet?: string;
  /** A1-style reference of the cell, such as `B4`, when the warning is about one cell. */
  cell?: string;
  /** The defined name the warning is about, when it is about one. */
  name?: string;
  /**
   * What the export drops that the opened file held, in words a user reads,
   * such as `Data Model table from Excel: Query`, when the warning loses
   * data. Pass the warnings to `Grid.confirmXlsxExport` before writing the
   * file, so the user can choose not to save.
   */
  lost?: string;
  /** Path of the package part inside the `.xlsx` file, such as `xl/comments1.xml`. */
  part?: string;
}

/** Shared options passed to every registered table and workbook XLSX backend. */
export interface XlsxWorkbookOptions {
  /**
   * Checked before the work and once per ZIP entry, worksheet and chunk of
   * cells. After it fires, the call rejects (or the stream errors) with
   * `signal.reason`, not with a `SheetwriteError`.
   */
  signal?: AbortSignal;
  /** Cells accounted by the active conversion path; defaults to 4,194,304. */
  maxCells?: number;
  /** Positive overrides for every XLSX resource dimension except `maxCells`. */
  resourceLimits?: Partial<Omit<XlsxResourceLimits, "maxCells">>;
  /**
   * Called for each fidelity warning as it happens, at most 64 times per call;
   * the conversion goes on after each one.
   */
  onWarning?: (warning: XlsxWorkbookWarning) => void;
  /**
   * Power Query translation for saved queries, such as `loadPowerQueryCodec()`
   * from `@sheetwrite/queries`. Without it, import keeps query parts as they
   * are, and export writes them back only while `workbook.queries` is
   * unchanged since import.
   */
  powerQuery?: PowerQueryCodec;
  /**
   * How export compresses the parts of the file; import ignores it.
   * `"deterministic"`, the default, uses the bundled `fflate` codec, so one
   * workbook gives the same bytes in every runtime. `"native"` uses the
   * runtime's `CompressionStream` where it has one, and `fflate` elsewhere.
   * It is faster, but the compressed bytes differ between runtimes and can
   * change when the runtime is updated. The parts of the file, and what Excel
   * reads from them, are the same.
   */
  compression?: "deterministic" | "native";
}

/** @internal One installed spill and the values it shows now. */
export interface XlsxSpillExport {
  /** Row of the formula that spills. */
  readonly row: number;
  /** Column of the formula that spills. */
  readonly col: number;
  /** Rows the spill covers, the formula's own row included. */
  readonly rows: number;
  /** Columns the spill covers, the formula's own column included. */
  readonly cols: number;
  /** Every covered cell's value, row by row: the formula's own value first. */
  readonly values: readonly CellScalar[];
}

/** @internal One formula cell and the value it shows now. */
export interface XlsxFormulaValueExport {
  /** Row of the formula. */
  readonly row: number;
  /** Column of the formula. */
  readonly col: number;
  /** The formula's value, as the grid shows it. */
  readonly value: CellScalar;
  /**
   * For a formula that shows `#SPILL!` because something blocks its spill:
   * the rows and columns the spill would cover. Excel files keep the size
   * beside the error.
   */
  readonly blockedSpill?: { readonly rows: number; readonly cols: number };
  /**
   * For a formula that shows `#CALC!` by itself, not passed on from another
   * cell: why, as the sub-type Excel files keep beside the error (1 a nested
   * array, 3 an empty array, 24 a LAMBDA that nothing called).
   */
  readonly calcSubType?: number;
  /**
   * Whether Excel calculates the formula always: it is volatile, part of a
   * circular reference or a blocked spill, or reads such a formula. Excel
   * stores it `ca="1"`.
   */
  readonly calculateAlways?: true;
}

/**
 * What core tells an XLSX workbook backend about a snapshot it built for this
 * export call. Core fills it; a backend only reads it.
 */
export interface XlsxWorkbookExportContext {
  readonly sourceTracked?: boolean;
  /** Static content of each dashboard sheet, which only core can compute. */
  readonly dashboards?: readonly DashboardExport[];
  /**
   * Current output of each worksheet pivot, by sheet. Each item's `id` is a
   * pivot ID and its cells start at the pivot's anchor. The export writes them
   * for pivots it keeps in Sheetwrite metadata, as Excel files carry a pivot's
   * output as cell values.
   */
  readonly pivotOutputs?: readonly DashboardExport[];
  /** The resolved view of each worksheet chart over a pivot, by sheet and chart ID. */
  readonly pivotCharts?: ReadonlyMap<SheetId, ReadonlyMap<string, ChartView>>;
  /**
   * The resolved view of each worksheet chart over cells, by sheet and chart
   * ID. Excel files cache a chart's points in its series, and Excel applies
   * some chart settings, such as a deleted legend entry, only with the cache.
   */
  readonly chartViews?: ReadonlyMap<SheetId, ReadonlyMap<string, ChartView>>;
  /** The rows each worksheet AutoFilter hides, by sheet; Excel stores them hidden. */
  readonly filteredRows?: ReadonlyMap<SheetId, readonly number[]>;
  /**
   * The installed spills of each worksheet, by sheet. Excel marks their
   * formulas as dynamic arrays and keeps their values in the covered cells.
   */
  readonly spills?: ReadonlyMap<SheetId, readonly XlsxSpillExport[]>;
  /**
   * The current value of each worksheet formula and cell reference, by sheet.
   * Excel files cache them in each formula cell, so previews and readers that
   * don't calculate show the values.
   */
  readonly formulaValues?: ReadonlyMap<SheetId, readonly XlsxFormulaValueExport[]>;
  /**
   * The values of each calculated column of the data model, by its ID, one
   * per data row of its table. Excel's model stores a calculated column's
   * values beside its formula.
   */
  readonly calculatedColumns?: ReadonlyMap<string, readonly CellScalar[]>;
}

/** Optional backend for complete workbook XLSX import and export. */
export interface XlsxWorkbookBackend {
  /** Short backend name; failures carry it in their `context.backend`. */
  name: string;
  /** Writes a whole workbook snapshot, formulas included, to `.xlsx` bytes. */
  toXlsxWorkbook(
    snapshot: WorkbookSnapshot,
    options?: XlsxWorkbookOptions,
    context?: XlsxWorkbookExportContext,
  ): Promise<Uint8Array>;
  /** Reads every sheet of `.xlsx` bytes into a workbook snapshot, formulas included. */
  fromXlsxWorkbook(
    data: ArrayBuffer | Uint8Array,
    options?: XlsxWorkbookOptions,
  ): Promise<WorkbookSnapshot>;
  /** The same file as `toXlsxWorkbook`, yielded in chunks; without it, `toXlsxWorkbookStream` throws. */
  toXlsxWorkbookStream?(
    snapshot: WorkbookSnapshot,
    options?: XlsxWorkbookOptions,
    context?: XlsxWorkbookExportContext,
  ): AsyncIterable<Uint8Array>;
  /** Reads a `Blob` directly; without it, `fromXlsxWorkbookFile` reads the whole file into memory first. */
  fromXlsxWorkbookFile?(file: Blob, options?: XlsxWorkbookOptions): Promise<WorkbookSnapshot>;
  /**
   * Checks the kept XLSX parts of a snapshot as a store loads it, without
   * keeping inflated bytes. Sheetwrite calls it; your code does not need to.
   *
   * @internal
   */
  verifySource?(snapshot: WorkbookSnapshot): WorkbookSnapshot["workbook"]["xlsxSource"];
  /**
   * `fromXlsxWorkbookFile` for the grid's own File > Open, up to its last
   * step. It resolves once the file is read; calling the result validates
   * the snapshot the reader built (`checkBuiltWorkbookSnapshot`) and returns
   * the check, so the store that loads the snapshot next does not validate
   * every cell a second time. File > Open calls it and admits the check in
   * one synchronous step. Sheetwrite calls this method; implementing it in
   * your own backend is not supported.
   *
   * @internal
   */
  readCheckedFile?(file: Blob, options?: XlsxWorkbookOptions): Promise<() => CheckedSnapshot>;
}

/**
 * Reads the rows of stored tables, the tables only Excel's data model holds,
 * from the workbook's kept data model part. A store calls it each time it
 * loads such a workbook.
 */
export interface XlsxModelStoreReader {
  /**
   * Reads the rows of `tables` from `part`, the kept `xl/model/item.data`:
   * one entry per table, in the order of `tables`. Rejects with an error
   * that says what could not be read.
   */
  decodeStoredTables(
    part: XlsxSourcePart,
    tables: readonly StoredTable[],
    signal?: AbortSignal,
  ): Promise<DecodedStoredTable[]>;
}
