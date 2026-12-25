import type { Grid } from "@sheetwrite/core";

import { rowGutterWidth } from "../column-fit.js";

/**
 * Keeps the columns of the sheets that look alike exactly as wide as the room beside the row
 * numbers and the scroll bar, in the proportions they were declared with (the
 * first one takes the odd pixels), and lets the sheet end where its rows end.
 * No step to undo.
 */
export function fitSheet(grid: Grid): void {
  const scroller = document.querySelector(".sw-stack__app .sheetwrite-scroller");
  const frame = scroller?.closest("main");
  const sheet = grid.store.getWorkbook().sheets[0];
  if (!scroller || !frame || sheet === undefined) return;
  const shown = sheet.columns.flatMap(({ visible, width }, col) =>
    visible === false ? [] : [{ col, width }],
  );
  const total = shown.reduce((sum, { width }) => sum + width, 0);
  const { rowHeaderWidth } = grid.getTheme();
  const rowNumbers = rowHeaderWidth === 0 ? 0 : rowGutterWidth(sheet.rowCount, rowHeaderWidth);

  const endWithRows = () => {
    const { headerHeight, rowHeight } = grid.getTheme();
    const { rowCount = 0, hiddenRows } = grid.store.getWorkbook().sheets[0] ?? {};
    const rows = rowCount - (hiddenRows?.size ?? 0);
    const others = frame.offsetHeight - scroller.clientHeight; // The sheet tabs and the border
    frame.style.height = `${headerHeight + rows * rowHeight + others}px`;
  };
  // Also after each new width below; not at once, or the observer would watch its own change.
  grid.on("change", () => requestAnimationFrame(endWithRows));

  const observer = new ResizeObserver(() => {
    if (!scroller.isConnected) return observer.disconnect();
    const room = scroller.clientWidth - rowNumbers;
    if (room <= 0) return;
    const widths = shown.map(({ width }) => Math.floor((room * width) / total));
    const odd = room - widths.reduce((sum, width) => sum + width, 0);
    const alike = grid.store
      .getWorkbook()
      .sheets.filter(({ columns }) => columns.length === sheet.columns.length);
    const patches = alike.flatMap(({ id }) =>
      shown.map(({ col }, i) => ({
        op: "setColumn" as const,
        sheet: id,
        col,
        patch: { width: (widths[i] ?? 0) + (i === 0 ? odd : 0) },
      })),
    );
    grid.store.applyTransaction({ patches });
  });
  observer.observe(scroller);
}
