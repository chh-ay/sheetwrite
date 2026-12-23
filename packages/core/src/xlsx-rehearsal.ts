// An engine that runs out of memory stops, and every open workbook with it. A file that could take
// more than is left therefore opens in an engine of its own first, which may stop.

import type { EngineInstance } from "@sheetwrite/wasm";
import { createEngine } from "@sheetwrite/wasm";

import { isEngineTrap } from "./engine.js";
import { errorMessage } from "./error-text.js";
import { SheetwriteError } from "./errors.js";

const MIB = 1024 * 1024;
/**
 * The cells need their space once in the store and once more on their way into a snapshot. File >
 * Open makes no snapshot, but the workbook also has to calculate and take edits.
 */
const COPIES = 2;
/** For what a workbook takes beside its cells, such as names, styles and undo steps. */
const SPARE_MIB = 8;

/** Throws when `engine` has no room for the workbook in `file`. Nothing in `engine` changes. */
export async function assertRoomForXlsx(
  engine: EngineInstance,
  file: Uint8Array,
  filledCellsMax: number,
): Promise<void> {
  const bytes = await workbook_memory(engine, file, filledCellsMax);
  const fits =
    bytes !== undefined && engine.hasRoomFor(Math.ceil((COPIES * bytes) / MIB) + SPARE_MIB);
  if (fits) return;

  throw new SheetwriteError(
    "resource-limit",
    "xlsx-import",
    errorMessage(
      "xlsx-import-out-of-memory",
      "Sheetwrite: the file needs more memory than is left, so it was not opened. Close other workbooks, or open the file on a page of its own.",
    ),
    { context: { format: "xlsx", resource: "memory" } },
  );
}

/** What an engine needs to open the file, or `undefined` when a whole engine is too small. */
async function workbook_memory(
  engine: EngineInstance,
  file: Uint8Array,
  filled_cells_max: number,
): Promise<number | undefined> {
  const rehearsal = await createEngine(engine.getModule());
  const memory = rehearsal.getMemory();
  const bytes_before = memory.buffer.byteLength;

  try {
    const cells = new rehearsal.XlsxImport(file, filled_cells_max);
    const sizes = cells.sheetSizes();
    const cell_counts = cells.cellCounts();
    const store = new rehearsal.CellStore();
    const handles = cells.sheetNames().map((name, sheet) => {
      // The count decides whether a sheet takes memory for its whole area, so the import gives it too.
      const handle = store.addSheet(
        sizes[2 * sheet + 1] ?? 0,
        sizes[2 * sheet] ?? 0,
        cell_counts[sheet],
      );
      store.setSheetName(handle, name, name);
      return handle;
    });
    cells.fill(store, handles, new Uint32Array(cells.formatCount()));
    return memory.buffer.byteLength - bytes_before;
  } catch (error) {
    if (isEngineTrap(error)) return undefined;
    // The file itself is at fault, so opening it gives the reason.
    return 0;
  } finally {
    rehearsal.retire();
  }
}
