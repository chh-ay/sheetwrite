import type { CellStore, EngineInstance, XlsxImport } from "@sheetwrite/wasm";
import { FAMILY_BITS, FAMILY_NAMES } from "@sheetwrite/wasm";

import { couldFillEngine } from "./engine-room.js";
import {
  availableEngine,
  engineFailedError,
  engineFailure,
  engineGeneration,
  holdEngine,
  loadEngineFamilies,
} from "./engine.js";
import type { CellErrorCode } from "./types/cell.js";
import type { SheetId } from "./types/coordinates.js";
import type { Style } from "./types/style.js";

/** The engine's number for no sheet and no cell. */
const NONE = 0xffff_ffff;

/** An area of a sheet, by its first and last row and column. */
interface XlsxArea {
  readonly r0: number;
  readonly c0: number;
  readonly r1: number;
  readonly c1: number;
}

/** A cell with a value and no formula. */
export interface XlsxValue {
  readonly row: number;
  readonly col: number;
  /** The number of its cell format in the file. */
  readonly format: number;
  readonly value: number | boolean | string | { readonly error: CellErrorCode };
}

/** Rows below each other with the same settings. */
export interface XlsxRowRun {
  readonly first: number;
  readonly last: number;
  /** In points; `undefined` when the file gives none. */
  readonly height: number | undefined;
  readonly hasOwnHeight: boolean;
  readonly isHidden: boolean;
  readonly outlineLevel: number;
  /** Whether the outline group beside the rows is closed. */
  readonly isCollapsed: boolean;
}

/** Rows and columns of cells, in turn. */
function places_of(numbers: Uint32Array): { readonly row: number; readonly col: number }[] {
  return Array.from({ length: numbers.length / 2 }, (_, index) => ({
    row: numbers[2 * index]!,
    col: numbers[2 * index + 1]!,
  }));
}

const PROBLEM_KINDS = [
  "richText",
  "phoneticText",
  "dateText",
  "unknownError",
  "dataTable",
  "unknownFormat",
  "namedStyle",
  "apostrophe",
  "macroName",
  "programLink",
  "unknownTotal",
  "overlappingArray",
] as const;

/** Something that was read, but not kept as the file has it. */
export interface XlsxCellProblem {
  readonly kind: (typeof PROBLEM_KINDS)[number];
  /** The sheet's place in the file; `undefined` for what belongs to no sheet. */
  readonly sheet: number | undefined;
  /** The first cell with it. */
  readonly cell: { readonly row: number; readonly col: number } | undefined;
  readonly count: number;
}

const ROW_NUMBERS = 6;
const PROBLEM_NUMBERS = 5;
const PLACE_NUMBERS = 4;
const LOAD_PROBLEM_TEXTS = 4;

/** Something of the file that a store couldn't take. */
interface XlsxLoadProblem {
  readonly kind: string;
  /** Its name; for a formula, the name of its sheet. */
  readonly name: string;
  /** The cell of a formula, such as `B7`, else empty. */
  readonly cell: string;
  /** The text of a formula, else empty. */
  readonly formula: string;
}

/**
 * The cells of an XLSX file, read by the engine and not in a store yet. They lie in the engine's
 * memory until `fill` or `dispose`, one of which has to run.
 */
export class XlsxCells {
  readonly #generation = engineGeneration();
  readonly #release = holdEngine();
  #file: XlsxImport | undefined;

