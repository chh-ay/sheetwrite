import type { XlsxExport } from "@sheetwrite/wasm";

import type { SnapshotValidationOptions } from "./document-protocol.js";
import {
  availableEngine,
  buildOnLentEngine,
  engineFailedError,
  engineGeneration,
  holdEngine,
  loadEngineFamilies,
  requestedFamiliesLoaded,
} from "./engine.js";
import type { SheetwriteStore } from "./store.js";
import type { StoreDataEngine } from "./store/data-engine.js";
import { storeEngine } from "./store/engine-registry.js";
import type { CellErrorCode, CellScalar, CellStyle } from "./types/cell.js";
import type { MergeRange, SheetId } from "./types/coordinates.js";
import type { WorkbookSnapshot } from "./types/document.js";
import type { Store } from "./types/store.js";
import type { XlsxRowRun } from "./xlsx-cells.js";

/**
 * A link from a sheet, the workbook or a part to something else. XML names it by `name` between two
 * U+0001 characters, which the file then has as the relationship's id.
 */
export interface XlsxRelationship {
  readonly name: string;
  readonly type: string;
  /** `part` for a part of the file, `location` for a place in the workbook, `external` for a URL. */
  readonly kind: "part" | "location" | "external";
  readonly target: string;
}

/** What a sheet has besides its cells. All XML is as the file has it. */
export interface XlsxSheetParts {
  readonly name: string;
  readonly visibility: "visible" | "hidden" | "veryHidden";
  readonly rows: readonly XlsxRowRun[];
  /** `<sheetPr>`. */
  readonly properties: string;
  /** The elements from `<dimension>` to `<cols>`. */
  readonly beforeCells: string;
  /** The elements after the cells, without `<extLst>`. */
  readonly afterCells: string;
  /** The content of `<extLst>`. */
  readonly extensions: string;
  readonly relationships: readonly XlsxRelationship[];
}

/** A cell that the file shows in another way than the store, or that no store has. */
export interface XlsxCellToWrite {
  readonly row: number;
  readonly col: number;
  /** The number of its cell format in the file. */
  readonly format: number;
  /** `undefined` keeps what the store has there and changes only the format. */
  readonly value: CellScalar | { readonly error: CellErrorCode } | undefined;
}

/** Bytes compressed with raw DEFLATE, whose checksum and size the caller has checked. */
interface XlsxDeflatedBytes {
  readonly deflated: Uint8Array;
  /** The CRC-32 of the inflated bytes. */
  readonly checksum: number;
  /** How many bytes it inflates to. */
  readonly size: number;
}

export interface XlsxPart {
  readonly name: string;
  readonly contentType: string;
  /** Compressed bytes go into the file as they are. */
  readonly data: Uint8Array | XlsxDeflatedBytes;
  /** Its relationships; the `name` of each is its id, because the part has it already. */
  readonly keptRelationships?: readonly XlsxRelationship[];
}

/** What stands beside the sheets. */
export interface XlsxWorkbookParts {
  /** The whole of `xl/styles.xml`. */
  readonly formats: string;
  /** `<bookViews>`. */
  readonly views: string;
  /** The content of `<externalReferences>`. */
  readonly externalReferences: string;
  /** The content of `<definedNames>`. */
  readonly names: string;
  /** The attributes of `<calcPr>`. */
  readonly calculation: string;
  /** The elements after `<calcPr>`. */
  readonly afterCalculation: string;
  readonly relationships: readonly XlsxRelationship[];
  readonly packageRelationships: readonly XlsxRelationship[];
}

/** A formula that the file has as its value. */
interface XlsxLostFormula {
  readonly sheet: SheetId;
  readonly row: number;
  readonly col: number;
  readonly kind: "refused" | "live-data";
  /** Empty for `live-data`. */
  readonly formula: string;
  /** Why Excel refuses it. Empty for `live-data`. */
  readonly reason: string;
}

/** The workbook changed while its file was being written, so the file would mix two states. */
export class WorkbookChangedError extends Error {
  constructor() {
    super("Sheetwrite: the workbook changed during the XLSX export");
  }
}

/** How large one part and the whole file may be, unpacked. */
export interface XlsxFileLimits {
  readonly partBytes: number;
  readonly fileBytes: number;
}

/** The limit that `error` of an `XlsxFile` is about, and the size that passed it. */
export function xlsxFileExcess(
  error: unknown,
): { readonly limit: number; readonly actual: number } | undefined {
  const excess: unknown = error instanceof Error ? Reflect.get(error, "excess") : undefined;
  if (!(excess instanceof Uint32Array)) return undefined;
  const [limit = 0, actual = 0] = excess;
  return { limit, actual };
}

