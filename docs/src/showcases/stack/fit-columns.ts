import type { Grid } from "@sheetwrite/core";

import { rowGutterWidth } from "../column-fit.js";

/**
 * Keeps the columns exactly as wide as the room beside the row numbers and the
 * scroll bar, in the proportions they were declared with. No step to undo.
 */
export function fitColumns(grid: Grid): void {
  const scroller = document.querySelector(".sw-stack__app .sheetwrite-scroller");
  const sheet = grid.store.getWorkbook().sheets[0];
  if (scroller === null || sheet === undefined) return;
  const shown = sheet.columns.flatMap(({ visible, width }, col) =>
    visible === false ? [] : [{ col, width }],
  );
  const total = shown.reduce((sum, { width }) => sum + width, 0);
  const rowNumbers = rowGutterWidth(sheet.rowCount, grid.getTheme().rowHeaderWidth);

  const observer = new ResizeObserver(() => {
    if (!scroller.isConnected) return observer.disconnect();
    const room = scroller.clientWidth - rowNumbers;
    let [left, share] = [0, 0];
    const patches = shown.map(({ col, width }) => {
      const start = left;
      share += width / total;
      left = Math.floor(room * share + 1e-6);
      return { op: "setColumn" as const, sheet: sheet.id, col, patch: { width: left - start } };
    });
    if (room > 0) grid.store.applyTransaction({ patches });
  });
  observer.observe(scroller);
}
