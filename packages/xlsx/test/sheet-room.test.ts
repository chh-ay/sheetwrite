import { describe, expect, it } from "bun:test";

import type { XlsxWorkbookWarning } from "@sheetwrite/core";

import { sheetwriteWorkbookBackend as backend } from "../src/workbook.js";
import { BASE_STYLES_BODY, rawXlsx, stylesXml, worksheet } from "./raw-opc.js";
import { sheetAt } from "./workbook-fixtures.js";

const LAST_ROW = 1_048_576;
const LAST_COLUMN = 16_384;
/** As many columns as a sheet with all of Excel's rows can have. */
const COLUMNS_BESIDE_ALL_ROWS = 4_095;

const CELLS =
  '<row r="1"><c r="A1"><v>1</v></c><c r="B1"><v>2</v></c></row><row r="2"><c r="A2"><v>3</v></c></row>';
const ALL_COLUMNS = '<cols><col min="1" max="16384" width="11.5" customWidth="1"/></cols>';

async function opened(body: string) {
  const warnings: XlsxWorkbookWarning[] = [];
  const snapshot = await backend.fromXlsxWorkbook(
    rawXlsx({ styles: stylesXml(BASE_STYLES_BODY), sheets: [{ xml: worksheet(body) }] }),
    { onWarning: (warning) => warnings.push(warning) },
  );
  const sheet = sheetAt(snapshot);
  return {
    snapshot,
    sheet,
    size: [sheet.rowCount, sheet.columns.length],
    codes: warnings.map(({ code }) => code),
  };
}

const rule = (areas: string) =>
  `<conditionalFormatting sqref="${areas}"><cfRule type="expression" priority="1"><formula>A1&gt;1</formula></cfRule></conditionalFormatting>`;

describe("a sheet whose last row or column has no content", () => {
  // As LibreOffice 26.8 saves a workbook from Excel after a row and a column were deleted.
  it("opens after LibreOffice names both for their usual size", async () => {
    const { snapshot, sheet, size, codes } = await opened(
      `<dimension ref="A1:B1048576"/><cols><col collapsed="false" customWidth="true" hidden="false" outlineLevel="0" max="16384" min="16384" style="0" width="10.16"/></cols><sheetData>${CELLS}<row r="1048576" customFormat="false" ht="12.8" hidden="false" customHeight="false" outlineLevel="0" collapsed="false"></row></sheetData>`,
    );
    expect(size).toEqual([2, LAST_COLUMN]);
    expect(sheet.columns.at(-1)?.width).not.toBe(sheet.columns[0]?.width);
    expect(codes).toEqual([]);

    const again = await backend.fromXlsxWorkbook(await backend.toXlsxWorkbook(snapshot));
    expect(sheetAt(again).rowCount).toBe(2);
  });

  it("keeps a last row that has a height of its own", async () => {
    const { sheet, size, codes } = await opened(
      `<sheetData>${CELLS}<row r="1048576" ht="30" customHeight="1"/></sheetData>`,
    );
    expect(size).toEqual([LAST_ROW, 2]);
    expect(sheet.rowMeta).toEqual([[LAST_ROW - 1, { height: 40 }]]);
    expect(codes).toEqual([]);
  });

  it("doesn't believe a size that no sheet can have", async () => {
    const { size, codes } = await opened(
      `<dimension ref="A1:XFD1048576"/><sheetData>${CELLS}</sheetData>`,
    );
    expect(size).toEqual([2, 2]);
    expect(codes).toEqual([]);
  });
});

describe("a sheet with settings for more than it has room for", () => {
  it("leaves the settings of far empty lines out and says so", async () => {
    const { sheet, size, codes } = await opened(
      `${ALL_COLUMNS}<sheetData>${CELLS}<row r="3" hidden="1"/><row r="1048576" hidden="1"/></sheetData>`,
    );
    expect(size).toEqual([262_143, LAST_COLUMN]);
    expect(sheet.rowMeta).toEqual([[2, { hidden: true }]]);
    expect(codes).toEqual(["unsupported-feature"]);
  });

  it("keeps a rule on a whole column beside sizes for all columns", async () => {
    const { sheet, size, codes } = await opened(
      `${ALL_COLUMNS}<sheetData>${CELLS}</sheetData>${rule("A1:A1048576")}`,
    );
    expect(size).toEqual([LAST_ROW, COLUMNS_BESIDE_ALL_ROWS]);
    expect(sheet.conditionalFormats?.map(({ range }) => range.end)).toEqual([
      { row: LAST_ROW - 1, col: 0 },
    ]);
    expect(codes).toEqual(["unsupported-feature"]);
  });

  it("cuts a rule on all cells, and leaves out an area that starts past the room", async () => {
    const { sheet, size, codes } = await opened(
      `<sheetData>${CELLS}</sheetData>${rule("A1:XFD1048576 XFD1:XFD9 B1:B5")}`,
    );
    expect(size).toEqual([LAST_ROW, COLUMNS_BESIDE_ALL_ROWS]);
    const [only] = sheet.conditionalFormats ?? [];
    expect(only?.range.end).toEqual({ row: LAST_ROW - 1, col: COLUMNS_BESIDE_ALL_ROWS - 1 });
    expect(only?.ranges?.map(({ end }) => end)).toEqual([{ row: 4, col: 1 }]);
    expect(codes).toEqual(["unsupported-feature"]);
  });

  it("refuses a sheet whose content alone needs too much room", async () => {
    const far = `<sheetData><row r="1"><c r="XFD1"><v>1</v></c></row><row r="1048576"><c r="A1048576"><v>1</v></c></row></sheetData>`;
    await expect(opened(far)).rejects.toMatchObject({
      context: { resource: "maxRowsPerSheet", limit: 262_143 },
    });
  });
});
