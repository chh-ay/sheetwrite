import type * as WasmExports from "./pkg/sheetwrite_wasm.js";

export * from "./pkg/sheetwrite_wasm.js";

/** Sources accepted by asynchronous initialization: a fetchable URL/request/response, raw module bytes, or a precompiled `WebAssembly.Module`. */
export type { InitInput } from "./pkg/sheetwrite_wasm.js";

/** Raw module output of initialization, used by the loader: the generated wasm-bindgen exports and the linear memory, not API to call. */
export type { InitOutput } from "./pkg/sheetwrite_wasm.js";

/** Sources accepted by synchronous initialization: raw module bytes or a precompiled `WebAssembly.Module`. */
export type { SyncInitInput } from "./pkg/sheetwrite_wasm.js";

/**
 * Initialize the WASM module. Idempotent and re-entrant: concurrent
 * same-source callers share one in-flight init; a concurrent different-source
 * call rejects; a different-source call after success warns and no-ops; a
 * rejected init is retryable. When `source` is omitted the loader picks the
 * right strategy for the runtime.
 *
 * @example
 * ```ts
 * import { initSheetwrite } from "@sheetwrite/core";
 *
 * await initSheetwrite();
 * ```
 * @see /docs/start/installation/
 *
 * @param source - Where the WASM comes from: a URL, a `Request`, the
 *   primary module's bytes, or the whole engine compiled ({@link EngineModules}).
 *   Omitted, the package's own `engine.wasm` is loaded.
 */
export declare function load(source?: EngineSource): Promise<void>;

/**
 * Where the engine's WASM comes from: the primary module's location or bytes,
 * from which the families load next to it, or the whole engine compiled.
 */
export type EngineSource = BufferSource | URL | string | Request | EngineModules;

/**
 * The whole engine compiled: the primary module and every family. With it the
 * engine reads and fetches no `.wasm` file, so it runs where compiling WASM
 * from bytes is not allowed, such as Cloudflare Workers, and one compiled set
 * can serve every worker. `@sheetwrite/wasm/modules` exports one built with
 * `import source`.
 *
 * @example
 * ```ts
 * import { initSheetwrite } from "@sheetwrite/core";
 * import { engineModules } from "@sheetwrite/wasm/modules";
 *
 * await initSheetwrite({ source: engineModules });
 * ```
 */
export interface EngineModules {
  /** `@sheetwrite/wasm/engine.wasm`, compiled. */
  readonly engine: WebAssembly.Module;
  /** Each family's `@sheetwrite/wasm/families/<family>.wasm`, compiled. */
  readonly families: Readonly<Record<EngineFamily, WebAssembly.Module>>;
}

/** An engine download that a page's HTML started. */
export interface PageDownload {
  /** The address the page asked for. After a redirect, `Response.url` is another one. */
  readonly address: URL;
  /** The answer, or nothing when the request failed. */
  readonly response: Promise<Response | void>;
}

declare global {
  /**
   * The engine download that the page's HTML started, for the loader to take
   * over; it sets `null` with the first download. `engineDownloadScript` from
   * `@sheetwrite/core/engine-download` writes the script that sets it.
   */
  var sheetwriteEngineDownload: PageDownload | null | undefined;
}

/**
 * Whether the WASM module has finished initializing.
 *
 * @returns `true` once a `load` or `createEngine` call has succeeded.
 */
export declare function isLoaded(): boolean;

/** Engine objects and caches owned by one independently collectible WASM instance. */
export type EngineInstance = Omit<typeof WasmExports, "default"> & {
  getModule(): WebAssembly.Module;

  getMemory(): WebAssembly.Memory;

  /** Drop all glue roots after releasing owned resources. This instance is then unusable. */
  retire(): void;

  /**
   * Calls `listener` with everything that a call into this instance throws, before the caller
   * gets it. A later listener replaces it.
   */
  onFailedCall(listener: (error: unknown) => void): void;
};

