import type { CellAddress, Grid, SheetId } from "@sheetwrite/core";

import { rowGutterWidth } from "../column-fit.js";

/** The space beside a cell's text, on both sides together, and a pixel for its line. */
const CELL_SPACE = 14;
/** The rows that a column is measured on. */
const MEASURED_ROWS = 300;
/** A point of a cell's own text size, in pixels. */
const POINT = 4 / 3;
const INDENT = 10;

const pen = document.createElement("canvas").getContext("2d");

const theme_font = (grid: Grid) => String(grid.getTheme().font);

/** The width that a cell's text needs in its column. Text that runs into an empty cell needs none. */
function cell_width(grid: Grid, addr: CellAddress, next: number | undefined): number {
  const { resolved, style } = grid.store.getCell(addr);
  if (resolved === null || resolved === "" || pen === null) return 0;
  const beside = next === undefined ? null : grid.store.getCell({ ...addr, col: next }).resolved;
  if (typeof resolved === "string" && next !== undefined && (beside === null || beside === "")) {
    return 0;
  }
  const { bold, size } = style?.font ?? {};
  const font = bold ? theme_font(grid).replace(/^\d+/, "700") : theme_font(grid);
  pen.font = size === undefined ? font : font.replace(/[\d.]+px/, `${size * POINT}px`);
  const indent = (style?.alignment?.indent ?? 0) * INDENT;
  return Math.ceil(pen.measureText(grid.getCellText(addr)).width) + CELL_SPACE + indent;
}

/** Shares `room` by the declared widths, but gives no column less than it needs. */
function share(room: number, columns: readonly { width: number; need: number }[]): number[] {
  const tight = new Set<number>();
  for (;;) {
    const free = columns.reduce((sum, { need }, i) => (tight.has(i) ? sum - need : sum), room);
    const total = columns.reduce((sum, { width }, i) => (tight.has(i) ? sum : sum + width), 0);
    const widths = columns.map(({ width, need }, i) =>
      tight.has(i) ? need : Math.floor((free * width) / total),
    );
    const short = columns.findIndex(({ need }, i) => !tight.has(i) && (widths[i] ?? 0) < need);
    if (short >= 0) {
      tight.add(short);
      continue;
    }
    // The first column takes the odd pixels.
    const odd = room - widths.reduce((sum, width) => sum + width, 0);
    return widths.map((width, i) => (i === 0 ? width + Math.max(0, odd) : width));
  }
}

/** Gives the sheet the keyboard, so that the next key goes to it, also Ctrl+Z. */
export function focusSheet(): void {
  document
    .querySelector<HTMLElement>(".sw-stack__app .sheetwrite:not([inert])")
    ?.focus({ preventScroll: true });
}

/**
 * Keeps the columns exactly as wide as the room beside the row numbers and the
 * scroll bar, in the proportions they were declared with, on every sheet that
 * has the same columns, and lets the sheet end where its rows end. With
 * `leaving`, each column is at least as wide as its widest text, and where that
 * doesn't fit, those columns go, the first one first. A sheet whose rows come
 * later names the `longest` text of each column. In a workbook whose sheets
 * differ, each sheet is fitted by itself, as `only`. No step to undo.
 */
