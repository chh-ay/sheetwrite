import { beforeAll, describe, expect, it } from "bun:test";

import {
  type Alignment,
  type Style,
  type ColumnCellStyle,
  initSheetwrite,
  parseCellEntry,
  SheetwriteStore,
  toXlsxWorkbook,
  type WorkbookSnapshot,
} from "@sheetwrite/core";
import { formatCode } from "@sheetwrite/core/codec";

import { xlsxAddon } from "../src/index.js";
import { sheetwriteWorkbookBackend as backend } from "../src/workbook.js";
import { BASE_STYLES_BODY, rawXlsx, stylesXml, worksheet } from "./raw-opc.js";
import {
  block,
  book,
  collectWarnings,
  partText,
  range,
  sheet,
  sheetAt,
  styleAt,
} from "./workbook-fixtures.js";

/**
 * A workbook without Sheetwrite's metadata sidecar, so only the native style mapping can
 * produce the imported styles. Styles: xf0 default (11pt Calibri), xf1 `$#,##0.00`, xf2
 * `0.00%` in 18pt Georgia aligned top, xf3 General aligned center. Column A mixes xf1 and
 * xf2; column B uses xf1 for two numbers and General (xf0) for a third.
 */
const native_styled_workbook = () =>
  rawXlsx({
    styles: stylesXml(
      '<numFmts count="1"><numFmt numFmtId="164" formatCode="$#,##0.00"/></numFmts><fonts count="2"><font><sz val="11"/><name val="Calibri"/></font><font><sz val="18"/><name val="Georgia"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border/></borders><cellXfs count="4"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/><xf numFmtId="164" fontId="0" fillId="0" borderId="0" applyNumberFormat="1"/><xf numFmtId="10" fontId="1" fillId="0" borderId="0" applyNumberFormat="1" applyFont="1" applyAlignment="1"><alignment vertical="top"/></xf><xf numFmtId="0" fontId="0" fillId="0" borderId="0" applyAlignment="1"><alignment vertical="center"/></xf></cellXfs>',
    ),
    sheets: [
      {
        name: "Prices",
        xml: worksheet(
          '<sheetData><row r="1"><c r="A1" s="1"><v>5</v></c><c r="B1" s="1"><v>3</v></c></row><row r="2"><c r="A2" s="2"><v>0.25</v></c><c r="B2" s="1"><v>4</v></c></row><row r="3"><c r="A3" s="3"><v>7</v></c><c r="B3"><v>9</v></c></row></sheetData>',
        ),
      },
    ],
  });

beforeAll(async () => {
  await initSheetwrite({ addons: [xlsxAddon()] });
});

