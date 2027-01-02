import {
  type CellStore,
  createEngine,
  createEngineFromModule,
  type EngineInstance,
  type GridReader,
  type NumberFormatter,
} from "@sheetwrite/wasm";

import type { Edit } from "#workbook/edit";
import type { Sheet } from "#workbook/sheet";
import type { EditOptions, EditResult } from "#workbook/types";

/** Keeps the texts of one grid's numbers from a frame to the next. */
export type { GridReader };

export interface CellPlace {
  readonly row: number;
  readonly column: number;
}

/** One of them is 0, and the other 1 or -1. */
export interface Direction {
  readonly down: number;
  readonly right: number;
}

/** One entry for each number. An empty locale is US English. */
export interface NumbersToShorten {
  readonly numbers: number[];
  readonly locales: string[];
  readonly places: number[];
}

/** The engine's name for the format General. */
const GENERAL = "";

/** Compiling takes longer than all else when a workbook opens, so a page does it once. */
let compiledEngine: Promise<WebAssembly.Module> | undefined;

/** One engine for one workbook. Nobody else knows that there is WebAssembly. */
export class Engine {
  readonly #instance: EngineInstance;
  readonly store: CellStore;
  #formatter: NumberFormatter | undefined;
  /** The engine's numbers for the sheets, by their ids. */
  readonly #sheets = new Map<string, number>();
  readonly #merges = new Map<string, { json: string; areas: readonly string[] }>();

  #hasStopped = false;

  private constructor(instance: EngineInstance) {
    this.#instance = instance;
    // Whatever gets here broke off a call in the middle of Rust's work. What Rust refuses on
    // purpose is thrown after its call. If a function of the app is ever called from inside one
    // and calls the engine itself, that refusal gets here too and is no stop.
    instance.onFailedCall(() => (this.#hasStopped = true));
    this.store = new instance.CellStore();
  }

  /** After a fault in Rust, its memory is half written, and no answer can be trusted any more. */
  get hasStopped(): boolean {
    return this.#hasStopped;
  }

  static async start(): Promise<Engine> {
    if (compiledEngine) return new Engine(createEngineFromModule(await compiledEngine));

    const first = createEngine();
    compiledEngine = first.then((instance) => instance.getModule());
    // The next workbook tries again, for example when the network is back.
    compiledEngine.catch(() => (compiledEngine = undefined));
    return new Engine(await first);
  }

  addSheet({ id, name, rowCount, columnCount }: Sheet): void {
    const sheet = this.store.addSheet(columnCount, rowCount);
    this.#sheets.set(id, sheet);
    if (!this.store.setSheetName(sheet, id, name)) {
      throw new Error(`The engine refused a sheet with the name ${name}.`);
    }
  }

  /** Inserted rows and columns make a sheet larger. */
  withSize(sheet: Sheet): Sheet {
    const number = this.#sheets.get(sheet.id);
    if (number === undefined) return sheet;
    const [rowCount, columnCount] = [this.store.rowCount(number), this.store.colCount(number)];
    const isSame = rowCount === sheet.rowCount && columnCount === sheet.columnCount;
    return isSame ? sheet : { ...sheet, rowCount, columnCount };
  }

  edit(edits: readonly Edit[], options: EditOptions, blocks: Uint8Array[]): EditResult {
    return JSON.parse(this.store.edit(JSON.stringify(edits), JSON.stringify(options), blocks));
  }

  /** `open` will answer with it. */
  get version(): string {
    const nothing: EditResult = JSON.parse(this.store.check("[]", "{}", []));
    return nothing.version;
  }

  undo(): EditResult {
    return JSON.parse(this.store.undo("{}"));
  }

  redo(): EditResult {
    return JSON.parse(this.store.redo("{}"));
  }

  /**
   * The addresses of a sheet's merged cells, such as `C3:D5`. While they're the same, so is the
   * list: with thousands of them, taking it apart costs more than a typed number.
   */
  mergesOf(sheetId: string): readonly string[] {
    const sheet = this.#sheets.get(sheetId);
    const json = (sheet !== undefined && this.store.sheetObjects(sheet, "merge")) || "[]";
    const last = this.#merges.get(sheetId);
    if (last?.json === json) return last.areas;

    const merges: { readonly area: string }[] = JSON.parse(json);
    const areas = merges.map(({ area }) => area);
    this.#merges.set(sheetId, { json, areas });
    return areas;
  }

  /**
   * The first row, first column, last row and last column of the filled block around a cell, or
   * nothing if the cell is empty.
   */
  currentRegion(sheetId: string, row: number, column: number): ArrayLike<number> {
    const sheet = this.#sheets.get(sheetId);
    if (sheet === undefined) return [];

    const cell = this.store.getCell(sheet, row, column);
    const isEmpty = cell.kind === KIND_EMPTY;
    cell.free();
    return isEmpty ? [] : this.store.currentRegion(sheet, row, column);
  }

  /** What somebody would type to get the cell again. Nothing while the cell isn't loaded. */
  inputText(sheetId: string, { row, column }: CellPlace): string | undefined {
    return this.store.inputText(sheetId, row, column);
  }

  /** In the last filled row and the last filled column, so it can be empty itself. */
  lastFilledCell(sheetId: string): CellPlace {
    const [row = 0, column = 0] = this.store.lastFilledCell(sheetId);
    return { row, column };
  }

  /** The row, or the column, where the data ends or goes on in that direction. */
  dataEdge(sheetId: string, from: CellPlace, { down, right }: Direction): number {
    const sheet = this.#sheets.get(sheetId)!;
    return this.store.dataEdge(sheet, from.row, from.column, down, right);
  }

  openReader(): GridReader {
    return new this.#instance.GridReader();
  }

  /** `parts` holds for each part its number of rows, its number of columns, the rows and the columns. */
  view(reader: GridReader, sheetId: string, parts: Uint32Array): Uint8Array {
    return this.store.view(reader, sheetId, parts, NO_THEME);
  }

  /** General numbers, each with at most so many characters besides its minus sign. `#` has no room. */
  shortenNumbers({ numbers, locales, places }: NumbersToShorten): string[] {
    this.#formatter ??= new this.#instance.NumberFormatter();
    const tags = [...new Set(locales)];
    const packed = this.#formatter.showNumbers(
      numbers,
      locales.map((locale) => tags.indexOf(locale)),
      tags.flatMap((tag) => [GENERAL, tag]),
      places,
    );
    const ends = new Uint32Array(packed.buffer, packed.byteOffset, numbers.length);
    const texts = new TextDecoder().decode(packed.subarray(ends.byteLength + numbers.length));
    return Array.from(ends, (end, index) => texts.slice(index === 0 ? 0 : ends[index - 1], end));
  }

  close(): void {
    try {
      if (this.#hasStopped) return;
      this.#formatter?.free();
      this.store.free();
    } finally {
      this.#instance.retire();
    }
  }
}

/** The engine's number for a cell without a value. */
const KIND_EMPTY = 0;

/** Colors by a place in the theme aren't drawn yet. */
const NO_THEME = new Uint32Array(0);
