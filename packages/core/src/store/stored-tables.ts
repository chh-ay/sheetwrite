// Stored tables: read-only model tables whose rows only Excel's data model
// holds. The rows stay in the kept model part of the workbook, and the engine
// reads them from it each time a store loads the workbook. A store loads this
// module only for a workbook that has stored tables.

import type { CellStore } from "@sheetwrite/wasm";

import { type ArrivedTable, OpenExcelModel } from "../open-excel-model.js";
import type {
  DataModel,
  StoredTable,
  StoredTableId,
  StoredTableStatus,
} from "../types/data-model.js";
import type { XlsxSourcePart, XlsxSourceSnapshot } from "../types/document.js";

/** `XlsxSourcePart.method` of a part stored without compression. */
const STORED_METHOD = 0;

/** The kept model part of `source` that holds the stored tables' rows. */
function model_part(source: XlsxSourceSnapshot | undefined): XlsxSourcePart | undefined {
  const graph = source?.graphs.find((candidate) => candidate.dataModel !== undefined);
  return graph === undefined ? undefined : source?.parts.find((part) => part.name === graph.target);
}

/** The bytes of a kept part. The browser inflates them, because core has no inflater of its own. */
async function part_bytes(part: XlsxSourcePart): Promise<Uint8Array> {
  const stored = Uint8Array.fromBase64(part.data);
  if (part.method === STORED_METHOD) return stored;

  const inflated = new Blob([stored]).stream().pipeThrough(new DecompressionStream("deflate-raw"));
  return new Response(inflated).bytes();
}

/** What the loader needs of its store. */
export interface StoredTableHost {
  /** Whether the store is gone, so rows that arrive late are dropped. */
  readonly disposed: () => boolean;
  /** Hands over `send`, which puts the rows in an engine. */
  readonly deliver: (send: (wasm: CellStore) => void) => void;
  /** Tells listeners that results or a table's status changed. */
  readonly changed: () => void;
}

/** Reads the rows of a workbook's stored tables and hands them to its store, keeping each table's status. */
export class StoredTableLoader {
  private readonly statuses = new Map<StoredTableId, StoredTableStatus>();

  constructor(private host: StoredTableHost) {}

  /** This loader, delivering to `host` from now on: a store that takes over a document's engine. */
  rehost(host: StoredTableHost): this {
    this.host = host;
    return this;
  }

  /** The status of stored table `id`; undefined for an ID the model does not list. */
  status(id: StoredTableId): StoredTableStatus | undefined {
    return this.statuses.get(id);
  }

  /**
   * Reads the rows of `model`'s stored tables from `source`. Each table is
   * `loading` until all are read, then `ok`, or `unavailable` with the reason
   * when there is no model part or its rows are damaged. Resolves in each of
   * these cases.
   */
  async load(model: DataModel | undefined, source: XlsxSourceSnapshot | undefined): Promise<void> {
    const tables: readonly StoredTable[] = model?.storedTables ?? [];
    this.statuses.clear();
    if (tables.length === 0) return;
    const part = model_part(source);
    if (part === undefined) {
      const reason = "the workbook no longer keeps Excel's data model part, which holds the rows";
      this.settle(tables, { status: "unavailable", reason });
      this.host.changed();
      return;
    }

    this.settle(tables, { status: "loading" });
    try {
      const excel_model = await OpenExcelModel.open(await part_bytes(part));
      try {
        await this.read_tables(excel_model, tables);
      } finally {
        excel_model.dispose();
      }
    } catch (error) {
      this.settle(tables, unavailable(error));
    }
    if (!this.host.disposed()) this.host.changed();
  }

  /** A damaged table costs only itself. The others arrive together, so the workbook calculates once. */
  private async read_tables(model: OpenExcelModel, tables: readonly StoredTable[]): Promise<void> {
    const arrived: ArrivedTable[] = [];
    for (const table of tables) {
      try {
        arrived.push(await model.read(table));
      } catch (error) {
        this.settle([table], unavailable(error));
      }
    }
    if (this.host.disposed()) return;

    this.host.deliver((wasm) => {
      for (const table of arrived) {
        model.fill(wasm, table);
        this.settle([table.table], { status: "ok" });
      }
    });
  }

  private settle(tables: readonly StoredTable[], status: StoredTableStatus): void {
    for (const table of tables) this.statuses.set(table.id, status);
  }
}

function unavailable(error: unknown): StoredTableStatus {
  const reason = error instanceof Error ? error.message : String(error);
  return { status: "unavailable", reason };
}
