import { createGrid, type Theme } from "@sheetwrite/core";

import { fitSheet } from "../fit-sheet.js";
import { createLetter } from "./letter.js";
import {
  data,
  fillRows,
  leaving,
  lineAt,
  prices,
  quantityOf,
  readInvoice,
  styles,
  type Typed,
  workbook,
} from "./order.js";

const config = { toolbar: false, freezeBars: false };

interface Options {
  readonly theme: Partial<Theme>;
  readonly isDark: boolean;
}

/** An invoice in `sheet`, and in `desk` the letter that the customer gets. */
export async function showInvoice(sheet: HTMLElement, desk: HTMLElement, options: Options) {
  const { theme, isDark } = options;
  const grid = await createGrid(sheet, { workbook, data, theme, config });
  grid.store.applyTransaction({ patches: [prices, ...styles(isDark)] });
  fitSheet(grid, leaving);

  const isBeside = matchMedia("(min-width: 72rem)");
  fillRows(grid, isBeside.matches);
  isBeside.addEventListener("change", () => fillRows(grid, isBeside.matches));

  // A line of the letter leads to its quantity in the sheet.
  const letter = createLetter(desk, (line) => {
    grid.setSelection({ kind: "cell", addr: quantityOf(line) });
    document.querySelector<HTMLElement>("main .sheetwrite")?.focus({ preventScroll: true });
  });

  // The letter follows the sheet: each change, and each key before Enter.
  const show = (typed?: Typed) => letter.show(readInvoice(grid, typed));
  const showTyped = () => {
    const editor = sheet.querySelector<HTMLTextAreaElement>(".sheetwrite-editor");
    const selection = grid.getSelection();
    const isTyping = editor !== null && selection?.kind === "cell";
    show(isTyping ? { ...selection.addr, text: editor.value } : undefined);
  };
  sheet.addEventListener("input", showTyped);
  grid.on("cell-mode", ({ mode }) => (mode === "ready" ? show() : showTyped()));
  grid.store.on("change", () => show());
  show();

  const mark = () => {
    const selection = grid.getSelection();
    letter.mark(selection?.kind === "cell" ? lineAt(selection.addr) : -1);
  };
  grid.on("selection", mark);
  mark();

  return grid;
}
