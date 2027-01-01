import {
  type CellStore,
  createEngine,
  createEngineFromModule,
  type EngineInstance,
  type GridReader,
} from "@sheetwrite/wasm";

import type { Edit } from "#workbook/edit";
import type { Sheet } from "#workbook/sheet";
import type { EditOptions, EditResult } from "#workbook/types";

/** Keeps the texts of one grid's numbers from a frame to the next. */
export type { GridReader };

/** Compiling takes longer than all else when a workbook opens, so a page does it once. */
let compiledEngine: Promise<WebAssembly.Module> | undefined;

/** One engine for one workbook. Nobody else knows that there is WebAssembly. */
export class Engine {
  readonly #instance: EngineInstance;
  readonly store: CellStore;

  private constructor(instance: EngineInstance) {
    this.#instance = instance;
    this.store = new instance.CellStore();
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
    if (!this.store.setSheetName(sheet, id, name)) {
      throw new Error(`The engine refused a sheet with the name ${name}.`);
    }
  }

  edit(edits: readonly Edit[], options: EditOptions, blocks: Uint8Array[]): EditResult {
    return JSON.parse(this.store.edit(JSON.stringify(edits), JSON.stringify(options), blocks));
  }

  /** `open` will answer with it. */
  get revision(): number {
    const nothing: EditResult = JSON.parse(this.store.check("[]", "{}", []));
    return nothing.localRevision;
  }

  undo(): EditResult {
    return JSON.parse(this.store.undo("{}"));
  }

  redo(): EditResult {
    return JSON.parse(this.store.redo("{}"));
  }

  openReader(): GridReader {
    return new this.#instance.GridReader();
  }

  /** `parts` holds for each part its number of rows, its number of columns, the rows and the columns. */
  view(reader: GridReader, sheetId: string, parts: Uint32Array): Uint8Array {
    return this.store.view(reader, sheetId, parts, NO_THEME);
  }

  close(): void {
    this.store.free();
    this.#instance.retire();
  }
}

/** Colors by a place in the theme aren't drawn yet. */
const NO_THEME = new Uint32Array(0);
