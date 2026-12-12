// The tables of the data model as the model panels list them: the workbook
// tables, then the stored tables, the read-only tables whose rows only
// Excel's data model holds. A stored table is marked read-only and shows its
// row count wherever a panel names it, and its rows' load status where a
// panel lists it.

import type { ModelTableColumns } from "../data-model.js";
import type { SheetwriteStore } from "../store.js";
import type { Workbook } from "../types/document.js";
import type { Store } from "../types/store.js";
import { countText } from "./field-words.js";

/** One table of the data model. */
export interface ModelTableEntry extends ModelTableColumns {
  /** Data rows: below a workbook table's header and above its totals. */
  readonly rows: number;
  /** A stored table: read-only, its rows held by Excel's data model alone. */
  readonly stored: boolean;
}

/** The tables of `workbook`'s data model: its workbook tables, then its stored tables. */
export function modelTableEntries(workbook: Workbook): ModelTableEntry[] {
  return [
    ...workbook.sheets.flatMap((sheet) =>
      (sheet.tables ?? []).map((table) => ({
        id: table.id,
        name: table.name,
        columns: table.columns,
        rows:
          table.range.end.row -
          table.range.start.row +
          1 -
          (table.headerRow ? 1 : 0) -
          (table.totalsRow ? 1 : 0),
        stored: false,
      })),
    ),
    ...(workbook.dataModel?.storedTables ?? []).map((table) => ({
      id: table.id,
      name: table.name,
      columns: table.columns,
      rows: table.rows,
      stored: true,
    })),
  ];
}

/** How a picker names `table`: a stored table carries its read-only mark and row count. */
export function modelTableLabel(table: ModelTableEntry): string {
  return table.stored ? `${table.name} (read-only, ${countText(table.rows, "row")})` : table.name;
}

function reports_stored_status(
  store: Store,
): store is Store & Pick<SheetwriteStore, "getStoredTableStatus"> {
  return "getStoredTableStatus" in store && typeof store.getStoredTableStatus === "function";
}

/**
 * Whether the engine holds the rows of table `id`: always for a workbook
 * table, and for a stored table once they loaded. Until then its keys and
 * dates can't be checked.
 */
export function modelRowsLoaded(store: Store, workbook: Workbook, id: string): boolean {
  if (!workbook.dataModel?.storedTables?.some((table) => table.id === id)) return true;
  return reports_stored_status(store) && store.getStoredTableStatus(id)?.status === "ok";
}

/**
 * The words a list row shows under `table`'s name: the read-only mark of a
 * stored table, its columns and rows, and, while a stored table's rows are
 * not in the engine, why.
 */
export function modelTableDetail(store: Store, table: ModelTableEntry): string[] {
  const words = [countText(table.columns.length, "column"), countText(table.rows, "row")];
  if (!table.stored) return words;
  const status = reports_stored_status(store) ? store.getStoredTableStatus(table.id) : undefined;
  return [
    "Read-only",
    ...words,
    ...(status?.status === "loading" ? ["Loading rows…"] : []),
    ...(status?.status === "unavailable" ? [`Rows unavailable: ${status.reason}`] : []),
  ];
}
