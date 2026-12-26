import type { StoreDataEngine } from "../store/data-engine.js";
import type { SheetId } from "../types/coordinates.js";
import type { HistoryDiffRequest, Rect } from "./diff.js";
import {
  compared,
  MAX_HISTORY_DIFF_ENTRIES,
  styleTables,
  transferOf,
  WINDOW_CELLS,
} from "./diff.js";

/**
 * Sorted rows of `rect` on `sheet` where the two engines' cells differ in
 * source or style, compared by position. Styles are compared by content.
 */
export type RowComparer = (
  left: StoreDataEngine,
  right: StoreDataEngine,
  sheet: SheetId,
  rect: Rect,
) => number[];

/**
 * Load the history diff kernel and return a row comparer that runs on it.
 * `source` overrides where its WASM comes from, as `HistoryDiffRequest.kernel`.
 */
export async function loadRowComparer(source?: HistoryDiffRequest["kernel"]): Promise<RowComparer> {
  const { DiffKernel, loadHistoryKernel: load_history_kernel } =
    await import("@sheetwrite/wasm/history");
  await load_history_kernel(source);

  return (left, right, sheet, rect) => {
    const rows = rect.r1 - rect.r0 + 1;
    const cols = rect.c1 - rect.c0 + 1;
    const window_rows = Math.max(1, Math.floor(WINDOW_CELLS / cols));
    const kernel = new DiffKernel(MAX_HISTORY_DIFF_ENTRIES);

    const changed_rows = (): number[] => {
      // Rows and columns of the kernel's sheet count from the rectangle's first cell.
      const slot = kernel.addEarlierSheet(rows, cols, true);
      kernel.finishSheet(slot, rows, cols);
      const [left_styles, right_styles] = styleTables(left, right);
      kernel.setStyles(left_styles, right_styles);

      const changed: number[] = [];
      for (let row0 = 0; row0 < rows; row0 += window_rows) {
        const count = Math.min(window_rows, rows - row0);
        const first_row = rect.r0 + row0;
        kernel.loadBefore(slot, row0, 0, transferOf(left, sheet, first_row, rect.c0, count, cols));
        kernel.loadAfter(slot, row0, 0, transferOf(right, sheet, first_row, rect.c0, count, cols));

        // A full page of changes returns early; continue from the cell it reached.
        for (let next = 0; next < count * cols;) {
          next = kernel.compare(slot, row0, 0, count, cols, next);
          const page = kernel.takeChanged();
          const page_rows = page.takeRows();
          page.free();
          for (const row of page_rows) {
            if (changed[changed.length - 1] !== rect.r0 + row) {
              changed.push(rect.r0 + row);
            }
          }
        }
      }

      return changed;
    };

    try {
      return compared(changed_rows);
    } finally {
      kernel.free();
    }
  };
}