export function fitSheet(
  grid: Grid,
  leaving: readonly number[] = [],
  longest?: readonly string[],
  only?: SheetId,
): void {
  const scroller = document.querySelector(".sw-stack__app .sheetwrite-scroller");
  const frame = scroller?.closest("main");
  const fitted = () => {
    const { sheets } = grid.store.getWorkbook();
    return only === undefined ? sheets[0] : sheets.find(({ id }) => id === only);
  };
  const sheet = fitted();
  if (!scroller || !frame || sheet === undefined) return;
  const declared = sheet.columns.flatMap(({ visible, width, header }, col) =>
    visible === false ? [] : [{ col, width, header }],
  );
  const { rowHeaderWidth } = grid.getTheme();
  const rowNumbers = rowHeaderWidth === 0 ? 0 : rowGutterWidth(sheet.rowCount, rowHeaderWidth);

  const is_measured = leaving.length > 0 || only !== undefined;

  const endWithRows = () => {
    if (only !== undefined && grid.getActiveSheet() !== only) return;
    const { headerHeight, rowHeight } = grid.getTheme();
    const { rowCount = 0, hiddenRows } = fitted() ?? {};
    const rows = rowCount - (hiddenRows?.size ?? 0);
    const others = frame.offsetHeight - scroller.clientHeight; // The sheet tabs and the border
    frame.style.height = `${headerHeight + rows * rowHeight + others}px`;
  };

  /** What a column needs for all of its texts, and what it needs for its numbers: a cut number is no number. */
  const needed = (columns: typeof declared) =>
    columns.map(({ col, width, header }, i) => {
      if (!is_measured) return { col, width, need: 0, least: 0 };
      const next = columns[i + 1]?.col;
      const rows = Math.min(MEASURED_ROWS, fitted()?.rowCount ?? 0);
      if (pen !== null) pen.font = theme_font(grid).replace(/^\d+/, "700");
      const head = header.trim() === "" ? 0 : (pen?.measureText(header).width ?? 0) + CELL_SPACE;
      let [need, least] = [head, head];
      const text = longest?.[col];
      if (text !== undefined && pen !== null) {
        pen.font = theme_font(grid);
        need = least = Math.max(head, pen.measureText(text).width + CELL_SPACE);
        return { col, width, need: Math.ceil(need), least: Math.ceil(least) };
      }
      for (let row = 0; row < rows; row++) {
        const addr = { sheet: sheet.id, row, col };
        const wide = cell_width(grid, addr, next);
        need = Math.max(need, wide);
        if (typeof grid.store.getCell(addr).resolved === "number") least = Math.max(least, wide);
      }
      return { col, width, need: Math.ceil(need), least: Math.ceil(least) };
    });

  const fit = () => {
    const room = scroller.clientWidth - rowNumbers;
    if (room <= 0 || fitted() === undefined) return;
    const gone = new Set<number>();
    const kept = () => needed(declared.filter(({ col }) => !gone.has(col)));
    const fits = (columns: ReturnType<typeof kept>) =>
      columns.reduce((sum, { need }) => sum + need, 0) <= room;
    let columns = kept();
    for (const col of leaving) {
      if (fits(columns)) break;
      gone.add(col);
      columns = kept();
    }
    // A name may still be cut, a number never.
    if (!fits(columns)) columns = columns.map((column) => ({ ...column, need: column.least }));
    const widths = new Map(share(room, columns).map((width, i) => [columns[i]?.col, width]));
    const patches = grid.store
      .getWorkbook()
      .sheets.filter(({ id, columns: own }) =>
        only === undefined ? own.length === sheet.columns.length : id === only,
      )
      .flatMap(({ id, columns: own }) =>
        declared.flatMap(({ col }) => {
          const width = widths.get(col);
          const now = own[col];
          if (width === undefined) {
            return now?.visible === false
              ? []
              : [{ op: "setColumn" as const, sheet: id, col, patch: { visible: false } }];
          }
          return now?.visible !== false && now?.width === width
            ? []
            : [{ op: "setColumn" as const, sheet: id, col, patch: { width, visible: true } }];
        }),
      );
    if (patches.length > 0) grid.store.applyTransaction({ patches });
  };

  const observer = new ResizeObserver(() => {
    if (scroller.isConnected) fit();
    else observer.disconnect();
  });
  observer.observe(scroller);
  // Not at once: the observer would watch its own change, and a longer number is not in its cell yet.
  grid.on("change", () =>
    requestAnimationFrame(() => {
      if (!scroller.isConnected || fitted() === undefined) return;
      endWithRows();
      if (is_measured) fit();
    }),
  );
}