/**
 * Initialize a fresh engine; a compiled module can be reused without retaining its memory.
 *
 * @param source - Where the engine's WASM comes from, as for `load`, or the
 *   compiled primary of a running engine (`getModule()`) to reuse it. On that
 *   path only the primary is reused: a family not loaded yet still loads from
 *   its file. To hand over every module, pass {@link EngineModules}.
 * @returns The new engine, with its own memory; `retire()` releases it.
 */
export declare function createEngine(
  source?: EngineSource | WebAssembly.Module,
): Promise<EngineInstance>;

/**
 * `createEngine` with the compiled primary of a running engine, without waiting.
 *
 * @param module - The running engine's `getModule()`.
 * @returns The new engine, with its own memory; `retire()` releases it.
 */
export declare function createEngineFromModule(module: WebAssembly.Module): EngineInstance;

/**
 * A family of engine functions in its own module, loaded when a formula
 * first needs it. Keep in step with `families.json`; the build checks it.
 */
export type EngineFamily =
  | "stats"
  | "finance"
  | "engineering"
  | "math"
  | "array"
  | "lambda"
  | "text"
  | "dates"
  | "database"
  | "pivot"
  | "xlsx"
  | "memory"
  | "dax"
  | "forecast"
  | "csv"
  | "objects"
  | "search"
  | "xlsxImport"
  | "xlsxExport"
  | "dataModel";

/** Every family, by its bit in the engine's masks. */
export declare const FAMILY_NAMES: readonly EngineFamily[];

/** Each family's bit in the engine's resident and pending masks. */
export declare const FAMILY_BITS: Readonly<Record<EngineFamily, number>>;

/** The family modules of this package, shared by every engine instance. */
export declare const families: {
  /**
   * Fetches and compiles `names` once, then installs each in every live engine
   * instance as it arrives. Rejects when one failed, after the others arrived.
   */
  load(names: readonly EngineFamily[]): Promise<number>;
  /**
   * Loads the families engine calls asked for since the last check, and
   * `names`. A family that failed is tried again after 1, 2, 4 and 8 seconds,
   * when the browser is back online, and by a call with `retry`.
   */
  loadPending(options?: { names?: readonly EngineFamily[]; retry?: boolean }): Promise<number>;
  /** Whether `name` is installed in every engine instance. */
  isResident(name: EngineFamily): boolean;
  /** Calls `listener` with the bits of the families that arrive. */
  onResident(listener: (mask: number) => void): () => void;
  /**
   * Calls `listener` after an engine call that needs a family which isn't there, and at once if
   * one already did. Nothing loads by itself: the listener calls {@link loadPending}, and hears of
   * no other family until it has.
   */
  onAsked(listener: () => void): void;
  /** Calls `listener` once per outage of {@link loadPending}, when its own tries are used up. */
  onFailure(listener: (names: EngineFamily[], error: unknown) => void): () => void;
  /**
   * Calls `listener` with `true` when a {@link loadPending} begins to wait for a family, and with
   * `false` once all of them have arrived or an outage is reported. Tells
   * `true` at once if that wait has already begun.
   */
  onAwaiting(listener: (isAwaiting: boolean) => void): () => void;
  /** Whether such an outage was reported and lasts. */
  hasFailed(): boolean;
};

/**
 * One rectangle of cells, every cell in it, for {@link setBlockCells} and
 * {@link setColumnBlockCells}. Each array holds one entry per cell, in the
 * order the function names: row by row, or column by column.
 */
export interface CellBlock {
  /** The first row of the block, from 0. */
  row: number;
  /** The first column of the block, from 0. */
  col: number;
  /** The rows in the block. */
  rows: number;
  /** The columns in the block. */
  cols: number;
  /** The kind of each cell: 0 blank, 1 number, 2 text, 3 boolean. */
  kinds: Uint8Array;
  /** The number of each number cell, and 1 or 0 for a boolean. Omitted, every number is 0. */
  numbers?: Float64Array;
  /** The text of each text cell; entries of other cells are not read. */
  texts?: readonly (string | undefined)[];
  /** The style id of each cell. Omitted, every cell takes style 0. */
  styles?: Uint32Array;
  /** The offset in the block of each formula cell. */
  formulaOffsets?: Uint32Array;
  /** The formula of each cell in `formulaOffsets`, with its `=`. */
  formulaSources?: string[];
}

