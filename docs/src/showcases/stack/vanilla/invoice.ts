import { createGrid, type Theme } from "@sheetwrite/core";

import { fitSheet } from "../fit-sheet.js";
import { data, lastRow, total, workbook } from "./items.js";

const config = { toolbar: false, tabs: false, freezeBars: false };

/** Shows the invoice in `sheet`, and its sum in `sum`. */
export async function showInvoice(sheet: HTMLElement, sum: HTMLElement, theme: Partial<Theme>) {
  const grid = await createGrid(sheet, {
    workbook,
    data,
    theme,
    config,
    presentation: "data-grid",
  });
  fitSheet(grid);
  const bold = { op: "setRangeStyle", range: lastRow, style: { font: { bold: true } } } as const;
  grid.store.applyTransaction({ patches: [bold] });

  // The sheet calculates the sum; the page shows it again after each change.
  const show = () => {
    const amount = Number(grid.store.getCell(total).resolved);
    sum.textContent = amount.toLocaleString("en-US", { style: "currency", currency: "USD" });
  };
  show();
  grid.on("change", show);
  return grid;
}
