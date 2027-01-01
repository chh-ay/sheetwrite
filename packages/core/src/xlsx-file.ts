import type { XlsxExport } from "@sheetwrite/wasm";

import {
  availableEngine,
  engineFailedError,
  engineFailure,
  engineGeneration,
  holdEngine,
} from "./engine.js";
import type { CellErrorCode, CellScalar } from "./types/cell.js";
import type { MergeRange, SheetId } from "./types/coordinates.js";
import type { NumberFormat, Style } from "./types/style.js";
import type { XlsxProblem, XlsxRowRun } from "./xlsx-cells.js";
import { loadXlsxExport } from "./xlsx-export-modules.js";

/** Gives a formula's text another form, or `undefined` to leave it. */
export type SpellFormula = (formula: string) => string | undefined;

/** The cells of a store, as a file of the same engine takes them. */
export interface XlsxCellSource {
  /** By the store's number of each style. */
  readonly styles: readonly Style[];
  /** Each column of `sheet` with a style that a cell of it has, two numbers for each. */
  columnStyles(sheet: SheetId): Uint32Array;
  /** The engine's number of `sheet`, also after the sheet was deleted. */
  handleOf(sheet: SheetId): number;
  /** Writes up to `count` more rows of the open sheet; false after the last one. */
  writeRows(file: XlsxExport, count: number, spell: SpellFormula | undefined): boolean;
}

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

/** A part that the engine writes itself. */
export interface XlsxWrittenPart {
  writeInto(file: XlsxExport, name: string, contentType: string): void;
}

export interface XlsxPart {
  readonly name: string;
  readonly contentType: string;
  /** Compressed bytes go into the file as they are. */
  readonly data: Uint8Array | XlsxDeflatedBytes | XlsxWrittenPart;
  /** Its relationships; the `name` of each is its id, because the part has it already. */
  readonly keptRelationships?: readonly XlsxRelationship[];
}

/** What stands beside the sheets. */
export interface XlsxWorkbookParts {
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

/** What the file couldn't take as it was: cells of a sheet, or formats of the workbook. */
interface XlsxLostContent {
  readonly sheet?: SheetId;
  readonly problems: readonly XlsxProblem[];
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

const VISIBILITIES = ["visible", "hidden", "veryHidden"] as const;
const KIND = { number: 0, bool: 1, text: 2, error: 3, blank: 4, kept: 5 } as const;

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
  readonly #lost: XlsxLostContent[] = [];
  #cell_count = 0;
  #is_disposed = false;

  /** `loadXlsxExport` comes first. `cells` are those that `writeSheet` writes. */
  constructor(
    has_macros: boolean,
    limits: XlsxFileLimits,
    private readonly cells?: XlsxCellSource,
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
  }

  /** A file without a store's cells; `XlsxStoreCells.openFile` gives one with them. */
  static async open(hasMacros: boolean, limits: XlsxFileLimits): Promise<XlsxFile> {
    await loadXlsxExport();
    return new XlsxFile(hasMacros, limits);
  }

