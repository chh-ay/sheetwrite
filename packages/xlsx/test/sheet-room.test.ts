import { describe, expect, it } from "bun:test";

import type { SheetSnapshot, XlsxWorkbookWarning } from "@sheetwrite/core";
import { strFromU8, strToU8, unzipSync, zipSync } from "fflate";

import { createCodecContext } from "../src/resources.js";
import { SheetRooms } from "../src/sheet-room.js";
import { sheetwriteWorkbookBackend as backend } from "../src/workbook.js";
import {
  BASE_STYLES_BODY,
  rawXlsx,
  stylesXml,
  TRANSITIONAL_MAIN,
  TRANSITIONAL_REL,
  worksheet,
} from "./raw-opc.js";
import { book, columns, sheet as sheetOf, sheetAt } from "./workbook-fixtures.js";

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

  it("has room for a note below and beside all cells", async () => {
    const comments = `<comments xmlns="${TRANSITIONAL_MAIN}"><authors><author>A</author></authors><commentList><comment ref="D50" authorId="0"><text><t>Check</t></text></comment></commentList></comments>`;
    // With a row that says nothing for the note, and without one.
    for (const row of ['<row r="50" ht="15"/>', ""]) {
      const file = rawXlsx({
        sheets: [
          {
            xml: worksheet(`<sheetData>${CELLS}${row}</sheetData>`),
            relationships: `<Relationship Id="rId1" Type="${TRANSITIONAL_REL}/comments" Target="../comments1.xml"/>`,
          },
        ],
        extraFiles: { "xl/comments1.xml": comments },
      });
      const sheet = sheetAt(await backend.fromXlsxWorkbook(file));
      expect([sheet.rowCount, sheet.columns.length]).toEqual([50, 4]);
      expect(sheet.notes?.map(({ text }) => text)).toEqual(["Check"]);
    }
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

  it("says so when a rule goes because its first area starts past the room", async () => {
    const { sheet, codes } = await opened(
      `<sheetData>${CELLS}</sheetData>${rule("A1:A1048576")}${rule("XFD1:XFD9 B1:B5")}`,
    );
    expect(sheet.conditionalFormats).toHaveLength(1);
    expect(codes).toEqual(["unsupported-feature", "format-loss"]);
  });

  it("gives up widths for a name of a whole column", async () => {
    const warnings: XlsxWorkbookWarning[] = [];
    const file = rawXlsx({
      sheets: [{ name: "Data", xml: worksheet(`${ALL_COLUMNS}<sheetData>${CELLS}</sheetData>`) }],
      workbookExtra:
        '<definedNames><definedName name="Prices">Data!$B$1:$B$1048576</definedName></definedNames>',
    });
    const snapshot = await backend.fromXlsxWorkbook(file, {
      onWarning: (warning) => warnings.push(warning),
    });
    const sheet = sheetAt(snapshot);
    expect([sheet.rowCount, sheet.columns.length]).toEqual([LAST_ROW, COLUMNS_BESIDE_ALL_ROWS]);
    expect(snapshot.workbook.namedRanges?.[0]?.range?.end).toEqual({ row: LAST_ROW - 1, col: 1 });
    expect(warnings.map(({ code }) => code)).toEqual(["unsupported-feature"]);
  });

  it("refuses a sheet whose content alone needs too much room", async () => {
    const far = `<sheetData><row r="1"><c r="XFD1"><v>1</v></c></row><row r="1048576"><c r="A1048576"><v>1</v></c></row></sheetData>`;
    await expect(opened(far)).rejects.toMatchObject({
      context: { resource: "maxRowsPerSheet", limit: 262_143 },
    });
  });
});