/**
 * Some cells of one rectangle, for {@link setSparseCells}. Each array holds
 * one entry per written cell, in the order of `offsets`.
 */
export interface SparseCellBlock extends Omit<CellBlock, "formulaOffsets"> {
  /** The row-major offset in the rectangle of each written cell: `row * cols + col`. */
  offsets: Uint32Array;
  /** The offset of each formula cell; each is also in `offsets`. */
  formulaOffsets?: Uint32Array;
}

/**
 * Write some cells of one rectangle with `CellStore.setSparseBlock`, with one
 * text per cell. This function packs the text into the UTF-8 buffer and
 * offsets that the store method takes; call the method itself only when you
 * already hold text in that form.
 *
 * @example
 * ```ts
 * import { CellStore, load, setSparseCells } from "@sheetwrite/wasm";
 *
 * const KIND_NUMBER = 1;
 * const KIND_TEXT = 2;
 *
 * await load();
 * const store = new CellStore();
 * const sheet = store.addSheet(4, 100);
 * // A1 is "東京 😀" and B2 is 42: offsets 0 and 5 of a 4-column rectangle.
 * setSparseCells(store, sheet, {
 *   row: 0,
 *   col: 0,
 *   rows: 2,
 *   cols: 4,
 *   offsets: Uint32Array.of(0, 5),
 *   kinds: Uint8Array.of(KIND_TEXT, KIND_NUMBER),
 *   numbers: Float64Array.of(0, 42),
 *   texts: ["東京 😀", undefined],
 * });
 * ```
 * @see /docs/start/engine-families/#call-the-engine-directly
 *
 * @param store - The store to write to.
 * @param sheet - The sheet's handle, from `addSheet`.
 * @param cells - The rectangle and the cells to write in it.
 * @returns The status of `setSparseBlock`: 0 written; 1 a bad shape or a
 *   rectangle outside the sheet; 2 a bad formula or reference offset; 3 a
 *   paged sheet with no room for the edit. Unless it is 0, nothing changed.
 */
export declare function setSparseCells(
  store: Pick<WasmExports.CellStore, "setSparseBlock">,
  sheet: number,
  cells: SparseCellBlock,
): number;

/**
 * Write every cell of one rectangle, row by row, with
 * `CellStore.setBlockPacked`, with one text per cell. This function packs the
 * text into the UTF-8 buffer and offsets that the store method takes.
 *
 * @example
 * ```ts
 * import { CellStore, load, setBlockCells } from "@sheetwrite/wasm";
 *
 * const KIND_NUMBER = 1;
 * const KIND_TEXT = 2;
 *
 * await load();
 * const store = new CellStore();
 * const sheet = store.addSheet(2, 100);
 * // A1:B1 hold "Name" and "Total"; A2:B2 hold "東京" and 42.
 * setBlockCells(store, sheet, {
 *   row: 0,
 *   col: 0,
 *   rows: 2,
 *   cols: 2,
 *   kinds: Uint8Array.of(KIND_TEXT, KIND_TEXT, KIND_TEXT, KIND_NUMBER),
 *   numbers: Float64Array.of(0, 0, 0, 42),
 *   texts: ["Name", "Total", "東京", undefined],
 * });
 * ```
 * @see /docs/start/engine-families/#call-the-engine-directly
 *
 * @param store - The store to write to.
 * @param sheet - The sheet's handle, from `addSheet`.
 * @param cells - The rectangle and its cells, row by row.
 * @returns The status of `setBlockPacked`, as for {@link setSparseCells}.
 */