/** A store of its own with the cells of `snapshot`, which fits `limits`. The caller disposes it. */
export async function storeOfSnapshot(
  snapshot: WorkbookSnapshot,
  limits: SnapshotValidationOptions["resourceLimits"],
): Promise<SheetwriteStore> {
  const { SheetwriteStore } = await import("./store.js");
  // What the workbook keeps of the file it came from isn't about its cells.
  const { xlsxSource: _source, ...workbook } = snapshot.workbook;
  const store = buildOnLentEngine(availableEngine(), () =>
    SheetwriteStore.fromSnapshot({ ...snapshot, workbook }, { snapshotResourceLimits: limits }),
  );
  await requestedFamiliesLoaded();
  return store;
}

/** Gives a formula's text another form, or `undefined` to leave it. */
export type SpellFormula = (formula: string) => string | undefined;

const VISIBILITIES = ["visible", "hidden", "veryHidden"] as const;
const KIND = { number: 0, bool: 1, text: 2, error: 3, blank: 4, kept: 5 } as const;
const WARNING_TEXTS = 4;

/** What a ZIP file without its 64-bit extension can hold. */
const MAX_ZIP_BYTES = 0xffff_ffff;

/** Rows written between two looks at the clock. */
const SLICE_ROWS = 256;

function relationship_texts(relationships: readonly XlsxRelationship[] = []): string[] {
  return relationships.flatMap(({ name, type, kind, target }) => [name, type, kind, target]);
}

function row_numbers(rows: readonly XlsxRowRun[]): Float64Array {
  return Float64Array.from(
    rows.flatMap((run) => [
      run.first,
      run.last,
      run.height ?? -1,
      -1,
      run.outlineLevel,
      (run.hasOwnHeight ? 1 : 0) | (run.isHidden ? 2 : 0) | (run.isCollapsed ? 4 : 0),
    ]),
  );
}

/** The cells as the engine takes them: places, numbers and texts. */
function cell_lists(
  cells: readonly XlsxCellToWrite[],
): [places: Uint32Array, numbers: Float64Array, texts: string[]] {
  const places = new Uint32Array(cells.length * 4);
  const numbers = new Float64Array(cells.length);
  const texts: string[] = [];
  const kind_of = (value: XlsxCellToWrite["value"], index: number): number => {
    if (value === undefined) return KIND.kept;
    if (value === null) return KIND.blank;
    if (typeof value === "object") {
      texts.push(value.error);
      return KIND.error;
    }
    if (typeof value === "string") {
      texts.push(value);
      return KIND.text;
    }
    numbers[index] = Number(value);
    return typeof value === "boolean" ? KIND.bool : KIND.number;
  };

  for (const [index, { row, col, format, value }] of cells.entries()) {
    places.set([row, col, format, kind_of(value, index)], index * 4);
  }
  return [places, numbers, texts];
}

/**
 * An `.xlsx` file on its way out. First every sheet is described, then the sheets are written in
 * that order, with parts between them, and `finish` ends the file. `dispose` has to run.
 */
export class XlsxFile {
  readonly #generation = engineGeneration();
  readonly #release = holdEngine();
  readonly #file: XlsxExport;
  readonly #lost: XlsxLostFormula[] = [];
  #cell_count = 0;
  readonly #forget: () => void;
  #has_changed = false;
  #is_disposed = false;

