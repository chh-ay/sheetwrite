import type { CellStore, ExcelModelRows, XlsxCells, XlsxExport } from "@sheetwrite/wasm";

import { availableEngine, engineFailure, engineGeneration, holdEngine } from "./engine.js";
import { errorMessage } from "./error-text.js";
import { SheetwriteError } from "./errors.js";
import { modelRowsOf, NewExcelModel, slopModelTableIds } from "./new-excel-model.js";
import type { MergeRange, Range, SheetId } from "./types/coordinates.js";
import type { WorkbookSnapshot } from "./types/document.js";
import type { Style } from "./types/style.js";
import type { SpellFormula, XlsxCellSource, XlsxFile, XlsxFileLimits } from "./xlsx-file.js";

/** The engine of the store with the cells. */
interface CellSource {
  readonly isDisposed: boolean;
  xlsxSource(): { readonly store: CellStore; readonly handles: ReadonlyMap<SheetId, number> };
  styleTable(): readonly Style[];
  pivotOutputs(sheet: SheetId): readonly { readonly range: Range }[];
}

/**
 * All cells of a store as they are now, for a file that is written in many steps. The store may
 * change meanwhile: before its first change, the engine takes the cells that aren't written yet.
 * `dispose` has to run.
 */
export class XlsxStoreCells implements XlsxCellSource {
  readonly #generation = engineGeneration();
  readonly #release = holdEngine();
  readonly #cells: XlsxCells;
  readonly #store: CellStore;
  readonly #handles: ReadonlyMap<SheetId, number>;
  readonly #pivot_areas: ReadonlyMap<SheetId, readonly MergeRange[]>;
  readonly styles: readonly Style[];
  /** Absent for a workbook without a data model. */
  readonly #model_rows: ExcelModelRows | undefined;
  readonly #models: NewExcelModel[] = [];
  /** The tables that Excel's data model needs. */
  readonly modelTableIds: ReadonlySet<string>;
  #is_disposed = false;

  /**
   * `loadXlsxExport` comes first. `snapshot` is of the same moment as the store, and `owned` is a
   * store that nobody else has.
   */
  constructor(
    private readonly engine: CellSource,
    snapshot: WorkbookSnapshot,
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
      this.modelTableIds = slopModelTableIds(snapshot);
      this.#model_rows = modelRowsOf(snapshot, this.modelTableIds, store);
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

  /**
   * A new data model for the file, or nothing for a workbook that needs none. `old` is the model of
   * the file that the workbook came from; no file of it, and not its rows together, may take more
   * than `unpackedBytesMax`.
   */
  newModel(old: Uint8Array | undefined, unpackedBytesMax: number): NewExcelModel | undefined {
    this.#assert_open();
    if (this.#model_rows === undefined) return undefined;
    const model = new NewExcelModel(this.#model_rows, this.#store, old, unpackedBytesMax);
    this.#models.push(model);
    return model;
  }

  columnStyles(sheet: SheetId): Uint32Array {
    this.#assert_open();
    return this.#cells.columnStyles(this.#store, this.handleOf(sheet));
  }

  writeRows(file: XlsxExport, count: number, spell: SpellFormula | undefined): boolean {
    this.#assert_open();
    return file.rows(this.#cells, this.#store, count, spell);
  }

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
    if (engineGeneration() === this.#generation) {
      for (const model of this.#models) model.dispose();
      this.#model_rows?.free();
      this.#cells.free();
    }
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
