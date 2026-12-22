// File > Open hands the store the check the reader made of the snapshot, in place of the store's
// own validation. The document it opens must be the one the same file gives a host that reads it
// with `fromXlsxWorkbookFile` and loads the snapshot, which the store validates in full.

import { afterEach, beforeAll, beforeEach, expect, it } from "bun:test";

import {
  createGridFromSnapshot,
  fromXlsxWorkbookFile,
  type Grid,
  initSheetwrite,
} from "@sheetwrite/core";
import { installCanvasTestStubs } from "@sheetwrite/core/testing";

import { xlsxAddon } from "../src/index.js";
import { trimCellStyles } from "../src/reader-cells.js";
import { book, sheet } from "./workbook-fixtures.js";

const FIXTURES = [
  "shared-formula.xlsx",
  "excel-sort-formulas-input.xlsx",
  "libreoffice-rich.xlsx",
  "preserve-WithChart.xlsx",
  "preserve-ExcelPivotTableSample.xlsx",
];

let grid: Grid;
let host: HTMLDivElement;
let restore: () => void;

beforeAll(async () => {
  await initSheetwrite({ addons: [xlsxAddon()] });
});
beforeEach(() => {
  restore = installCanvasTestStubs();
  host = document.createElement("div");
  document.body.append(host);
  grid = createGridFromSnapshot(host, book([sheet("before", "Before")]));
});
afterEach(() => {
  grid.destroy();
  host.remove();
  restore();
});

/** Chooses `file` in the picker File > Open shows; settles as the open does. */
async function open_file(file: File): Promise<void> {
  const shown = Promise.withResolvers<HTMLInputElement>();
  const observer = new MutationObserver(() => {
    const added = host.querySelector('input[type="file"]');
    if (added instanceof HTMLInputElement) shown.resolve(added);
  });
  observer.observe(host, { childList: true, subtree: true });
  const opened = grid.actions.importXlsx();
  const picker = await shown.promise;
  observer.disconnect();
  Object.defineProperty(picker, "files", { value: { item: () => file } });
  picker.dispatchEvent(new Event("change"));
  await opened;
}

it.each(FIXTURES)("opens %s as the document its snapshot loads", async (name) => {
  const bytes = await Bun.file(new URL(`./fixtures/${name}`, import.meta.url)).arrayBuffer();
  const file = new File([bytes], name);
  const other_host = document.createElement("div");
  document.body.append(other_host);
  const loaded = createGridFromSnapshot(other_host, await fromXlsxWorkbookFile(file));

  try {
    await open_file(file);

    // Cells that go straight to the store also name what their column says anyway.
    const [opened, expected] = [grid.exportSnapshot(), loaded.exportSnapshot()];
    trimCellStyles(opened.sheets);
    trimCellStyles(expected.sheets);
    expect(opened).toEqual(expected);
  } finally {
    loaded.destroy();
    other_host.remove();
  }
});
