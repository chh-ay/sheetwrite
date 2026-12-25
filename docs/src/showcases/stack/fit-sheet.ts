import type { Grid } from "@sheetwrite/core";

import { rowGutterWidth } from "../column-fit.js";

/**
 * Keeps the columns exactly as wide as the room beside the row numbers and the
 * scroll bar, in the proportions they were declared with, and lets the sheet
 * end where its rows end. No step to undo.
 */
export function fitSheet(grid: Grid, checkBoxes = 0): void {
  const scroller = document.querySelector(".sw-stack__app .sheetwrite-scroller");
  const frame = scroller?.closest("main");
  const sheet = grid.store.getWorkbook().sheets[0];
  if (!scroller || !frame || sheet === undefined) return;
  const shown = sheet.columns.flatMap(({ visible, width }, col) =>
    visible === false ? [] : [{ col, width }],
  );
  const total = shown.reduce((sum, { width }) => sum + width, 0);
  const rowNumbers = checkBoxes + rowGutterWidth(sheet.rowCount, grid.getTheme().rowHeaderWidth);

  const endWithRows = () => {
    const { headerHeight, rowHeight } = grid.getTheme();
    const rows = grid.store.getWorkbook().sheets[0]?.rowCount ?? 0;
    const border = frame.offsetHeight - frame.clientHeight;
    frame.style.maxHeight = `${headerHeight + rows * rowHeight + border}px`;
  };
  endWithRows();
  grid.on("change", endWithRows);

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