  private constructor(
    readonly engine: EngineInstance,
    file: Uint8Array,
    filled_cells_max: number,
  ) {
    try {
      this.#file = new engine.XlsxImport(file, filled_cells_max);
    } catch (error) {
      this.#release();
      throw engineFailure(error, this.#generation);
    }
  }

  /**
   * `filledCellsMax` is the most cells of all sheets with a value, a formula or a format, and
   * `unpackedBytes` the size of all parts of the file.
   */
  static async read(
    file: Uint8Array,
    filledCellsMax: number,
    unpackedBytes: number,
  ): Promise<XlsxCells> {
    await loadEngineFamilies(["xlsxImport"]);
    const engine = availableEngine();
    if (couldFillEngine(engine, unpackedBytes)) {
      const { assertRoomForXlsx: assert_room } = await import("./xlsx-rehearsal.js");
      assert_room(engine, file, filledCellsMax);
    }

    const cells = new XlsxCells(availableEngine(), file, filledCellsMax);

    // A sheet gets its size when the cells go to a store, and that has to know every spill. A
    // module that doesn't load now is asked for again when its formulas calculate.
    const bits = cells.#call((read) => read.modulesForSpills());
    const names = FAMILY_NAMES.filter((name) => (bits & (1 << FAMILY_BITS[name])) !== 0);
    if (names.length > 0) await loadEngineFamilies(names).catch(() => {});
    return cells;
  }

  /** After a trap the engine's objects can't be freed, so it has to stop before `dispose`. */
  #call<T>(work: (file: XlsxImport) => T): T {
    if (engineGeneration() !== this.#generation) throw engineFailedError();
    if (this.#file === undefined) throw new Error("the cells of the file are gone");
    try {
      return work(this.#file);
    } catch (error) {
      throw engineFailure(error, this.#generation);
    }
  }

  /** The names of all sheets, in the order of the file. */
  sheetNames(): string[] {
    return this.#call((file) => file.sheetNames());
  }

  /** Rows and columns of each sheet. */
  sheetSizes(): readonly { readonly rows: number; readonly columns: number }[] {
    const numbers = this.#call((file) => file.sheetSizes());
    return Array.from({ length: numbers.length / 2 }, (_, sheet) => ({
      rows: numbers[2 * sheet] ?? 0,
      columns: numbers[2 * sheet + 1] ?? 0,
    }));
  }

  /**
   * How many cells of each sheet have a value, a formula or a format of their own in the file,
   * those that `clear` took out too.
   */
  cellCounts(): Uint32Array {
    return this.#call((file) => file.cellCounts());
  }

  /** How many cell formats the file has. */
  formatCount(): number {
    return this.#call((file) => file.formatCount());
  }

  /** The XML of a sheet without its rows. Empty the second time. */
  takeMarkup(sheet: number): Uint8Array {
    return this.#call((file) => file.takeMarkup(sheet));
  }

  rowRuns(sheet: number): XlsxRowRun[] {
    const numbers = this.#call((file) => file.rowSettings(sheet));
    return Array.from({ length: numbers.length / ROW_NUMBERS }, (_, index) => {
      const at = index * ROW_NUMBERS;
      const height = numbers[at + 2] ?? -1;
      const marks = numbers[at + 5] ?? 0;
      return {
        first: numbers[at] ?? 0,
        last: numbers[at + 1] ?? 0,
        height: height < 0 ? undefined : height,
        hasOwnHeight: (marks & 1) !== 0,
        isHidden: (marks & 2) !== 0,
        outlineLevel: numbers[at + 4] ?? 0,
        isCollapsed: (marks & 4) !== 0,
      };
    });
  }

  /** The cell formats that the cells of each column have. */
  columnFormats(sheet: number): Map<number, Set<number>> {
    const numbers = this.#call((file) => file.columnFormats(sheet));
    const formats = new Map<number, Set<number>>();
    for (let at = 0; at < numbers.length; at += 2) {
      const column = numbers[at]!;
      const held = formats.get(column);
      if (held) held.add(numbers[at + 1]!);
      else formats.set(column, new Set([numbers[at + 1]!]));
    }

    return formats;
  }

  /** The values in `area`, in no fixed order. */
  valuesIn(sheet: number, area: XlsxArea): XlsxValue[] {
    const found = this.#call((file) =>
      file.valuesIn(sheet, Uint32Array.of(area.r0, area.c0, area.r1, area.c1)),
    );
    try {
      const places = found.places();
      const numbers = found.numbers();
      const texts = found.texts();
      let text = 0;
      return Array.from(numbers, (number, index) => {
        const [row = 0, col = 0, format = 0, kind = 0] = places.subarray(index * PLACE_NUMBERS);
        const value =
          kind === 0
            ? number
            : kind === 1
              ? number !== 0
              : kind === 2
                ? texts[text++]!
                : { error: texts[text++] as CellErrorCode };
        return { row, col, format, value };
      });
    } finally {
      found.free();
    }
  }

  hasFormulaIn(sheet: number, area: XlsxArea): boolean {
    return this.#call((file) =>
      file.hasFormulaIn(sheet, Uint32Array.of(area.r0, area.c0, area.r1, area.c1)),
    );
  }

  /** Takes the cells of `area` out: values, formulas and formats. */
  clear(sheet: number, area: XlsxArea): void {
    this.#call((file) => {
      file.clear(sheet, Uint32Array.of(area.r0, area.c0, area.r1, area.c1));
    });
  }