export declare function setBlockCells(
  store: Pick<WasmExports.CellStore, "setBlockPacked">,
  sheet: number,
  cells: CellBlock,
): number;

/**
 * Write every cell of one rectangle, column by column, with
 * `CellStore.setColumnBlockPacked`, with one text per cell. Cell (row, col)
 * is entry `col * rows + row`, so columnar data fills the arrays in place.
 *
 * @see /docs/start/engine-families/#call-the-engine-directly
 *
 * @param store - The store to write to.
 * @param sheet - The sheet's handle, from `addSheet`.
 * @param cells - The rectangle and its cells, column by column.
 * @returns The status of `setColumnBlockPacked`, as for {@link setSparseCells}.
 */
export declare function setColumnBlockCells(
  store: Pick<WasmExports.CellStore, "setColumnBlockPacked">,
  sheet: number,
  cells: CellBlock,
): number;

/**
 * Pack strings into one UTF-8 buffer and the byte offset of each, as the raw
 * block methods `setSparseBlock`, `setBlockPacked` and `setColumnBlockPacked`
 * take their text. String `n` owns bytes `textOffsets[n]` to
 * `textOffsets[n + 1]`. {@link setSparseCells}, {@link setBlockCells} and
 * {@link setColumnBlockCells} call it for you.
 *
 * @param texts - The text of each text cell, in cell order.
 * @returns The buffer, and one offset per string plus the buffer's length.
 */
export declare function packTexts(texts: readonly string[]): {
  textBuf: Uint8Array;
  textOffsets: Uint32Array;
};

/** The cells of a block for {@link packCellBlock}, column by column. */
export type PackedCells = Omit<CellBlock, "row" | "col" | "styles">;

/**
 * Pack the content of a block of cells for `CellStore.edit` and `check`. An
 * edit names the block by its place in their list of blocks, and says where
 * the cells go: `{ "action": "writeCells", "target": "Data!A1", "values":
 * { "block": 0 } }`. All blocks of one call hold at most 20,000,000 cells together.
 *
 * Throws a `RangeError` when the lists don't fit together, such as a formula
 * without a cell of its own. What a cell holds is checked by the engine.
 *
 * @param cells - The block's size and its cells, column by column.
 * @returns The bytes that `CellStore.edit` and `check` take.
 */
export declare function packCellBlock(cells: PackedCells): Uint8Array;

/**
 * What a formula conversion between editor and XLSX spelling needs to know of
 * a workbook's tables. Without it, a table's name alone and references without
 * a table name keep their text.
 */
export interface FormulaTables {
  /**
   * The names of all tables. A file writes a whole table, `=SUM(Sales)`, as
   * `SUM(Sales[])`, and only this tells `Sales` from other names.
   */
  readonly names?: readonly string[];
  /**
   * The table that holds the cells of all these formulas, if one does. A file
   * names the table of every reference, so `[@Price]` in table `Sales` is
   * `Sales[[#This Row],[Price]]` there.
   */
  readonly holder?: string;
  /**
   * The workbook's defined names, for {@link formulasForXlsxExport}. A file marks a function that
   * is handed on by its name, as in `=MAP(A1:A3, ABS)`, and only this tells a name such as `Rate`
   * in `=MAX(Rate, 1)` from the function.
   */
  readonly definedNames?: readonly string[];
}

