import type { CellStore, XlsxCells, XlsxExport } from "@sheetwrite/wasm";

import {
  availableEngine,
  engineFailure,
  engineGeneration,
  holdEngine,
  loadEngineFamilies,
} from "./engine.js";
import { errorMessage } from "./error-text.js";
import { SheetwriteError } from "./errors.js";
import type { CellStyle } from "./types/cell.js";
import type { MergeRange, Range, SheetId } from "./types/coordinates.js";
import type { XlsxFile, XlsxFileLimits } from "./xlsx-file.js";

/** Gives a formula's text another form, or `undefined` to leave it. */
export type SpellFormula = (formula: string) => string | undefined;

/** The engine of the store with the cells. */
interface CellSource {
  readonly isDisposed: boolean;
  xlsxSource(): { readonly store: CellStore; readonly handles: ReadonlyMap<SheetId, number> };
  styleTable(): readonly CellStyle[];
  pivotOutputs(sheet: SheetId): readonly { readonly range: Range }[];
}

/** Loads what {@link XlsxStoreCells} needs. */
export function loadXlsxExport(): Promise<void> {
  return loadEngineFamilies(["xlsxExport", "xlsx"]);
}

/**
 * All cells of a store as they are now, for a file that is written in many steps. The store may
 * change meanwhile: before its first change, the engine takes the cells that aren't written yet.
 * `dispose` has to run.
 */
export class XlsxStoreCells {
  readonly #generation = engineGeneration();
  readonly #release = holdEngine();
  readonly #cells: XlsxCells;
  readonly #store: CellStore;
  readonly #handles: ReadonlyMap<SheetId, number>;
  readonly #pivot_areas: ReadonlyMap<SheetId, readonly MergeRange[]>;
  /** By the store's number of each style. */
  readonly styles: readonly CellStyle[];
  #is_disposed = false;

  /** `loadXlsxExport` comes first. `owned` is a store that nobody else has. */
  constructor(
    private readonly engine: CellSource,
    private readonly owned?: { dispose(): void },
  ) {
    try {
      const { store, handles } = engine.xlsxSource();
      this.#store = store;
      this.#handles = handles;
      this.styles = engine.styleTable();
      this.#pivot_areas = new Map(
        [...handles.keys()].map((sheet) => [
          sheet,
          engine.pivotOutputs(sheet).map(({ range: { start, end } }) => ({
            r0: start.row,
            c0: start.col,
            r1: end.row,
            c1: end.col,
          })),
        ]),
      );
      // Last, because a call that may change the store makes the engine take the cells.
      this.#cells = new (availableEngine().XlsxCells)(store);
    } catch (error) {
      this.#release();
      throw engineFailure(error, this.#generation);
    }
  }

  /**
   * A file for these cells. It comes from here, because an app can have a second copy of core for
   * the add-on, and a file of that one's engine can't take them.
   */
  async openFile(hasMacros: boolean, limits: XlsxFileLimits): Promise<XlsxFile> {
    // Loads on the first export, like the engine module that writes.
    const file_module = await import("./xlsx-file.js");
    return new file_module.XlsxFile(hasMacros, limits, this);
  }

  /** Each column of `sheet` with a style that a cell of it has, two numbers for each. */
  columnStyles(sheet: SheetId): Uint32Array {
    this.#assert_open();
    return this.#cells.columnStyles(this.#store, this.handleOf(sheet));
  }

  /** Writes up to `count` more rows of the open sheet; false after the last one. */
  writeRows(file: XlsxExport, count: number, spell: SpellFormula | undefined): boolean {
    this.#assert_open();
    return file.rows(this.#cells, this.#store, count, spell);
  }

  /** The engine's number of `sheet`, also after the sheet was deleted. */
  handleOf(sheet: SheetId): number {
    const handle = this.#handles.get(sheet);
    if (handle === undefined) throw new Error(`the XLSX file has no sheet ${sheet}`);
    return handle;
  }

  /** Where the store shows the output of pivot tables. */
  pivotAreas(sheet: SheetId): readonly MergeRange[] {
    return this.#pivot_areas.get(sheet) ?? [];
  }

  dispose(): void {
    if (this.#is_disposed) return;
    this.#is_disposed = true;
    if (engineGeneration() === this.#generation) this.#cells.free();
    this.owned?.dispose();
    this.#release();
  }

  #assert_open(): void {
    if (!this.engine.isDisposed) return;
    throw new SheetwriteError(
      "aborted",
      "xlsx-export",
      errorMessage("xlsx-export-store-disposed", "The store was disposed during the export"),
    );
  }
}