  /** The array formulas entered with Ctrl+Shift+Enter that fill several cells. */
  oldArrays(sheet: number): { readonly row: number; readonly col: number }[] {
    return places_of(this.#call((file) => file.oldArrays(sheet)));
  }

  /** The formulas to mark in the sheet's `spillHolders`. */
  spillHolders(sheet: number): { readonly row: number; readonly col: number }[] {
    return places_of(this.#call((file) => file.spillHolders(sheet)));
  }

  problems(): XlsxCellProblem[] {
    const numbers = this.#call((file) => file.problems());
    return Array.from({ length: numbers.length / PROBLEM_NUMBERS }, (_, index) => {
      const at = index * PROBLEM_NUMBERS;
      const [sheet = NONE, kind = 0, row = NONE, col = NONE, count = 0] = numbers.subarray(at);
      return {
        kind: PROBLEM_KINDS[kind]!,
        sheet: sheet === NONE ? undefined : sheet,
        cell: row === NONE ? undefined : { row, col },
        count,
      };
    });
  }

  /**
   * Gives the cells to `store`, an object of the same engine. `handles` has the store's sheet for
   * each sheet of the file, or `undefined` to leave it out. Returns what the store couldn't take.
   */
  fill(
    store: CellStore,
    handles: readonly (number | undefined)[],
    styles: Uint32Array,
  ): XlsxLoadProblem[] {
    const sheets = Uint32Array.from(handles, (handle) => handle ?? NONE);
    try {
      const problems = this.#call((file) => {
        // `fill` takes the file, also when it fails.
        this.#file = undefined;
        return file.fill(store, sheets, styles);
      });
      return Array.from({ length: problems.length / LOAD_PROBLEM_TEXTS }, (_, index) => {
        const at = index * LOAD_PROBLEM_TEXTS;
        const [kind = "", name = "", cell = "", formula = ""] = problems.slice(
          at,
          at + LOAD_PROBLEM_TEXTS,
        );
        return { kind, name, cell, formula };
      });
    } finally {
      this.#release();
    }
  }

  /** Frees the cells, if `fill` didn't take them. */
  dispose(): void {
    if (this.#file === undefined) return;
    if (engineGeneration() === this.#generation) this.#file.free();
    this.#file = undefined;
    this.#release();
  }
}

/** The cells of a file for a snapshot that has none, with what a store needs to take them. */
export interface SnapshotCells {
  readonly cells: XlsxCells;
  /** The snapshot's sheet for each sheet of the file; `undefined` leaves the sheet out. */
  readonly sheets: readonly (SheetId | undefined)[];
  /** The whole style of each cell format of the file. */
  readonly styles: readonly (Style | undefined)[];
  /** Hears what the store couldn't take. */
  readonly onProblem: (problem: XlsxLoadProblem) => void;
}