describe("a file of ours that another program has given more sizes or rules", () => {
  /** `own` after another program replaced the parts of its sheet that `changes` names. */
  async function reopened(own: SheetSnapshot, changes: readonly (readonly [RegExp, string])[]) {
    const parts = unzipSync(await backend.toXlsxWorkbook(book([own])));
    const path = "xl/worksheets/sheet1.xml";
    let xml = strFromU8(parts[path] ?? new Uint8Array());
    for (const [from, to] of changes) {
      expect(xml).toMatch(from);
      xml = xml.replace(from, to);
    }
    parts[path] = strToU8(xml);
    const warnings: XlsxWorkbookWarning[] = [];
    const snapshot = await backend.fromXlsxWorkbook(zipSync(parts), {
      onWarning: (warning) => warnings.push(warning),
    });
    const sheet = sheetAt(snapshot);
    return { sheet, size: [sheet.rowCount, sheet.columns.length], warnings };
  }

  const area = (row: number, col: number, last_row: number, last_col: number) => ({
    sheet: "s",
    start: { row, col },
    end: { row: last_row, col: last_col },
  });
  const WIDTHS = [/<cols>.*<\/cols>|(?=<sheetData)/, ALL_COLUMNS] as const;
  const COLUMN_B = area(0, 1, LAST_ROW - 1, 1);
  const ROW_5 = area(4, 0, 4, LAST_COLUMN - 1);

  it("keeps sizes for as many columns as fit beside a rule on a whole column", async () => {
    const own = sheetOf("s", "Own", [["a"]], { columns: columns(LAST_COLUMN) });
    const { sheet, size } = await reopened(own, [
      [/<\/sheetData>/, `</sheetData>${rule("A1:A1048576")}`],
    ]);
    expect(size).toEqual([LAST_ROW, COLUMNS_BESIDE_ALL_ROWS]);
    expect(sheet.conditionalFormats).toHaveLength(1);
  });

  it("keeps a lock on a whole column whole beside widths for all columns", async () => {
    const own = sheetOf("s", "Own", [["a", "b"]], {
      rowCount: LAST_ROW,
      protectedRanges: [{ id: "lock", ranges: [COLUMN_B] }],
    });
    const { sheet, size, warnings } = await reopened(own, [WIDTHS]);
    expect(size).toEqual([LAST_ROW, COLUMNS_BESIDE_ALL_ROWS]);
    expect(sheet.protectedRanges).toEqual([{ id: "lock", ranges: [COLUMN_B] }]);
    expect(warnings.filter(({ lost }) => lost !== undefined)).toEqual([]);
  });

  it("keeps a lock on a whole row whole beside a height of the last row", async () => {
    const own = sheetOf("s", "Own", [["a"], [], [], [], ["b"]], {
      columns: columns(LAST_COLUMN),
      protectedRanges: [{ id: "lock", ranges: [ROW_5] }],
    });
    const { sheet, size, warnings } = await reopened(own, [
      [/<\/sheetData>/, '<row r="1048576" ht="30" customHeight="1"/></sheetData>'],
    ]);
    expect(size).toEqual([262_143, LAST_COLUMN]);
    expect(sheet.protectedRanges).toEqual([{ id: "lock", ranges: [ROW_5] }]);
    expect(sheet.rowMeta ?? []).toEqual([]);
    expect(warnings.filter(({ lost }) => lost !== undefined)).toEqual([]);
  });

  it("names a lock that no sheet has room for as lost", () => {
    const sheet = sheetOf("s", "Own", [["a", "b"], [], [], [], ["c"]], {
      rowCount: LAST_ROW,
      columns: columns(LAST_COLUMN),
      protectedRanges: [
        { id: "column", ranges: [COLUMN_B] },
        { id: "row", label: "Totals", ranges: [ROW_5] },
      ],
    });
    const warnings: XlsxWorkbookWarning[] = [];
    const rooms = new SheetRooms(
      createCodecContext("import", { onWarning: (warning) => warnings.push(warning) }),
    );
    rooms.hold(sheet, { rows: 5, columns: 2 });
    rooms.fit(sheet);

    expect(sheet.protectedRanges).toEqual([
      { id: "column", ranges: [COLUMN_B] },
      { id: "row", label: "Totals", ranges: [area(4, 0, 4, COLUMNS_BESIDE_ALL_ROWS - 1)] },
    ]);
    const [lost, ...more] = warnings.filter((warning) => warning.lost !== undefined);
    expect(lost?.lost).toContain("Totals (A5:XFD5)");
    expect(lost?.lost).not.toContain("B1:B1048576");
    expect(more).toEqual([]);
  });
});