  /** After a trap the engine's objects can't be freed, so it has to stop before `dispose`. */
  #call<T>(work: (file: XlsxExport) => T): T {
    if (engineGeneration() !== this.#generation) throw engineFailedError();
    if (this.#is_disposed) throw new Error("the XLSX file is over");
    try {
      return work(this.#file);
    } catch (error) {
      throw engineFailure(error, this.#generation);
    }
  }

  /** Sets the format of cells that name none. It comes before all other formats. */
  setUsualFormat(style: Style): void {
    this.#call((file) => file.setUsualFormat(JSON.stringify(style)));
  }

  /** The place of a cell's format in the file. */
  placeOfFormat(style: Style): number {
    return this.#call((file) => file.placeOfFormat(JSON.stringify(style)));
  }

  /** The place of what a conditional format or a table style changes. */
  placeOfChange(style: Style): number {
    return this.#call((file) => file.placeOfChange(JSON.stringify(style)));
  }

  /** The file's number for a number format. */
  numberFormatId(format: NumberFormat): number {
    return this.#call((file) => file.numberFormatId(JSON.stringify(format)));
  }

  addSheet(sheet: XlsxSheetParts): void {
    this.#call((file) =>
      file.addSheet(
        sheet.name,
        VISIBILITIES.indexOf(sheet.visibility),
        new Uint32Array(),
        row_numbers(sheet.rows),
        [sheet.properties, sheet.beforeCells, sheet.afterCells, sheet.extensions],
        relationship_texts(sheet.relationships),
      ),
    );
  }

  /**
   * Writes the next sheet with the store's cells of `sheet`, and stops after every few rows.
   * `formatOf` gives the number of the cell format for a column and a cell's own style. `replaced`
   * goes by row and column.
   */
  *writeSheet(
    sheet: SheetId,
    formatOf: (column: number, style: Style | undefined) => number,
    merges: readonly MergeRange[],
    replaced: readonly XlsxCellToWrite[],
    spell?: SpellFormula,
  ): Generator<void, void> {
    const { cells: store_cells } = this;
    if (store_cells === undefined) throw new Error("the XLSX file has no store");
    const { styles } = store_cells;
    const pairs = this.#call(() => store_cells.columnStyles(sheet));
    const formats = new Uint32Array((pairs.length / 2) * 3);
    for (let pair = 0; 2 * pair < pairs.length; pair++) {
      const column = pairs[2 * pair]!;
      const style = pairs[2 * pair + 1]!;
      const own = style === 0 ? undefined : styles[style];
      formats.set([column, style, formatOf(column, own)], pair * 3);
    }

    const merged = Uint32Array.from(merges.flatMap(({ r0, c0, r1, c1 }) => [r0, c0, r1, c1]));
    const handle = store_cells.handleOf(sheet);
    this.#call((file) => file.startSheet(handle, formats, merged, ...cell_lists(replaced)));
    const count_before = this.#cell_count;
    for (let has_more = true; has_more;) {
      has_more = this.#call((file) => store_cells.writeRows(file, SLICE_ROWS, spell));
      this.#cell_count = count_before + this.#call((file) => file.cellCount());
      yield;
    }
    this.#call((file) => file.finishSheet());
    this.#collect_lost(sheet);
  }

  /** How many cells of the store are written so far. */
  get cellCount(): number {
    return this.#cell_count;
  }

  /** Writes the next sheet with cells that no store has. Each group goes on by row and column. */
  *writePlainSheet(groups: Iterable<readonly XlsxCellToWrite[]>): Generator<void, void> {
    this.#call((file) => file.startPlainSheet());
    for (const cells of groups) {
      this.#call((file) => file.cells(...cell_lists(cells)));
      yield;
    }
    this.#call((file) => file.finishSheet());
  }

  addPart({ name, contentType: type, data, keptRelationships: kept }: XlsxPart): void {
    const links = relationship_texts(kept);
    this.#call((file) => {
      if (data instanceof Uint8Array) file.addPart(name, type, [], links, data);
      else if ("writeInto" in data) data.writeInto(file, name, type);
      else file.copyPart(name, type, links, data.deflated, data.checksum, data.size);
    });
  }

  finish(workbook: XlsxWorkbookParts): void {
    this.#call((file) =>
      file.finish(
        [
          workbook.views,
          workbook.externalReferences,
          workbook.names,
          workbook.calculation,
          workbook.afterCalculation,
        ],
        relationship_texts(workbook.relationships),
        relationship_texts(workbook.packageRelationships),
      ),
    );
  }

  /** The bytes since the last call. */
  take(): Uint8Array {
    return this.#call((file) => file.take());
  }

  /** What the file couldn't take as it was so far. */
  lostContent(): readonly XlsxLostContent[] {
    const [of_formats = []] = JSON.parse(
      this.#call((file) => file.formatProblems()),
    ) as XlsxProblem[][];
    return [...this.#lost, { problems: of_formats }];
  }

  dispose(): void {
    if (this.#is_disposed) return;
    this.#is_disposed = true;
    if (engineGeneration() === this.#generation) this.#file.free();
    this.#release();
  }

  #collect_lost(sheet: SheetId): void {
    const lists = JSON.parse(this.#call((file) => file.takeProblems())) as XlsxProblem[][];
    this.#lost.push(...lists.map((problems) => ({ sheet, problems })));
  }
}
