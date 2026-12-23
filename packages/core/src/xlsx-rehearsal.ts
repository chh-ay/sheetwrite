import type { EngineInstance } from "@sheetwrite/wasm";

import { hasRoomToOpen, noRoomError } from "./engine-room.js";

/**
 * The cells need their space once in the store and once more on their way into a snapshot. File >
 * Open makes no snapshot, but the workbook also has to calculate and take edits.
 */
const COPIES = 2;
/** For what a workbook takes beside its cells, such as names, styles and undo steps. */
const SPARE_BYTES = 8 * 1024 * 1024;

/** Throws when `engine` has no room for the workbook in `file`. Nothing in `engine` changes. */
export function assertRoomForXlsx(
  engine: EngineInstance,
  file: Uint8Array,
  filledCellsMax: number,
): void {
  const has_room = hasRoomToOpen(
    engine,
    (rehearsal) => fill_store(rehearsal, file, filledCellsMax),
    (bytes) => COPIES * bytes + SPARE_BYTES,
  );
  if (!has_room) throw noRoomError("xlsx-import");
}

function fill_store(engine: EngineInstance, file: Uint8Array, filled_cells_max: number): void {
  const cells = new engine.XlsxImport(file, filled_cells_max);
  const sizes = cells.sheetSizes();
  const cell_counts = cells.cellCounts();
  const store = new engine.CellStore();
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
}
