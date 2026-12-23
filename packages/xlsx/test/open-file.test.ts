// File > Open hands the store the check the reader made of the snapshot, in place of the store's
// own validation. The document it opens must be the one the same file gives a host that reads it
// with `fromXlsxWorkbookFile` and loads the snapshot, which the store validates in full.

import { afterEach, beforeAll, beforeEach, expect, it } from "bun:test";

import {
  createGridFromSnapshot,
  fromXlsxWorkbookFile,
  type Grid,
  initSheetwrite,
  SheetwriteStore,
  toXlsxWorkbook,
} from "@sheetwrite/core";
import { installCanvasTestStubs } from "@sheetwrite/core/testing";

import { sheetwriteWorkbookBackend, xlsxAddon } from "../src/index.js";
import { trimCellStyles } from "../src/reader-cells.js";
import { openFile } from "./open-file.js";
import { rawXlsx, worksheet } from "./raw-opc.js";
import {
  book,
  collectWarnings,
  editParts,
  fixture,
  partNames,
  sheet,
} from "./workbook-fixtures.js";

const FIXTURES = [
  "shared-formula.xlsx",
  "excel-sort-formulas-input.xlsx",
  "libreoffice-rich.xlsx",
  "preserve-WithChart.xlsx",
  "preserve-ExcelPivotTableSample.xlsx",
  // Its pivots stand only in Sheetwrite's metadata.
  "../../../../test/fixtures/excel-checks/model-sheetwrite-export.xlsx",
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

it.each(FIXTURES)("opens %s as the document its snapshot loads", async (name) => {
  await opens_as_its_snapshot(
    new Uint8Array(await Bun.file(new URL(`./fixtures/${name}`, import.meta.url)).arrayBuffer()),
  );
});

it("opens pivots without a content type as the document its snapshot loads", async () => {
  await opens_as_its_snapshot(
    editParts(await fixture("preserve-ExcelPivotTableSample.xlsx"), {
      "[Content_Types].xml": (xml) =>
        xml.replaceAll(/<Override [^>]*pivotTable\+xml"[^>]*\/>/g, ""),
    }),
  );
});

async function opens_as_its_snapshot(bytes: Uint8Array): Promise<void> {
  const file = new File([new Uint8Array(bytes)], "book.xlsx");
  const other_host = document.createElement("div");
  document.body.append(other_host);
  const loaded = createGridFromSnapshot(other_host, await fromXlsxWorkbookFile(file));

  try {
    await openFile(grid, host, file);

    // Cells that go straight to the store also name what their column says anyway.
    const [opened, expected] = [grid.exportSnapshot(), loaded.exportSnapshot()];
    trimCellStyles(opened.sheets);
    trimCellStyles(expected.sheets);
    expect(opened).toEqual(expected);
  } finally {
    loaded.destroy();
    other_host.remove();
  }
}

it.each([
  ["a chart", "preserve-WithChart.xlsx"],
  ["pivots", "preserve-ExcelPivotTableSample.xlsx"],
])("makes no JavaScript object for a cell of a file with %s", async (_what, name) => {
  const bytes = new Uint8Array(await fixture(name));
  const { snapshot, cells } = (
    await sheetwriteWorkbookBackend.readCheckedFile(new Blob([bytes]))
  )();

  try {
    const counts = cells?.cells.cellCounts() ?? [];
    expect(Math.max(...counts)).toBeGreaterThan(0);
    expect(snapshot.sheets.flatMap((entry) => entry.cells.flatMap((block) => block.cells))).toEqual(
      [],
    );
  } finally {
    cells?.cells.dispose();
  }
});

it("opens a file whose snapshot would be a longer text than the file may be", async () => {
  // A cell in the last column gives the sheet 16,384 columns, each an object of the snapshot.
  const row = '<sheetData><row r="1"><c r="XFD1"><v>1</v></c></row></sheetData>';
  const bytes = new Uint8Array(rawXlsx({ sheets: [{ xml: worksheet(row) }] }));
  const max = 100_000;
  const options = { resourceLimits: { maxTotalUncompressedBytes: max } };

  const check = await sheetwriteWorkbookBackend.readCheckedFile(new Blob([bytes]), options);
  const { snapshot, cells } = check();
  cells?.cells.dispose();
  expect(JSON.stringify(snapshot).length).toBeGreaterThan(max);
});

it("keeps a chart it can't draw until a cell changes, also after the document was saved", async () => {
  const chart = "xl/charts/chart1.xml";
  const with_3d_chart = editParts(await fixture("preserve-WithChart.xlsx"), {
    [chart]: (xml) => xml.replaceAll("c:lineChart>", "c:line3DChart>"),
  });
  await openFile(grid, host, new File([new Uint8Array(with_3d_chart)], "chart.xlsx"));
  expect(partNames(await toXlsxWorkbook(grid))).toContain(chart);

  const saved = JSON.parse(JSON.stringify(grid.exportSnapshot()));
  const reopened = SheetwriteStore.fromSnapshot(saved);
  try {
    expect(partNames(await toXlsxWorkbook(reopened))).toContain(chart);

    // Nothing tells whether somebody has changed the cells of a snapshot without its store.
    const { warnings, onWarning: on_warning } = collectWarnings();
    expect(partNames(await toXlsxWorkbook(saved, { onWarning: on_warning }))).not.toContain(chart);
    expect(warnings.some(({ message }) => message.includes("was dropped"))).toBe(true);

    reopened.applyTransaction({
      patches: [
        {
          op: "set",
          addr: { sheet: saved.sheets[0].id, row: 0, col: 0 },
          value: { kind: "literal", value: "edited" },
        },
      ],
    });
    expect(partNames(await toXlsxWorkbook(reopened))).not.toContain(chart);
  } finally {
    reopened.dispose();
  }
});

it("makes no JavaScript object for a cell of a file with a chart", async () => {
  const bytes = new Uint8Array(await fixture("preserve-WithChart.xlsx"));
  const { snapshot, cells } = (
    await sheetwriteWorkbookBackend.readCheckedFile(new Blob([bytes]))
  )();

  try {
    const counts = cells?.cells.cellCounts() ?? [];
    expect(Math.max(...counts)).toBeGreaterThan(0);
    expect(snapshot.sheets.flatMap((entry) => entry.cells.flatMap((block) => block.cells))).toEqual(
      [],
    );
  } finally {
    cells?.cells.dispose();
  }
});

it("opens a file whose snapshot would be a longer text than the file may be", async () => {
  // A cell in the last column gives the sheet 16,384 columns, each an object of the snapshot.
  const row = '<sheetData><row r="1"><c r="XFD1"><v>1</v></c></row></sheetData>';
  const bytes = new Uint8Array(rawXlsx({ sheets: [{ xml: worksheet(row) }] }));
  const max = 100_000;
  const options = { resourceLimits: { maxTotalUncompressedBytes: max } };

  const check = await sheetwriteWorkbookBackend.readCheckedFile(new Blob([bytes]), options);
  const { snapshot, cells } = check();
  cells?.cells.dispose();
  expect(JSON.stringify(snapshot).length).toBeGreaterThan(max);
});

it("keeps a chart it can't draw until a cell changes, also after the document was saved", async () => {
  const chart = "xl/charts/chart1.xml";
  const with_3d_chart = editParts(await fixture("preserve-WithChart.xlsx"), {
    [chart]: (xml) => xml.replaceAll("c:lineChart>", "c:line3DChart>"),
  });
  await openFile(grid, host, new File([new Uint8Array(with_3d_chart)], "chart.xlsx"));
  expect(partNames(await toXlsxWorkbook(grid))).toContain(chart);

  const saved = JSON.parse(JSON.stringify(grid.exportSnapshot()));
  const reopened = SheetwriteStore.fromSnapshot(saved);
  try {
    expect(partNames(await toXlsxWorkbook(reopened))).toContain(chart);

    // Nothing tells whether somebody has changed the cells of a snapshot without its store.
    const { warnings, onWarning: on_warning } = collectWarnings();
    expect(partNames(await toXlsxWorkbook(saved, { onWarning: on_warning }))).not.toContain(chart);
    expect(warnings.some(({ message }) => message.includes("was dropped"))).toBe(true);

    reopened.applyTransaction({
      patches: [
        {
          op: "set",
          addr: { sheet: saved.sheets[0].id, row: 0, col: 0 },
          value: { kind: "literal", value: "edited" },
        },
      ],
    });
    expect(partNames(await toXlsxWorkbook(reopened))).not.toContain(chart);
  } finally {
    reopened.dispose();
  }
});
