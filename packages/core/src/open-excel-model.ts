import type { CellStore, EngineInstance, ExcelModel, StoredTableImport } from "@sheetwrite/wasm";

import {
  availableEngine,
  engineFailedError,
  engineFailure,
  engineGeneration,
  holdEngine,
  loadEngineFamilies,
} from "./engine.js";
import { SheetwriteError } from "./errors.js";
import { PageTurns } from "./page-turns.js";
import { slopModelChanges, slopModelOf } from "./store/data-model.slop.js";
import type { DataModel, StoredColumnType, StoredTable } from "./types/data-model.js";
import { DEFAULT_XLSX_RESOURCE_LIMITS } from "./xlsx-resource-limits.js";

/** A column of a model table as Excel stores it: a number for each row, and each distinct value once. */
export interface ExcelModelColumn {
  /** Less than 3 is blank; 3 is the first value. */
  readonly ids: Int32Array;
  readonly values:
    | { readonly encoding: "texts"; readonly texts: readonly string[] }
    | { readonly encoding: "numbers"; readonly numbers: Float64Array }
    /** `(id + base) / magnitude` */
    | { readonly encoding: "scaled"; readonly base: number; readonly magnitude: number };
}

/** A model table's rows on their way into a store. */
export interface ArrivedTable {
  readonly table: StoredTable;
  readonly rows: StoredTableImport;
}

/** A table of the workbook that Excel's model has, by its name there. */
export interface SlopModelTable {
  readonly id: string;
  readonly name: string;
  readonly excelName: string;
  /** Without the calculated ones. */
  readonly columns: readonly { readonly id: string; readonly name: string }[];
}

/** Whether the engine refused the part or something in it, and not that the engine stopped. */
export function isDamagedModel(error: unknown): error is Error {
  return error instanceof Error && !(error instanceof SheetwriteError);
}

/**
 * The part of an XLSX file with Excel's own data model, `xl/model/item.data`. It lies in the
 * engine's memory until `dispose`, which has to run.
 */
export class OpenExcelModel {
  readonly #generation = engineGeneration();
  readonly #release = holdEngine();
  readonly #model: ExcelModel;

  private constructor(engine: EngineInstance, part: Uint8Array, unpacked_bytes_max: number) {
    try {
      this.#model = new engine.ExcelModel(part, unpacked_bytes_max);
    } catch (error) {
      this.#release();
      throw engineFailure(error, this.#generation);
    }
  }

  /**
   * Rejects for a part whose list of files can't be read. `unpackedBytesMax` is the most that a
   * file of it, and all rows that are read, may take.
   */
  static async open(
    part: Uint8Array,
    unpackedBytesMax: number = DEFAULT_XLSX_RESOURCE_LIMITS.maxEntryUncompressedBytes,
  ): Promise<OpenExcelModel> {
    await loadEngineFamilies(["dataModel"]);
    return new OpenExcelModel(availableEngine(), part, unpackedBytesMax);
  }

  /** After a trap the engine's objects can't be used, not even to free them. */
  #call<T>(work: (model: ExcelModel) => T): T {
    if (engineGeneration() !== this.#generation) throw engineFailedError();
    try {
      return work(this.#model);
    } catch (error) {
      throw engineFailure(error, this.#generation);
    }
  }

  /** Whether Sheetwrite wrote the model and Excel hasn't loaded it since. */
  isFromSheetwrite(): boolean {
    return this.#call((model) => model.isFromSheetwrite());
  }

  /**
   * The relationships, measures, calculated columns, date tables and hierarchies, with the ids
   * that they have in `saved`, and a sentence for each one that can't be used here.
   */
  async slopObjects(
    tables: readonly SlopModelTable[],
    saved: DataModel | undefined,
  ): Promise<{ readonly model: DataModel; readonly problems: readonly string[] }> {
    await loadEngineFamilies(["dax", "objects"]);
    return this.#call((model) => {
      const known = new (availableEngine().ExcelModelTables)();
      try {
        for (const { id, name, excelName, columns } of tables) {
          const ids = columns.map((column) => column.id);
          const names = columns.map((column) => column.name);
          // What names a table without a usable ID is told as a problem.
          known.add(id, name, excelName, ids, names);
        }
        const read = model.objects(known, slopModelChanges(saved));
        if (read === undefined) throw new Error("The code for the data model isn't loaded");
        const [changes = "[]", ...problems] = read;
        return { model: slopModelOf(changes), problems };
      } finally {
        known.free();
      }
    });
  }

  /** The files whose path `isWanted` accepts, unpacked. Folders end with `\`. */
  files(
    isWanted: (path: string) => boolean,
  ): { readonly path: string; readonly content: Uint8Array }[] {
    return this.#call((model) =>
      model
        .paths()
        .flatMap((path, index) => (isWanted(path) ? [{ path, content: model.file(index) }] : [])),
    );
  }

  /**
   * The columns of the table with Excel's ID `excelId`, without the calculated ones. Throws if one
   * of its rows can't be read.
   */
  table(excelId: string): {
    readonly rows: number;
    readonly columns: readonly { readonly name: string; readonly type: StoredColumnType }[];
  } {
    return this.#call((model) => {
      const table = model.table(excelId);
      try {
        model.checkRows(table);
        const types = table.columnTypes() as StoredColumnType[];
        const columns = table.columnNames().map((name, index) => ({ name, type: types[index]! }));
        return { rows: table.rowCount(), columns };
      } finally {
        table.free();
      }
    });
  }

  /** The rows of the columns `names` of a table. */
  columns(excelId: string, names: readonly string[]): ExcelModelColumn[] {
    return this.#call((model) => {
      const table = model.table(excelId);
      try {
        const places = new Map(table.columnNames().map((name, index) => [name, index]));
        return names.map((name) => {
          const place = places.get(name);
          if (place === undefined) throw new Error(`The data model has no column ${name}`);
          const column = model.column(table, place);
          try {
            const [base = 0, magnitude = 1] = column.scale() ?? [];
            const texts = column.texts();
            const numbers = column.numbers();
            const values: ExcelModelColumn["values"] = texts
              ? { encoding: "texts", texts }
              : numbers
                ? { encoding: "numbers", numbers }
                : { encoding: "scaled", base, magnitude };
            return { ids: column.ids(), values };
          } finally {
            column.free();
          }
        });
      } finally {
        table.free();
      }
    });
  }

  /** Reads the rows of `table` for a store, with pauses for the page. */
  async read(table: StoredTable): Promise<ArrivedTable> {
    const { id, name, source } = table;
    const column_ids = table.columns.map((column) => column.id);
    const rows = this.#call((model) => model.readTable(source.table, id, name, column_ids));
    try {
      const turns = new PageTurns();
      while (this.#call((model) => rows.readColumn(model))) {
        if (turns.isOver) await turns.pause();
      }
      return { table, rows };
    } catch (error) {
      if (engineGeneration() === this.#generation) rows.free();
      throw error;
    }
  }

  /** Gives a table that was read to `store`, an object of the same engine. */
  fill(store: CellStore, { rows }: ArrivedTable): void {
    this.#call((model) => rows.fill(model, store));
  }

  dispose(): void {
    if (engineGeneration() === this.#generation) this.#model.free();
    this.#release();
  }
}