  private constructor(
    store: Store | undefined,
    private readonly engine: StoreDataEngine | undefined,
    has_macros: boolean,
    limits: XlsxFileLimits,
  ) {
    try {
      this.#file = new (availableEngine().XlsxExport)(
        has_macros,
        Math.min(limits.partBytes, MAX_ZIP_BYTES),
        Math.min(limits.fileBytes, MAX_ZIP_BYTES),
      );
    } catch (error) {
      this.#release();
      throw error;
    }
    const heard = store?.on("change", () => {
      this.#has_changed = true;
    });
    this.#forget = heard ?? (() => {});
  }

  /** `store` has the cells of the sheets that `writeSheet` writes. */
  static async open(
    store: Store | undefined,
    hasMacros: boolean,
    limits: XlsxFileLimits,
  ): Promise<XlsxFile> {
    await loadEngineFamilies(["xlsxExport", "xlsx"]);
    const engine = store && storeEngine(store);
    if (engine === null) throw new Error("the store of an XLSX export has no engine");
    return new XlsxFile(store, engine, hasMacros, limits);
  }

  get #open(): XlsxExport {
    if (engineGeneration() !== this.#generation) throw engineFailedError();
    if (this.#is_disposed) throw new Error("the XLSX file is over");
    return this.#file;
  }

  addSheet(sheet: XlsxSheetParts): void {
    this.#open.addSheet(
      sheet.name,
      VISIBILITIES.indexOf(sheet.visibility),
      new Uint32Array(),
      row_numbers(sheet.rows),
      [sheet.properties, sheet.beforeCells, sheet.afterCells, sheet.extensions],
      relationship_texts(sheet.relationships),
    );
  }

  /**
   * Writes the next sheet with the cells of `sheet` in the store, and stops after every few rows.
   * `formatOf` gives the number of the cell format for a column and a cell's own style. `replaced`
   * goes by row and column.
   */
  *writeSheet(
    sheet: SheetId,
    formatOf: (column: number, style: CellStyle | undefined) => number,
    merges: readonly MergeRange[],
    replaced: readonly XlsxCellToWrite[],
    spell?: SpellFormula,
  ): Generator<void, void> {
    const { engine } = this;
    if (engine === undefined) throw new Error("the XLSX file has no store");
    const styles = engine.styleTable();
    const pairs = engine.xlsxColumnStyles(sheet);
    const formats = new Uint32Array((pairs.length / 2) * 3);
    for (let pair = 0; 2 * pair < pairs.length; pair++) {
      const column = pairs[2 * pair]!;
      const style = pairs[2 * pair + 1]!;
      const own = style === 0 ? undefined : styles[style];
      formats.set([column, style, formatOf(column, own)], pair * 3);
    }

    const merged = Uint32Array.from(merges.flatMap(({ r0, c0, r1, c1 }) => [r0, c0, r1, c1]));
    engine.startXlsxSheet(this.#open, sheet, formats, merged, ...cell_lists(replaced));
    const count_before = this.#cell_count;
    for (let has_more = true; has_more;) {
      has_more = engine.writeXlsxRows(this.#open, SLICE_ROWS, spell);
      this.#cell_count = count_before + this.#open.cellCount();
      yield;
    }
    this.#open.finishSheet();
    this.#collect_lost(sheet);
  }

  /** How many cells of the store are written so far. */
  get cellCount(): number {
    return this.#cell_count;
  }

  /** Throws `WorkbookChangedError` when the store no longer has what it had as the file was opened. */
  assertUnchanged(): void {
    if (this.#has_changed || this.engine?.isDisposed || !this.#open.isCurrent()) {
      throw new WorkbookChangedError();
    }
  }

  /** Where the store shows the output of pivot tables. */
  pivotAreas(sheet: SheetId): MergeRange[] {
    const outputs = this.engine?.pivotOutputs(sheet) ?? [];
    return outputs.map(({ range: { start, end } }) => ({
      r0: start.row,
      c0: start.col,
      r1: end.row,
      c1: end.col,
    }));
  }

  /** Writes the next sheet with cells that no store has. Each group goes on by row and column. */
  *writePlainSheet(groups: Iterable<readonly XlsxCellToWrite[]>): Generator<void, void> {
    this.#open.startPlainSheet();
    for (const cells of groups) {
      this.#open.cells(...cell_lists(cells));
      yield;
    }
    this.#open.finishSheet();
  }

  addPart({ name, contentType: type, data, keptRelationships: kept }: XlsxPart): void {
    const links = relationship_texts(kept);
    if (data instanceof Uint8Array) this.#open.addPart(name, type, [], links, data);
    else this.#open.copyPart(name, type, links, data.deflated, data.checksum, data.size);
  }

  finish(workbook: XlsxWorkbookParts): void {
    this.#open.finish(
      workbook.formats,
      [
        workbook.views,
        workbook.externalReferences,
        workbook.names,
        workbook.calculation,
        workbook.afterCalculation,
      ],
      relationship_texts(workbook.relationships),
      relationship_texts(workbook.packageRelationships),
    );
  }

  /** The bytes since the last call. */
  take(): Uint8Array {
    return this.#open.take();
  }

  /** The formulas of the finished sheets that the file has as values. */
  lostFormulas(): readonly XlsxLostFormula[] {
    return this.#lost;
  }

  dispose(): void {
    if (this.#is_disposed) return;
    this.#is_disposed = true;
    this.#forget();
    if (engineGeneration() === this.#generation) this.#file.free();
    this.#release();
  }

  #collect_lost(sheet: SheetId): void {
    const texts = this.#open.takeWarnings();
    for (let at = 0; at < texts.length; at += WARNING_TEXTS) {
      const [kind = "", place = "", formula = "", reason = ""] = texts.slice(at);
      const [row = 0, col = 0] = place.split(" ").map(Number);
      this.#lost.push({ sheet, row, col, kind: kind as XlsxLostFormula["kind"], formula, reason });
    }
  }
}
