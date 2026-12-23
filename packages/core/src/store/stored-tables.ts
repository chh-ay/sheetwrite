// Stored tables: read-only model tables whose rows only Excel's data model
// holds. Their rows stay in the kept model part of the workbook; the XLSX
// add-on reads them (off the main thread where it can) each time a store
// loads the workbook, and they go to the engine once, column by column, as
// Excel stored them. A store loads this module only for a workbook that has
// stored tables.

import type { CellStore } from "@sheetwrite/wasm";

import type {
  DataModel,
  DecodedStoredTable,
  StoredTable,
  StoredTableId,
  StoredTableStatus,
} from "../types/data-model.js";
import type { XlsxSourcePart, XlsxSourceSnapshot } from "../types/document.js";
import { xlsxModelStoreReader } from "../xlsx-slots.js";

/** `kind` of a stored number column, and of a true/false one, in the engine's calls. */
const NUMBER_KIND = 0;
const BOOLEAN_KIND = 1;

/** Puts the rows of `tables` in `wasm`, each column with one call: `decoded[i]` holds those of `tables[i]`. */
function send_stored_tables(
  wasm: CellStore,
  tables: readonly StoredTable[],
  decoded: readonly DecodedStoredTable[],
): void {
  tables.forEach((table, table_index) => {
    const rows = decoded[table_index];
    if (rows === undefined) return;
    wasm.setStoredTable(
      table.id,
      table.name,
      rows.rows,
      table.columns.map((column) => column.id),
    );
    rows.columns.forEach((column, index) => {
      const kind = table.columns[index]?.type === "boolean" ? BOOLEAN_KIND : NUMBER_KIND;
      const values = column.values;
      if (values.encoding === "text") {
        wasm.setStoredTextColumn(table.id, index, column.ids, values.text, values.ends);
      } else if (values.encoding === "numbers") {
        wasm.setStoredNumberColumn(table.id, index, kind, column.ids, values.numbers);
      } else {
        wasm.setStoredArithmeticColumn(
          table.id,
          index,
          kind,
          column.ids,
          values.base,
          values.magnitude,
        );
      }
    });
  });
}

/** The kept model part of `source` that holds the stored tables' rows. */
function model_part(source: XlsxSourceSnapshot | undefined): XlsxSourcePart | undefined {
  const graph = source?.graphs.find((candidate) => candidate.dataModel !== undefined);
  return graph === undefined ? undefined : source?.parts.find((part) => part.name === graph.target);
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

/**
 * Reads the rows of a workbook's stored tables from its kept model part
 * through the XLSX add-on and hands them to its store, keeping each table's
 * status.
 */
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
   * Starts reading the rows of `model`'s stored tables from `source` with
   * the XLSX add-on's reader. Each table is `loading` until they arrive,
   * then `ok`; it is `unavailable` with the reason when there is no model
   * part or reader, or the read fails. Resolves in each of these cases.
   */
  async load(model: DataModel | undefined, source: XlsxSourceSnapshot | undefined): Promise<void> {
    const tables: readonly StoredTable[] = model?.storedTables ?? [];
    this.statuses.clear();
    if (tables.length === 0) return;
    const fail = (reason: string) => {
      for (const table of tables) this.statuses.set(table.id, { status: "unavailable", reason });
      this.host.changed();
    };
    const part = model_part(source);
    if (part === undefined) {
      fail("the workbook no longer keeps Excel's data model part, which holds the rows");
      return;
    }
    const reader = xlsxModelStoreReader();
    if (reader === null) {
      fail("no XLSX add-on that reads Excel's data model is installed");
      return;
    }
    for (const table of tables) this.statuses.set(table.id, { status: "loading" });
    await reader.decodeStoredTables(part, tables).then(
      (decoded) => {
        if (this.host.disposed()) return;
        this.host.deliver((wasm) => send_stored_tables(wasm, tables, decoded));
        for (const table of tables) this.statuses.set(table.id, { status: "ok" });
        this.host.changed();
      },
      (error: unknown) => {
        if (this.host.disposed()) return;
        fail(error instanceof Error ? error.message : String(error));
      },
    );
  }
}