/**
 * The formulas in XLSX spelling, such as `=_xlfn.CONCAT(A1, B1)` for
 * `=CONCAT(A1, B1)`, in input order. It calls `convertXlsxFormulas` once for
 * the whole list; only the changed formulas come back from WASM. The
 * conversion is in the `xlsx` engine family: load it first in a browser;
 * Node loads every family with the package.
 *
 * @example
 * ```ts
 * import { createEngine, families, formulasToXlsx } from "@sheetwrite/wasm";
 *
 * await families.load(["xlsx"]);
 * const engine = await createEngine();
 * // ["=SUM(A1:A3)", "=_xlfn.CONCAT(A1, B1)"]
 * const saved = formulasToXlsx(engine, ["=SUM(A1:A3)", "=CONCAT(A1, B1)"]);
 * engine.retire();
 * ```
 * @see /docs/start/engine-families/#call-the-engine-directly
 *
 * @param engine - The loaded package, or an engine from `createEngine`.
 * @param formulas - The formulas in editor spelling.
 * @param tables - The workbook's tables, which decide how table references are
 *   spelled.
 * @returns One formula for each input; an unchanged formula is the input string.
 */
export declare function formulasToXlsx(
  engine: Pick<typeof WasmExports, "convertXlsxFormulas">,
  formulas: readonly string[],
  tables?: FormulaTables,
): string[];

/**
 * The XLSX formulas in editor spelling, without the `_xlfn.` and `_xlpm.`
 * prefixes and with `@` for `_xlfn.SINGLE`, in input order. It calls
 * `convertXlsxFormulas` once for the whole list; only the changed formulas
 * come back from WASM. It needs the `xlsx` engine family, as
 * {@link formulasToXlsx} does.
 *
 * @see /docs/start/engine-families/#call-the-engine-directly
 *
 * @param engine - The loaded package, or an engine from `createEngine`.
 * @param formulas - The formulas as an XLSX file holds them.
 * @param legacy - `true` for cell formulas that the file does not mark as
 *   dynamic arrays (no `cm` attribute). Excel reads those with implicit
 *   intersection and shows `@` where it applies, so `=A1:A10` comes back as
 *   `=@A1:A10`, one value instead of a spill. Defaults to `false`.
 * @param tables - The workbook's tables, which decide how table references are
 *   spelled.
 * @returns One formula for each input; an unchanged formula is the input string.
 */
export declare function formulasFromXlsx(
  engine: Pick<typeof WasmExports, "convertXlsxFormulas">,
  formulas: readonly string[],
  legacy?: boolean,
  tables?: FormulaTables,
): string[];

/**
 * The indices of the formulas that an XLSX file must mark as dynamic arrays:
 * those whose result is an array, such as `=SEQUENCE(3)` or `=A1:A3`, which
 * Excel spills, and those that read a range as an array where Excel's legacy
 * evaluation would intersect it, such as `=SUM(A1:A3*B1:B3)`. It calls
 * `xlsxArrayFormulas` once for the whole list. Each formula is read without
 * a workbook, so a name never counts.
 *
 * @see /docs/start/engine-families/#call-the-engine-directly
 *
 * @param engine - The loaded package, or an engine from `createEngine`.
 * @param formulas - The formulas in editor spelling.
 * @returns The input index of each dynamic-array formula, ascending.
 */
export declare function arrayFormulaIndices(
  engine: Pick<typeof WasmExports, "xlsxArrayFormulas">,
  formulas: readonly string[],
): Uint32Array;

/**
 * What {@link formulasToXlsx} and {@link arrayFormulaIndices} return, from one
 * `exportXlsxFormulas` call that reads each formula once: what an XLSX writer
 * needs of a workbook's formulas. It needs the `xlsx` engine family, as
 * {@link formulasToXlsx} does.
 *
 * @see /docs/start/engine-families/#call-the-engine-directly
 *
 * @param engine - The loaded package, or an engine from `createEngine`.
 * @param formulas - The formulas in editor spelling.
 * @param tables - The workbook's tables, which decide how table references are
 *   spelled.
 * @returns The formulas in XLSX spelling, in input order (an unchanged formula
 *   is the input string), and the input index of each dynamic-array formula,
 *   ascending.
 */
export declare function formulasForXlsxExport(
  engine: Pick<typeof WasmExports, "exportXlsxFormulas">,
  formulas: readonly string[],
  tables?: FormulaTables,
): { formulas: string[]; arrayIndices: Uint32Array };