describe("XLSX cell font family, vertical alignment, and number formats", () => {
  it("imports native styles per cell, keeping mixed column formats and the default font out", async () => {
    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = await backend.fromXlsxWorkbook(native_styled_workbook(), {
      onWarning: on_warning,
    });
    const prices = sheetAt(imported);

    // Column A mixes two formats: no column default, each cell keeps its own.
    expect(prices.columns[0]?.numberFormat).toBeUndefined();
    expect(styleAt(imported, 0, 0)).toEqual({ numberFormat: { code: "$#,##0.00" } });
    expect(styleAt(imported, 1, 0)).toEqual({
      numberFormat: { code: "0.00%" },
      font: { name: "Georgia", size: 18 },
      alignment: { vertical: "top" },
    });
    expect(styleAt(imported, 2, 0)).toEqual({ alignment: { vertical: "center" } });
    // Column B has no format in the file, whatever its cells have in common: as in Excel,
    // a number typed into an empty cell of it is General.
    expect(prices.columns[1]?.numberFormat).toBeUndefined();
    expect(styleAt(imported, 0, 1)).toEqual({ numberFormat: { code: "$#,##0.00" } });
    expect(styleAt(imported, 2, 1)).toBeUndefined();
    expect(warnings.filter((warning) => warning.code === "format-loss")).toEqual([]);
  });

  it("gives a cell that looks like its column no format of its own, also over a plain style", async () => {
    const column = { key: "a", header: "A", width: 80, numberFormat: "0.00" };
    const cells = [{ rowOffset: 0, colOffset: 0, value: { kind: "literal" as const, value: 5 } }];
    const file = await backend.toXlsxWorkbook({
      schemaVersion: 2,
      workbook: { activeSheet: "s", plainStyle: { alignment: { vertical: "center" } } },
      sheets: [
        {
          id: "s",
          name: "S",
          order: 0,
          rowCount: 1,
          columns: [column],
          cells: [{ startRow: 0, startCol: 0, rowCount: 1, colCount: 1, cells }],
        },
      ],
    });

    const imported = await backend.fromXlsxWorkbook(file);
    expect(sheetAt(imported).columns[0]?.numberFormat).toBe("0.00");
    expect(styleAt(imported, 0, 0)).toBeUndefined();
  });

  const THEME = [
    "background1",
    "text1",
    "background2",
    "text2",
    "accent1",
    "accent2",
    "accent3",
    "accent4",
    "accent5",
    "accent6",
    "hyperlink",
    "followedHyperlink",
  ] as const;

  it("keeps theme colors with their tint, and their look, in a workbook without a theme", async () => {
    const styles: Style[] = THEME.flatMap((theme) => [
      { font: { color: { theme } } },
      { fill: { solid: { theme, tint: -0.249977111117893 } } },
    ]);
    styles.push({ borders: { top: { style: "thin", color: { indexed: 10 } } } });
    styles.push({ font: { color: { rgb: "#4472c4", tint: 0.499984740745262 } } });
    const cells = styles.map((style, row) => ({
      rowOffset: row,
      colOffset: 0,
      value: { kind: "literal" as const, value: row },
      style,
    }));
    const source = book([
      {
        ...sheet("s", "Colors", [[0]]),
        rowCount: styles.length,
        cells: [{ startRow: 0, startCol: 0, rowCount: styles.length, colCount: 1, cells }],
      },
    ]);

    const opened = await backend.fromXlsxWorkbook(await backend.toXlsxWorkbook(source));
    const opened_again = await backend.fromXlsxWorkbook(await backend.toXlsxWorkbook(opened));

    const looks_of = (snapshot: WorkbookSnapshot) => {
      const rows = { start: 0, end: styles.length };
      const { styleIds: ids, styles: looks } = SheetwriteStore.fromSnapshot(
        snapshot,
      ).getVisibleWindow(sheetAt(snapshot).id, rows, [0]);
      return Array.from(ids, (id) => looks[id]);
    };
    for (const snapshot of [opened, opened_again]) {
      expect(styles.map((_, row) => styleAt(snapshot, row, 0))).toEqual(styles);
      expect(looks_of(snapshot)).toEqual(looks_of(source));
    }
  });

  it("keeps a font's typeface details, but not those of the workbook's own font", async () => {
    const font: Style["font"] = {
      name: "Courier New",
      family: "modern",
      characterSet: 161,
      themeFont: "body",
      condense: true,
      extend: true,
    };
    const xml = (details: string) =>
      `<font><sz val="11"/>${details}<family val="2"/><scheme val="minor"/></font>`;
    const file = rawXlsx({
      styles: stylesXml(
        `<fonts count="2">${xml('<name val="Calibri"/>')}<font><b/><sz val="11"/><name val="Calibri"/><family val="2"/><scheme val="minor"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border/></borders><cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/><xf numFmtId="0" fontId="1" fillId="0" borderId="0"/></cellXfs>`,
      ),
      sheets: [
        {
          name: "Fonts",
          xml: worksheet('<sheetData><row r="1"><c r="A1" s="1"><v>1</v></c></row></sheetData>'),
        },
      ],
    });

    const opened = await backend.fromXlsxWorkbook(file);
    expect(styleAt(opened, 0, 0)).toEqual({ font: { bold: true } });

    sheetAt(opened).cells[0]!.cells[0]!.style = { font };
    const saved_again = await backend.fromXlsxWorkbook(await backend.toXlsxWorkbook(opened));
    expect(styleAt(saved_again, 0, 0)).toEqual({ font });
  });

  // Excel takes the currency of its built-in amounts from the computer when the code is missing.
  it("writes the code of an amount, so its currency stays, and only the number of a date", async () => {
    const amounts = [5, 6, 7, 8, 41, 42, 43, 44].map((id) => formatCode({ builtIn: id })!);
    const cells = [...amounts, "m/d/yyyy"].map((code, row) => ({
      rowOffset: row,
      colOffset: 0,
      value: { kind: "literal" as const, value: 1 },
      style: { numberFormat: { code } },
    }));
    const source = book([
      {
        ...sheet("s", "Amounts", [[0]]),
        rowCount: 9,
        cells: [{ startRow: 0, startCol: 0, rowCount: 9, colCount: 1, cells }],
      },
    ]);

    const file = await backend.toXlsxWorkbook(source);

    const styles = partText(file, "xl/styles.xml");
    const written = [...styles.matchAll(/numFmtId="(\d+)" formatCode="([^"]*)"/g)];
    expect(written.map(([, , code]) => code!.replaceAll("&quot;", '"'))).toEqual(amounts);
    expect(written.every(([, id]) => Number(id) >= 164)).toBe(true);
    expect(styles).toContain('<xf numFmtId="14" ');
    const opened = await backend.fromXlsxWorkbook(file);
    expect(cells.map((_, row) => styleAt(opened, row, 0))).toEqual(cells.map(({ style }) => style));
  });

  it("keeps an unlocked cell, a hidden formula and the lesser alignment settings", async () => {
    const xf = (inner: string) =>
      `<xf numFmtId="0" fontId="0" fillId="0" borderId="0" applyAlignment="1" applyProtection="1">${inner}</xf>`;
    const formats = [
      xf(""),
      xf('<protection locked="0"/>'),
      xf('<protection hidden="1"/>'),
      xf('<alignment horizontal="distributed" justifyLastLine="1" readingOrder="2"/>'),
      xf('<alignment horizontal="left" relativeIndent="-3"/>'),
    ];
    const file = rawXlsx({
      styles: stylesXml(
        `<fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border/></borders><cellXfs count="${formats.length}">${formats.join("")}</cellXfs>`,
      ),
      sheets: [
        {
          name: "Form",
          xml: worksheet(
            '<sheetData><row r="1"><c r="A1" s="1"><v>1</v></c><c r="B1" s="2"><v>2</v></c><c r="C1" s="3"><v>3</v></c><c r="D1" s="4"><v>4</v></c></row></sheetData>',
          ),
        },
      ],
    });

    const opened = await backend.fromXlsxWorkbook(file);
    const saved_again = await backend.fromXlsxWorkbook(await backend.toXlsxWorkbook(opened));

    for (const snapshot of [opened, saved_again]) {
      expect([0, 1, 2, 3].map((col) => styleAt(snapshot, 0, col))).toEqual([
        { protection: { locked: false } },
        { protection: { formulaHidden: true } },
        {
          alignment: {
            horizontal: "distributed",
            justifyLastLine: true,
            readingOrder: "rightToLeft",
          },
        },
        { alignment: { horizontal: "left", relativeIndent: -3 } },
      ]);
    }
  });

  // The published 0.8.1 wrote the file. Its columns: Text without a format, Text with `@`, a
  // number with `0.00`, a number with one cell in `0%`, and a date.
  it("keeps the columns of a file from 0.8.1, so 007 typed into a Text column stays 007", async () => {
    const file = await Bun.file(
      new URL("../../../test/fixtures/columns-by-0.8.1.xlsx", import.meta.url),
    ).bytes();
    const imported = await backend.fromXlsxWorkbook(file);
    const saved_again = await backend.fromXlsxWorkbook(await backend.toXlsxWorkbook(imported));

    for (const snapshot of [imported, saved_again]) {
      const codes = sheetAt(snapshot).columns.map((column) => column.numberFormat);
      expect(codes).toEqual(["@", "@", "0.00", undefined, "m/d/yyyy"]);
      const typed = codes.map((code) => parseCellEntry("007", code).value);
      expect(typed.slice(0, 4)).toEqual(
        ["007", "007", 7, 7].map((value) => ({ kind: "literal", value })),
      );
    }
  });

  // The published 0.8.1 wrote this one too. The protected range and the dashboard are only in its
  // hidden sheet, whose version 1 is translated.
  it("keeps the structure and the looks of a file from 0.8.1", async () => {
    const { warnings, onWarning: on_warning } = collectWarnings();
    const file = await Bun.file(
      new URL("../../../test/fixtures/structure-by-0.8.1.xlsx", import.meta.url),
    ).bytes();

    const imported = await backend.fromXlsxWorkbook(file, { onWarning: on_warning });

    const orders = sheetAt(imported);
    const amounts = { sheet: "s", start: { row: 0, col: 1 }, end: { row: 5, col: 1 } };
    expect(warnings).toEqual([
      {
        code: "format-loss",
        message: "The format of these column headers, saved by Sheetwrite 0.8, was dropped: Code",
        sheet: "Orders",
      },
    ]);
    expect(imported.workbook.plainStyle).toEqual({ alignment: { vertical: "center" } });
    expect(orders.columns.map(({ key, numberFormat: code }) => [key, code])).toEqual([
      ["code", "@"],
      ["amount", "0.00"],
      ["site", undefined],
      ["region", "@"],
      ["units", undefined],
    ]);
    expect(parseCellEntry("007", orders.columns[0]!.numberFormat).value).toEqual({
      kind: "literal",
      value: "007",
    });
    expect(imported.sheets[1]).toMatchObject({
      name: "Overview",
      kind: "dashboard",
      dashboard: { items: [{ kind: "slicer", title: "Regions", selected: ["North"] }] },
    });
    expect(JSON.stringify(orders.tables?.[0]?.autoFilter)).toContain(
      '{"fill":{"solid":"#FFCC00"}}',
    );
    expect(orders.protectedRanges).toEqual([{ id: "sums", ranges: [amounts] }]);
    expect(orders.hyperlinks).toMatchObject([
      { target: { kind: "external", url: "https://example.com/" } },
    ]);
    expect(orders.conditionalFormats).toMatchObject([
      { range: amounts, style: { font: { bold: true } } },
    ]);
    expect(styleAt(imported, 1, 1)).toEqual({
      numberFormat: { code: "0.00" },
      font: { bold: true },
      fill: { solid: "#ffcc00" },
      alignment: { vertical: "center" },
    });
  });

  it("exports font family, vertical alignment, and per-cell number formats natively", async () => {
    const imported = await backend.fromXlsxWorkbook(native_styled_workbook());
    const styles = partText(await backend.toXlsxWorkbook(imported), "xl/styles.xml");
    for (const fragment of [
      '<name val="Georgia"/>',
      '<sz val="18"/>',
      'vertical="top"',
      'vertical="center"',
      'formatCode="$#,##0.00"',
      'numFmtId="10"',
    ]) {
      expect(styles).toContain(fragment);
    }
    // Normal is the workbook's plain style, whose text is at the bottom.
    const normal_style = styles.match(/<cellStyleXfs\b[^>]*>([\s\S]*?)<\/cellStyleXfs>/)?.[1];
    expect(normal_style).not.toContain("<alignment");
  });

  it.each([
    ["absent alignment", "", undefined],
    ["absent vertical", '<alignment horizontal="right"/>', undefined],
    ["bottom", '<alignment vertical="bottom"/>', undefined, "bottom"],
    ["center", '<alignment vertical="center"/>', "center"],
    ["top", '<alignment vertical="top"/>', "top"],
  ] as [string, string, Alignment["vertical"], Alignment["vertical"]?][])(
    "reads native %s of the first format as the workbook's plain style, and of a differential one",
    async (_name, alignment, vertical, changed_vertical = vertical) => {
      const imported = await backend.fromXlsxWorkbook(
        rawXlsx({
          styles: stylesXml(
            BASE_STYLES_BODY.replace(
              '<xf numFmtId="0" fontId="0" fillId="0" borderId="0"/>',
              `<xf numFmtId="0" fontId="0" fillId="0" borderId="0">${alignment}</xf>`,
            ) + `<dxfs count="1"><dxf><font><b/></font>${alignment}</dxf></dxfs>`,
          ),
          sheets: [
            {
              xml: worksheet(
                '<cols><col min="2" max="2" style="0"/></cols><sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><v>2</v></c></row></sheetData><conditionalFormatting sqref="A1"><cfRule type="expression" priority="1" dxfId="0"><formula>A1&gt;0</formula></cfRule></conditionalFormatting>',
              ),
            },
          ],
        }),
      );
      const imported_sheet = sheetAt(imported);
      expect(imported.workbook.plainStyle?.alignment?.vertical).toBe(vertical);
      expect([styleAt(imported, 0, 0), styleAt(imported, 0, 1)]).toEqual([undefined, undefined]);
      expect(imported_sheet.columns[1]?.cellStyle).toBeUndefined();
      expect(imported_sheet.conditionalFormats?.[0]?.style).toMatchObject({ font: { bold: true } });
      expect(imported_sheet.conditionalFormats?.[0]?.style.alignment?.vertical).toBe(
        changed_vertical,
      );
    },
  );

  it("saves each number format under the number that the file has for it", async () => {
    const local_numbers = [
      27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 50, 51, 52, 53, 54, 55, 56, 57, 58,
    ];
    const unknown_numbers = [59, 99, 163];
    const numbers = [14, 37, ...local_numbers, ...unknown_numbers];
    const formats = numbers.map(
      (number) => `<xf numFmtId="${number}" fontId="0" fillId="0" borderId="0"/>`,
    );
    const rows = numbers.map(
      (_, index) =>
        `<row r="${index + 1}"><c r="A${index + 1}" s="${index + 1}"><v>45000.75</v></c></row>`,
    );
    const file = rawXlsx({
      styles: stylesXml(
        `<fonts count="1"><font/></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border/></borders><cellXfs count="${formats.length + 1}"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/>${formats.join("")}</cellXfs>`,
      ),
      sheets: [{ xml: worksheet(`<sheetData>${rows.join("")}</sheetData>`) }],
    });
    // Read from the file's text, so that a fault which reading and writing share shows.
    const numbers_in = (bytes: Uint8Array): number[] => {
      const listed = /<cellXfs.*<\/cellXfs>/su.exec(partText(bytes, "xl/styles.xml"))?.[0] ?? "";
      const by_place = [...listed.matchAll(/<xf numFmtId="(\d+)"/gu)].map((found) =>
        Number(found[1]),
      );
      const cells = partText(bytes, "xl/worksheets/sheet1.xml").matchAll(/<c r="A\d+" s="(\d+)"/gu);
      return [...cells].map((found) => by_place[Number(found[1])] ?? -1);
    };
    expect(numbers_in(file)).toEqual(numbers);

    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = await backend.fromXlsxWorkbook(file, { onWarning: on_warning });
    expect(numbers_in(await toXlsxWorkbook(imported))).toEqual(numbers);
    expect(warnings.map(({ message }) => /number format (\d+)/u.exec(message)?.[1])).toEqual(
      unknown_numbers.map(String),
    );

    const store = SheetwriteStore.fromSnapshot(imported);
    expect(numbers_in(await toXlsxWorkbook(store))).toEqual(numbers);
    store.dispose();
  });

  // Excel leaves out `s="0"`, and writes a blank cell only to hide the format of its column.
  it("gives a cell none of its column's format, also after an edit and another save", async () => {
    const styles = stylesXml(
      '<fonts count="2"><font/><font><b/></font></fonts><fills count="3"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor rgb="FF000000"/></patternFill></fill></fills><borders count="2"><border/><border><top style="thin"/></border></borders><cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/><xf numFmtId="10" fontId="1" fillId="2" borderId="1"><alignment wrapText="1"/></xf></cellXfs>',
    );
    const xml = worksheet(
      '<cols><col min="2" max="2" style="1"/></cols><sheetData><row r="1"><c r="B1"><v>1</v></c><c r="C1" cm="1"><f t="array" ref="C1:C2">B1:B2</f><v>1</v></c></row><row r="2"><c r="B2" s="1"><v>2</v></c><c r="C2"><v>2</v></c></row><row r="3"><c r="B3"/><c r="C3" s="1"><v>3</v></c></row><row r="5"><c r="A5"><v>5</v></c></row></sheetData>',
    );
    const expect_formats = (snapshot: WorkbookSnapshot): void => {
      expect(sheetAt(snapshot).columns[1]).toMatchObject({
        numberFormat: "0.00%",
        cellStyle: {
          font: { bold: true },
          fill: { solid: "#000000" },
          alignment: { wrapText: true },
        },
      });
      const [value, formatted, blank, absent] = [0, 1, 2, 3].map((row) =>
        styleAt(snapshot, row, 1),
      );
      expect(value).toEqual({});
      // B2 has the format of its column, so it needs none of its own.
      expect(formatted).toBeUndefined();
      expect(blank).toEqual({});
      expect(absent).toBeUndefined();

      // C3 is the only formatted cell of its column, which stays without a format.
      expect(sheetAt(snapshot).columns[2]?.numberFormat).toBeUndefined();
      expect(styleAt(snapshot, 1, 2)).toBeUndefined();
      expect(styleAt(snapshot, 2, 2)).toMatchObject({ numberFormat: { code: "0.00%" } });
    };

    const imported = await backend.fromXlsxWorkbook(rawXlsx({ styles, sheets: [{ xml }] }));
    expect_formats(imported);

    const store = SheetwriteStore.fromSnapshot(imported);
    const addr = { sheet: sheetAt(imported).id, row: 0, col: 1 };
    store.applyTransaction({
      patches: [{ op: "set", addr, value: { kind: "literal", value: 9 } }],
    });
    const saved = await toXlsxWorkbook(store);
    store.dispose();

    expect_formats(await backend.fromXlsxWorkbook(saved));
  });

  it("keeps centered cells centered over bottom and top column defaults, including implicit XF0", async () => {
    const imported = await backend.fromXlsxWorkbook(
      rawXlsx({
        styles: stylesXml(
          BASE_STYLES_BODY.replace(
            '<cellXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellXfs>',
            '<cellXfs count="3"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/><xf numFmtId="0" fontId="0" fillId="0" borderId="0"><alignment vertical="center"/></xf><xf numFmtId="0" fontId="0" fillId="0" borderId="0"><alignment vertical="top"/></xf></cellXfs>',
          ),
        ),
        sheets: [
          {
            xml: worksheet(
              '<cols><col min="2" max="2" style="0"/><col min="3" max="3" style="1"/><col min="4" max="4" width="12"/><col min="5" max="5" style="2"/></cols><sheetData><row r="1"><c r="A1" s="1"><v>1</v></c><c r="B1" s="1"><v>2</v></c><c r="C1" s="1"><v>3</v></c><c r="E1" s="1"><v>4</v></c></row></sheetData>',
            ),
          },
        ],
      }),
    );
    expect(
      sheetAt(imported).columns.map((column) => column.cellStyle?.alignment?.vertical),
    ).toEqual([undefined, undefined, "center", undefined, "top"]);
    expect([0, 1, 2, 4].map((col) => styleAt(imported, 0, col)?.alignment?.vertical)).toEqual([
      "center",
      "center",
      undefined,
      "center",
    ]);
  });

  it.each([
    ["unset", undefined, undefined],
    ["bottom", "bottom", undefined],
    ["top", "top", "top"],
    ["center", "center", "center"],
  ] as const)(
    "exports %s alignment as native bytes without changing differential absence",
    async (_name, vertical_align, native_vertical) => {
      const style: ColumnCellStyle = {
        font: { bold: true },
        ...(vertical_align ? { alignment: { vertical: vertical_align } } : {}),
      };
      const cells = block([[1]]);
      const [cell] = cells.cells;
      if (cell) cell.style = style;
      const bytes = await backend.toXlsxWorkbook(
        book([
          sheet("s", "Prices", [], {
            columns: [{ key: "a", header: "A", width: 100, cellStyle: style }],
            cells: [cells],
            conditionalFormats: [
              {
                range: range("s", 0, 0),
                when: { kind: "formula", source: "=A1>0" },
                style: { font: { bold: true } },
              },
            ],
          }),
        ]),
      );
      const styles = partText(bytes, "xl/styles.xml");
      const xfs = styles
        .match(/<cellXfs\b[^>]*>([\s\S]*?)<\/cellXfs>/)?.[1]
        ?.match(/<xf\b[^>]*?(?:\/>|>[\s\S]*?<\/xf>)/g);
      const cell_style_id = Number(
        partText(bytes, "xl/worksheets/sheet1.xml").match(
          /<c\b[^>]*\br="A1"[^>]*\bs="(\d+)"/,
        )?.[1] ?? 0,
      );
      expect(xfs?.[0]).not.toContain("<alignment");
      expect(xfs?.[cell_style_id]?.match(/\bvertical="([^"]+)"/)?.[1]).toBe(native_vertical);
      expect(styles.match(/<dxfs\b[^>]*>([\s\S]*?)<\/dxfs>/)?.[1]).not.toContain("<alignment");
    },
  );

  it.each([
    // Excel 365's default, from the report.
    ["Aptos Narrow", 11, "15"],
    ["Arial", 10, "12.75"],
    // Chinese-locale Excel names its default by the local name.
    ["等线", 11, "14.25"],
  ] as const)(
    "keeps the %s %fpt workbook default font through a grid round trip",
    async (family, points, row_height) => {
      const font_xml = `<sz val="${points}"/><name val="${family}"/>`;
      const bytes = rawXlsx({
        styles: stylesXml(
          `<fonts count="2"><font><sz val="${points}"/><color theme="1"/><name val="${family}"/><family val="2"/><scheme val="minor"/></font><font><b/>${font_xml}</font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1"/></cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles>`,
        ),
        sheets: [
          {
            xml: worksheet(
              '<sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>plain</t></is></c><c r="B1" s="1" t="inlineStr"><is><t>bold</t></is></c></row></sheetData>',
            ),
          },
        ],
      });
      const default_font = { fontFamily: family, fontSize: (points * 96) / 72 };

      const imported = await backend.fromXlsxWorkbook(bytes);
      expect(imported.workbook.defaultFont).toEqual(default_font);
      expect(styleAt(imported, 0, 1)).toEqual({ font: { bold: true } });

      // The grid's store keeps the font; export writes it as font 0 and fills it in for every cell font.
      const exported = await backend.toXlsxWorkbook(
        SheetwriteStore.fromSnapshot(imported).exportSnapshot(),
      );
      const fonts = partText(exported, "xl/styles.xml").match(/<font>[\s\S]*?<\/font>/g);
      expect(fonts).toEqual([`<font>${font_xml}</font>`, `<font><b/>${font_xml}</font>`]);
      expect(partText(exported, "xl/worksheets/sheet1.xml")).toContain(
        `<sheetFormatPr defaultRowHeight="${row_height}"/>`,
      );
      expect((await backend.fromXlsxWorkbook(exported)).workbook.defaultFont).toEqual(default_font);
    },
  );

  // Format Cells › Alignment in SpreadsheetML (ECMA-376 Part 1, §18.8.1
  // alignment): a negative angle is written as 90 plus its size, and 255 is
  // Vertical Text.
  it("reads and writes Excel's alignment options: fill, justify, center across selection, distributed, indent, shrink to fit and rotation", async () => {
    const alignments: readonly (readonly [xml: string, alignment: Alignment])[] = [
      ['horizontal="fill"', { horizontal: "fill" }],
      ['horizontal="justify" vertical="justify"', { horizontal: "justify", vertical: "justify" }],
      ['horizontal="centerContinuous"', { horizontal: "centerAcrossSelection" }],
      [
        'horizontal="distributed" vertical="distributed" indent="2"',
        { horizontal: "distributed", vertical: "distributed", indent: 2 },
      ],
      ['shrinkToFit="1"', { shrinkToFit: true }],
      ['textRotation="45"', { rotation: { degrees: 45 } }],
      ['textRotation="135"', { rotation: { degrees: -45 } }],
      ['textRotation="255"', { rotation: { stacked: true } }],
    ];
    const xfs = alignments
      .map(
        ([xml]) =>
          `<xf numFmtId="0" fontId="0" fillId="0" borderId="0" applyAlignment="1"><alignment ${xml}/></xf>`,
      )
      .join("");
    const rows = alignments
      .map((_, row) => `<row r="${row + 1}"><c r="A${row + 1}" s="${row + 1}"><v>1</v></c></row>`)
      .join("");
    const imported = await backend.fromXlsxWorkbook(
      rawXlsx({
        styles: stylesXml(
          BASE_STYLES_BODY.replace(
            '<cellXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellXfs>',
            `<cellXfs count="${alignments.length + 1}"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/>${xfs}</cellXfs>`,
          ),
        ),
        sheets: [{ xml: worksheet(`<sheetData>${rows}</sheetData>`) }],
      }),
    );
    const expected = alignments.map(([, alignment]): Style => ({ alignment }));
    const styles = (snapshot: typeof imported) =>
      alignments.map((_, row) => styleAt(snapshot, row, 0));
    expect(styles(imported)).toEqual(expected);

    const exported = await backend.toXlsxWorkbook(imported);
    const styles_xml = partText(exported, "xl/styles.xml");
    for (const [xml] of alignments) {
      for (const attribute of xml.split(" ")) expect(styles_xml).toContain(attribute);
    }
    expect(styles(await backend.fromXlsxWorkbook(exported))).toEqual(expected);
  });
});
