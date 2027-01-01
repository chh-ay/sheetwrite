import {
  availableEngine,
  buildOnLentEngine,
  loadEngineFamilies,
  requestedFamiliesLoaded,
} from "./engine.js";
import { MODEL_SAVE_FAMILIES, slopModelTableIds } from "./new-excel-model.js";
import type { SnapshotValidationOptions } from "./snapshot-limits.js";
import { storeEngine } from "./store/engine-registry.js";
import type { DocumentOp, WorkbookSnapshot } from "./types/document.js";
import { loadXlsxExport } from "./xlsx-export-modules.js";
import { XlsxStoreCells } from "./xlsx-store-cells.js";

/** `snapshot` after somebody has removed these tables, also for formulas and pivots that read them. */
export async function snapshotWithoutTables(
  snapshot: WorkbookSnapshot,
  tables: readonly { readonly sheet: string; readonly tableId: string }[],
  limits: SnapshotValidationOptions["resourceLimits"],
): Promise<WorkbookSnapshot> {
  // As below: the store is large, and a page that never saves a file doesn't load it here.
  const { SheetwriteStore } = await import("./store.js");
  const store = buildOnLentEngine(availableEngine(), () =>
    SheetwriteStore.fromSnapshot(snapshot, { snapshotResourceLimits: limits }),
  );
  try {
    await requestedFamiliesLoaded();
    const patches = tables.map((table): DocumentOp => ({ op: "removeTable", ...table }));
    const { status } = store.applyTransaction({ patches });
    if (status !== "applied") throw new Error("an XLSX export couldn't leave out a table");
    return store.exportSnapshot();
  } finally {
    store.dispose();
  }
}

/** The cells of `snapshot`, which fits `limits`, with the results of its formulas. */
export async function cellsOfSnapshot(
  snapshot: WorkbookSnapshot,
  limits: SnapshotValidationOptions["resourceLimits"],
): Promise<XlsxStoreCells> {
  await loadXlsxExport();
  if (slopModelTableIds(snapshot).size > 0) await loadEngineFamilies(MODEL_SAVE_FAMILIES);
  const { SheetwriteStore } = await import("./store.js");
  // What the workbook keeps of the file it came from isn't about its cells.
  const { xlsxSource: _source, ...workbook } = snapshot.workbook;
  const store = buildOnLentEngine(availableEngine(), () =>
    SheetwriteStore.fromSnapshot({ ...snapshot, workbook }, { snapshotResourceLimits: limits }),
  );
  try {
    await requestedFamiliesLoaded();
    const engine = storeEngine(store);
    if (engine === null) throw new Error("the store of an XLSX export has no engine");
    return new XlsxStoreCells(engine, snapshot, store);
  } catch (error) {
    store.dispose();
    throw error;
  }
}
