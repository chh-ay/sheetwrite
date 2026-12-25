import { describe, expect, it } from "bun:test";
import { readdirSync, readFileSync } from "node:fs";

import {
  type Style,
  type CellValue,
  initSheetwrite,
  type WorkbookSnapshot,
  XlsxResourceError,
  SheetwriteStore,
} from "@sheetwrite/core";
import { strToU8, unzipSync } from "fflate";

import { sheetwriteWorkbookBackend as backend } from "../src/workbook.js";
import caseMapping from "./fixtures/external-case-mapping.json" with { type: "json" };
import {
  BASE_STYLES_BODY,
  PACKAGE_REL,
  packageProblems,
  rawXlsx,
  type RawXlsxOptions,
  rawZip,
  stylesXml,
  TRANSITIONAL_MAIN,
  TRANSITIONAL_REL,
  worksheet,
} from "./raw-opc.js";
import {
  block,
  book,
  cellsOf,
  collectWarnings,
  editParts,
  fixture,
  partText,
  patchEntries,
  range,
  sheet,
  sheetAt,
  styleAt,
  sheetNamed,
  valuesOf,
  withoutSidecar,
} from "./workbook-fixtures.js";

const TEST_DIRECTORY = new URL("./", import.meta.url);
const literal = (value: string | number | null): CellValue => ({
  kind: "literal",
  value,
});
const one_sheet = (body: string, options: Omit<RawXlsxOptions, "sheets"> = {}) =>
  rawXlsx({ ...options, sheets: [{ xml: worksheet(body) }] });
const resource_limit = (resource: string) => ({
  code: "xlsx-resource-limit",
  resource,
});
const import_failure = (message: RegExp) => ({
  code: "xlsx-import-failed",
  message: expect.stringMatching(message),
});

describe("pinned external XLSX behavioral vectors", () => {
  it("ports cases 1-9: preserves typed, inline, shared, rich, phonetic, and whitespace values", async () => {
    const styles = stylesXml(
      '<fonts count="2"><font/><font><b/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border/></borders><cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/><xf numFmtId="0" fontId="1" fillId="0" borderId="0"/></cellXfs>',
    );
    const shared_strings = `<?xml version="1.0"?><sst xmlns="${TRANSITIONAL_MAIN}" count="4" uniqueCount="4"><si><r><rPr><b/></rPr><t>Bold,</t></r><r><rPr><i/></rPr><t>text</t></r></si><si><t>Hello, World!</t><rPh sb="0" eb="5"><t>phonetic</t></rPh></si><si><t>漢字</t><rPh sb="0" eb="2"><t>かんじ</t></rPh></si><si><t xml:space="preserve">Hello,\nWorld!</t></si></sst>`;
    const body =
      '<dimension ref="A1:I1"/><sheetData><row r="1">' +
      '<c r="A1" t="e"><v>#N/A</v></c><c r="B1" t="str"><v>6E1000</v></c><c r="C1" s="1"/>' +
      '<c r="D1" t="inlineStr"><is><t>Foo</t></is></c>' +
      '<c r="E1" t="inlineStr"><is><r><rPr><color rgb="FFFF0000"/></rPr><t>red</t></r><r><rPr><color rgb="FF00FF00"/></rPr><t>green</t></r></is></c>' +
      '<c r="F1" t="s"><v>0</v></c><c r="G1" t="s"><v>1</v></c><c r="H1" t="s"><v>2</v></c><c r="I1" t="s"><v>3</v></c>' +
      "</row></sheetData>";
    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = await backend.fromXlsxWorkbook(
      one_sheet(body, { styles, sharedStrings: shared_strings }),
      {
        onWarning: on_warning,
      },
    );

    // A cached #N/A is an error value, as in Excel.
    expect(valuesOf(imported)).toEqual([
      { kind: "error", error: "#N/A" },
      ...[
        "6E1000",
        null,
        "Foo",
        "redgreen",
        "Bold,text",
        "Hello, World!",
        "漢字",
        "Hello,\nWorld!",
      ].map(literal),
    ]);
    expect(sheetAt(imported).cells[0]?.cells[2]?.style).toEqual({ font: { bold: true } });
    expect(warnings).toEqual([
      expect.objectContaining({
        code: "rich-text",
        part: "xl/sharedStrings.xml",
      }),
      expect.objectContaining({ code: "rich-text" }),
      expect.objectContaining({ code: "rich-text", sheet: "Raw1", cell: "E1" }),
    ]);
  });

  it("ports case 15: reads an array formula as a spill and a data table as its saved values, with exact warnings", async () => {
    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = await backend.fromXlsxWorkbook(
      one_sheet(
        '<sheetData><row r="1"><c r="A1"><f t="array" ref="A1:B1">A2</f></c><c r="B1"><f t="dataTable" ref="B1:B2">B2</f></c></row></sheetData>',
      ),
      { onWarning: on_warning },
    );
    expect(valuesOf(imported)).toEqual([{ kind: "formula", src: "=A2" }]);
    expect(warnings).toEqual([
      expect.objectContaining({ code: "unsupported-feature", cell: "A1" }),
      expect.objectContaining({ code: "unsupported-feature", cell: "B1" }),
    ]);
  });

  it("ports cases 16-17: maps false font flags and Excel's four underlines, and writes them back", async () => {
    const fonts = [
      '<b val="0"/><i/><strike/><u val="none"/>',
      "<u/>",
      '<u val="double"/>',
      '<u val="false"/>',
      '<u val="singleAccounting"/>',
      '<u val="doubleAccounting"/>',
    ];
    // Font 0 is the Normal style's, which every column takes, so the vectors start at font 1.
    const styles = stylesXml(
      `<fonts count="${fonts.length + 1}"><font/>${fonts.map((font) => `<font>${font}</font>`).join("")}</fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border/></borders><cellXfs count="${fonts.length + 1}"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/>${fonts.map((_, index) => `<xf numFmtId="0" fontId="${index + 1}" fillId="0" borderId="0"/>`).join("")}</cellXfs>`,
    );
    const cells = fonts.map(
      (_, index) =>
        `<c r="${String.fromCharCode(65 + index)}1" s="${index + 1}"><v>${index}</v></c>`,
    );
    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = await backend.fromXlsxWorkbook(
      one_sheet(`<sheetData><row r="1">${cells.join("")}</row></sheetData>`, { styles }),
      { onWarning: on_warning },
    );
    const expected: (Style | undefined)[] = [
      { font: { italic: true, strikethrough: true } },
      { font: { underline: "single" } },
      { font: { underline: "double" } },
      undefined,
      { font: { underline: "singleAccounting" } },
      { font: { underline: "doubleAccounting" } },
    ];
    expect(cellsOf(imported).map((cell) => cell.style)).toEqual(expected);
    expect(warnings).toEqual([]);
    const written = await backend.toXlsxWorkbook(imported);
    expect(partText(written, "xl/styles.xml")).toContain('<u val="doubleAccounting"/>');
    const reread = await backend.fromXlsxWorkbook(withoutSidecar(written));
    expect(cellsOf(reread).map((cell) => cell.style)).toEqual(expected);
  });

  it("ports cases 19-20: maps four and diagonal borders and pattern and gradient fills, and writes them back", async () => {
    const stop = (position: number, rgb: string) =>
      `<stop position="${position}"><color rgb="FF${rgb}"/></stop>`;
    const fills = [
      '<patternFill patternType="none"/>',
      '<patternFill patternType="gray125"/>',
      '<patternFill patternType="gray125"/>',
      '<patternFill patternType="darkVertical"><fgColor rgb="FFFF0000"/></patternFill>',
      `<gradientFill type="linear" degree="90">${stop(0, "FF0000")}${stop(1, "FFFFFF")}</gradientFill>`,
      `<gradientFill type="path" left="0.5" right="0.5" top="0.5" bottom="0.5">${stop(0, "FFFFFF")}${stop(1, "4472C4")}</gradientFill>`,
      '<patternFill patternType="lightGrid"><fgColor indexed="64"/><bgColor rgb="FFFFFF00"/></patternFill>',
    ];
    const xfs = [
      [2, 0],
      [3, 0],
      [4, 0],
      [0, 1],
      [5, 0],
      [6, 0],
    ];
    // Style 0 is the Normal style's, which every column takes, so the vectors start at style 1.
    const styles = stylesXml(
      `<fonts count="1"><font/></fonts><fills count="${fills.length}">${fills.map((fill) => `<fill>${fill}</fill>`).join("")}</fills><borders count="2"><border/><border diagonalUp="1" diagonalDown="1"><left style="thin"><color rgb="FFFF0000"/></left><right style="thin"><color rgb="FFFF0000"/></right><top style="thin"><color rgb="FFFF0000"/></top><bottom style="thin"><color rgb="FFFF0000"/></bottom><diagonal style="thin"><color rgb="FF000000"/></diagonal></border></borders><cellXfs count="${xfs.length + 1}"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/>${xfs.map(([fill, border]) => `<xf numFmtId="0" fontId="0" fillId="${fill}" borderId="${border}"/>`).join("")}</cellXfs>`,
    );
    const cells = xfs.map(
      (_, index) =>
        `<c r="${String.fromCharCode(65 + index)}1" s="${index + 1}"><v>${index}</v></c>`,
    );
    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = await backend.fromXlsxWorkbook(
      one_sheet(`<sheetData><row r="1">${cells.join("")}</row></sheetData>`, { styles }),
      { onWarning: on_warning },
    );
    const red_thin = { style: "thin", color: "#ff0000" } as const;
    const middle = { left: 0.5, right: 0.5, top: 0.5, bottom: 0.5 };
    const expected: Style[] = [
      { fill: { pattern: { style: "gray125" } } },
      { fill: { pattern: { style: "darkVertical", lineColor: "#ff0000" } } },
      {
        fill: {
          gradient: {
            shape: { angle: 90 },
            stops: [
              { position: 0, color: "#ff0000" },
              { position: 1, color: "#ffffff" },
            ],
          },
        },
      },
      {
        borders: {
          top: red_thin,
          right: red_thin,
          bottom: red_thin,
          left: red_thin,
          diagonal: { line: { style: "thin", color: "#000000" }, up: true, down: true },
        },
      },
      {
        fill: {
          gradient: {
            shape: { from: middle },
            stops: [
              { position: 0, color: "#ffffff" },
              { position: 1, color: "#4472c4" },
            ],
          },
        },
      },
      { fill: { pattern: { style: "lightGrid", backgroundColor: "#ffff00" } } },
    ];
    expect(cellsOf(imported).map((cell) => cell.style)).toEqual(expected);
    expect(warnings).toEqual([]);
    const reread = await backend.fromXlsxWorkbook(
      withoutSidecar(await backend.toXlsxWorkbook(imported)),
    );
    expect(cellsOf(reread).map((cell) => cell.style)).toEqual(expected);
  });

  it("ports cases 21-22: preserves custom formats", async () => {
    const vectors = [
      "DD/MM/YY",
      "H:MM:SS;@",
      'm"M"d"D";@',
      "[h]:mm:ss",
      "[ss]",
      "[s].000",
      "#,##0\\ [$₽-46D]",
      '"Y: "0.00"m";"Y: "-0.00"m";"Y: <num>m";@',
      "[Red][<=100]0.00",
    ] as const;
    const escaped = (format: string) =>
      format.replaceAll("&", "&amp;").replaceAll('"', "&quot;").replaceAll("<", "&lt;");
    const num_fmts = vectors.map(
      (format, index) => `<numFmt numFmtId="${164 + index}" formatCode="${escaped(format)}"/>`,
    );
    const xfs = vectors.map(
      (_, index) =>
        `<xf numFmtId="${164 + index}" fontId="0" fillId="0" borderId="0" applyNumberFormat="1"/>`,
    );
    const styles = stylesXml(
      `<numFmts count="${vectors.length}">${num_fmts.join("")}</numFmts>` +
        BASE_STYLES_BODY.replace(
          /<cellXfs[\s\S]*<\/cellXfs>/,
          `<cellXfs count="${vectors.length}">${xfs.join("")}</cellXfs>`,
        ),
    );
    const cells = vectors.map(
      (_, index) => `<c r="${String.fromCharCode(65 + index)}1" s="${index}"><v>1</v></c>`,
    );
    const imported = await backend.fromXlsxWorkbook(
      one_sheet(`<sheetData><row r="1">${cells.join("")}</row></sheetData>`, {
        styles,
      }),
    );
    expect(vectors.map((_, col) => styleAt(imported, 0, col))).toEqual(
      vectors.map((code) => ({ numberFormat: { code } })),
    );
  });

  it("ports cases 23-25 and 45: preserves dimensions and outlines, and gives a cell without a format none of its row's or column's, as Excel does", async () => {
    const styles = stylesXml(
      '<fonts count="3"><font/><font><b/></font><font><i/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border/></borders><cellXfs count="3"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/><xf numFmtId="0" fontId="1" fillId="0" borderId="0"/><xf numFmtId="0" fontId="2" fillId="0" borderId="0"/></cellXfs>',
    );
    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = await backend.fromXlsxWorkbook(
      one_sheet(
        '<dimension ref="A1:B3"/><cols><col min="1" max="2" width="12" customWidth="1" bestFit="1" hidden="1" outlineLevel="1" collapsed="1" style="1"/></cols><sheetData><row r="1" ht="24" customHeight="1" hidden="1" outlineLevel="1"><c r="A1"><v>1</v></c></row><row r="2" s="2" customFormat="1" outlineLevel="1" collapsed="1"><c r="A2"><v>2</v></c></row><row r="3" s="2"><c r="A3"><v>3</v></c></row></sheetData>',
        { styles },
      ),
      { onWarning: on_warning },
    );
    const bold = { font: { bold: true } };
    const imported_sheet = sheetAt(imported);
    expect(
      imported_sheet.columns.map(({ width, visible, cellStyle: cell_style }) => ({
        width,
        visible,
        cellStyle: cell_style,
      })),
    ).toEqual([
      { width: 84, visible: false, cellStyle: bold },
      { width: 84, visible: false, cellStyle: bold },
    ]);
    expect(imported_sheet.rowMeta).toEqual([[0, { height: 32, hidden: true }]]);
    expect(imported_sheet.rowGroups).toEqual([{ start: 0, end: 1, collapsed: true }]);
    expect(imported_sheet.cells[0]?.cells.map((cell) => cell.style)).toEqual([{}, {}, {}]);
    expect(warnings).toEqual([expect.objectContaining({ code: "unsupported-feature" })]);
  });

  it("ports case 26: reads the first window's view with its split, right-to-left and zoom, and frozen panes past the data, and writes them back", async () => {
    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = await backend.fromXlsxWorkbook(
      rawXlsx({
        sheets: [
          {
            name: "Split",
            xml: worksheet(
              '<sheetViews><sheetView workbookViewId="0" rightToLeft="1" zoomScale="125" zoomScaleNormal="125"><pane xSplit="2415" ySplit="1500" topLeftCell="D6" activePane="bottomRight"/></sheetView><sheetView workbookViewId="1"><pane xSplit="1" ySplit="2" state="frozen"/></sheetView></sheetViews><dimension ref="A1"/><sheetData/>',
            ),
          },
          {
            name: "Frozen",
            xml: worksheet(
              '<sheetViews><sheetView workbookViewId="0"><pane xSplit="1" ySplit="2" topLeftCell="B3" state="frozen"/></sheetView></sheetViews><dimension ref="A1"/><sheetData/>',
            ),
          },
        ],
      }),
      { onWarning: on_warning },
    );
    // Excel keeps a split's position in twentieths of a point: 2415 is 161 px.
    const views = (snapshot: WorkbookSnapshot) =>
      ["Split", "Frozen"].map((name) => {
        const entry = sheetNamed(snapshot, name);
        return {
          frozenRows: entry.frozenRows,
          frozenCols: entry.frozenCols,
          rightToLeft: entry.rightToLeft,
          zoom: entry.zoom,
          split: entry.split,
        };
      });
    const expected = [
      {
        frozenRows: undefined,
        frozenCols: undefined,
        rightToLeft: true,
        zoom: 1.25,
        split: { x: 161, y: 100, topLeftCell: { row: 5, col: 3 } },
      },
      {
        frozenRows: 2,
        frozenCols: 1,
        rightToLeft: undefined,
        zoom: undefined,
        split: undefined,
      },
    ];
    expect(views(imported)).toEqual(expected);
    expect(sheetAt(imported, 1).rowCount).toBe(2);
    expect(warnings).toEqual([]);
    const reread = await backend.fromXlsxWorkbook(
      withoutSidecar(await backend.toXlsxWorkbook(imported)),
    );
    expect(views(reread)).toEqual(expected);
  });

  it("ports case 28: writes merged cells and leaves out one that overlaps, with a warning", async () => {
    const merged = sheet(
      "s",
      "Sheet1",
      [
        ["merged", null, "alone"],
        [null, null, null],
      ],
      {
        merges: [{ r0: 0, c0: 0, r1: 1, c1: 1 }],
      },
    );
    const imported = await backend.fromXlsxWorkbook(await backend.toXlsxWorkbook(book([merged])));
    expect(sheetAt(imported).merges).toEqual([{ r0: 0, c0: 0, r1: 1, c1: 1 }]);

    const overlapping = {
      ...merged,
      merges: [...(merged.merges ?? []), { r0: 0, c0: 1, r1: 0, c1: 2 }],
    };
    const { warnings, onWarning: on_warning } = collectWarnings();
    const file = await backend.toXlsxWorkbook(book([overlapping]), { onWarning: on_warning });

    expect(sheetAt(await backend.fromXlsxWorkbook(file)).merges).toEqual(merged.merges!);
    expect(warnings).toEqual([
      {
        code: "unsupported-feature",
        message: "The merge B1:C1 overlaps an earlier one and is left out",
        sheet: "Sheet1",
      },
    ]);
  });

  it("opens a file with overlapping merges and warns about the one it leaves out", async () => {
    const { warnings, onWarning: on_warning } = collectWarnings();
    const file = rawXlsx({
      sheets: [
        {
          name: "Sheet1",
          xml: worksheet(
            '<sheetData/><mergeCells count="2"><mergeCell ref="A1:B2"/><mergeCell ref="B1:C1"/></mergeCells>',
          ),
        },
      ],
    });

    const read = await backend.fromXlsxWorkbook(file, { onWarning: on_warning });
    // What the grid's File > Open calls. A grid has an engine, which holds the cells.
    await initSheetwrite();
    const check = await backend.readCheckedFile(new Blob([new Uint8Array(file)]), {
      onWarning: on_warning,
    });
    const { snapshot: opened, cells } = check();
    cells?.cells.dispose();

    const warning = ["Sheet1", "The merge B1:C1 overlaps an earlier one and is left out"];
    expect(warnings.map(({ message, sheet: name }) => [name, message])).toEqual([warning, warning]);
    for (const workbook of [read, opened]) {
      expect(sheetAt(workbook).merges).toEqual([{ r0: 0, c0: 0, r1: 1, c1: 1 }]);
    }
  });

  it("opens a file of 0.8.1 with a merge across a table's edge, and warns that the merge is gone", async () => {
    const { warnings, onWarning: on_warning } = collectWarnings();
    const file = await fixture("sheetwrite-0.8.1-merge-on-table.xlsx");

    const read = await backend.fromXlsxWorkbook(file, { onWarning: on_warning });

    expect(sheetAt(read)).toMatchObject({ tables: [{ name: "Sales" }] });
    expect(sheetAt(read).merges ?? []).toEqual([]);
    expect(warnings.map(({ message }) => message)).toEqual([
      expect.stringContaining("is on a table and is left out"),
    ]);
    await initSheetwrite();
    SheetwriteStore.fromSnapshot(read).dispose();
  });

  it("opens a file of 0.8.1 whose headers were typed over, and names the columns by their cells", async () => {
    const { warnings, onWarning: on_warning } = collectWarnings();
    const file = await fixture("sheetwrite-0.8.1-table-headers.xlsx");
    await initSheetwrite();

    const saved = await backend.fromXlsxWorkbook(file);
    // The file keeps this formula for new rows.
    const kept = { text: "RenamedSales[[#This Row],[Units]]*2" };
    saved.sheets[0]!.tables![0]!.columns[2]!.calculatedColumnFormula = kept;
    const check = await backend.readCheckedFile(new Blob([new Uint8Array(file)]), {
      onWarning: on_warning,
    });
    const problems: string[] = [];
    const stores = [
      SheetwriteStore.fromSnapshot(saved, {
        onDataProblem: ({ message }) => problems.push(message),
      }),
      SheetwriteStore.fromSnapshot(check()),
    ];

    for (const store of stores) {
      const headers = store.exportSnapshot().sheets.map(({ id, tables }) => {
        const [header, sum, doubled] = [
          { row: 0, col: 1 },
          { row: 0, col: 4 },
          { row: 3, col: 2 },
        ].map((at) => store.getCell({ sheet: id, ...at }).resolved);
        expect([sum, doubled]).toEqual([10, 10]);
        expect(header).toBe(tables![0]!.columns[1]!.name);
        return header;
      });
      expect(headers).toEqual(["Pieces", "Units", "2024", "Item2"]);
    }
    const [column] = stores[0]!.exportSnapshot().sheets[0]!.tables![0]!.columns.slice(2);
    expect(column!.calculatedColumnFormula?.text).toBe("RenamedSales[[#This Row],[Pieces]]*2");
    for (const store of stores) store.dispose();

    const messages = [
      "The header cells of table RenamedSales did not match its columns: Units is Pieces now.",
      "The header cells of table EmptiedSales did not match its columns: Units shows its name again.",
      "The header cells of table NumberSales did not match its columns: Units is 2024 now.",
      "The header cells of table TakenSales did not match its columns: Units is Item2 now.",
    ];
    expect(problems).toEqual(messages);
    expect(warnings.map(({ message }) => message)).toEqual(messages);
  });

  // Excel's Name Manager keeps constants and formulas as names, not only cell ranges.
  // https://support.microsoft.com/en-us/office/define-and-use-names-in-formulas-4d0f13ac-53b7-422e-afd2-abd7ff379c64
  it("ports cases 30-31: imports scoped ranges, constant, dynamic and union names, and print areas and titles", async () => {
    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = await backend.fromXlsxWorkbook(
      rawXlsx({
        sheets: [
          {
            name: "Sheet1",
            xml: worksheet('<dimension ref="A1:A3"/><sheetData/>'),
          },
          {
            name: "Sheet2",
            xml: worksheet('<dimension ref="A1"/><sheetData/>'),
          },
        ],
        workbookExtra:
          '<definedNames><definedName name="GlobalRef">Sheet1!$A$1</definedName><definedName name="Sheet0Ref" localSheetId="0">Sheet1!$A$3</definedName><definedName name="Sheet1Ref" localSheetId="1">Sheet2!$A$1</definedName><definedName name="_xlnm.Print_Area" localSheetId="0">Sheet1!$A$1:$A$3</definedName><definedName name="_xlnm.Print_Titles" localSheetId="1">Sheet2!$1:$2</definedName><definedName name="GlobalValue">9.99</definedName><definedName name="Dynamic">OFFSET(Sheet1!$A$1,0,0,2,1)</definedName><definedName name="Union">Sheet1!$A$1,Sheet1!$A$3</definedName></definedNames>',
      }),
      { onWarning: on_warning },
    );
    const [sheet1, sheet2] = [sheetAt(imported, 0).id, sheetAt(imported, 1).id];
    // Name Manager lists a sheet's print area and titles as its Print_Area and Print_Titles.
    expect(imported.workbook.namedRanges).toEqual([
      { name: "GlobalRef", range: range(sheet1, 0, 0) },
      { name: "Sheet0Ref", scope: sheet1, range: range(sheet1, 2, 0) },
      { name: "Sheet1Ref", scope: sheet2, range: range(sheet2, 0, 0) },
      { name: "Print_Area", scope: sheet1, range: range(sheet1, 0, 0, 2, 0) },
      { name: "Print_Titles", scope: sheet2, formula: "=Sheet2!$1:$2" },
      { name: "GlobalValue", formula: "=9.99" },
      { name: "Dynamic", formula: "=OFFSET(Sheet1!$A$1,0,0,2,1)" },
      { name: "Union", formula: "=Sheet1!$A$1,Sheet1!$A$3" },
    ]);
    expect(warnings).toEqual([]);
    // Excel writes a union name without parentheses, and so does the export; print
    // areas and titles go back as Excel's `_xlnm.` names.
    const written = await backend.toXlsxWorkbook(imported);
    const workbook = partText(written, "xl/workbook.xml");
    expect(workbook).toContain('<definedName name="Union">Sheet1!$A$1,Sheet1!$A$3</definedName>');
    expect(workbook).toContain('<definedName name="_xlnm.Print_Area" localSheetId="0">');
    expect(workbook).toContain('<definedName name="_xlnm.Print_Titles" localSheetId="1">');
    const reread = await backend.fromXlsxWorkbook(withoutSidecar(written));
    expect(reread.workbook.namedRanges).toEqual(imported.workbook.namedRanges);
  });

  it("ports cases 32 and 34: maps inline and multi-range lists and warns on validation-policy loss", async () => {
    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = await backend.fromXlsxWorkbook(
      one_sheet(
        '<dimension ref="A1:C2"/><sheetData/><dataValidations count="3"><dataValidation type="list" allowBlank="1" showInputMessage="1" showErrorMessage="1" errorStyle="stop" prompt="Pick a duck" error="Bad duck" sqref="A1"><formula1>"Ducks"</formula1></dataValidation><dataValidation type="list" allowBlank="0" sqref="B1 B2"><formula1>"A,B"</formula1></dataValidation><dataValidation type="custom" showErrorMessage="1" sqref="C1:C2"><formula1>ISNUMBER(C1)</formula1></dataValidation></dataValidations>',
      ),
      { onWarning: on_warning },
    );
    const at = (row: number, col: number) =>
      expect.objectContaining({ start: { row, col }, end: { row, col } });
    expect(sheetAt(imported).validationRules).toEqual([
      expect.objectContaining({
        range: at(0, 0),
        condition: { kind: "list", values: ["Ducks"] },
        policy: "reject",
        allowBlank: true,
        helpText: "Bad duck",
        inputMessage: "Pick a duck",
      }),
      expect.objectContaining({
        range: at(0, 1),
        condition: { kind: "list", values: ["A", "B"] },
      }),
      expect.objectContaining({
        range: at(1, 1),
        condition: { kind: "list", values: ["A", "B"] },
      }),
      expect.objectContaining({
        range: expect.objectContaining({
          start: { row: 0, col: 2 },
          end: { row: 1, col: 2 },
        }),
        condition: { kind: "custom", formula: "=ISNUMBER(C1)" },
      }),
    ]);
    // Every rule maps, custom ones too, and the input and error messages both stay.
    expect(warnings).toEqual([]);
  });

  // Excel does not keep `<dimension>` in sync with its data validations: a
  // rule below the last row with data lies outside the saved dimension.
  const validation_below_dimension = (sqref: string) =>
    one_sheet(
      `<dimension ref="A1:Z1"/><sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData><dataValidations count="1"><dataValidation type="whole" operator="greaterThan" sqref="${sqref}"><formula1>0</formula1></dataValidation></dataValidations>`,
    );

  it("keeps a validation below the saved dimension, growing the sheet to hold it", async () => {
    const sheet = sheetAt(await backend.fromXlsxWorkbook(validation_below_dimension("A2:A30")));
    expect(sheet.validationRules).toEqual([
      expect.objectContaining({
        range: expect.objectContaining({ start: { row: 1, col: 0 }, end: { row: 29, col: 0 } }),
      }),
    ]);
    expect(sheet.rowCount).toBeGreaterThanOrEqual(30);
  });

  it("clamps a validation that runs past the sheet limits to the last row", async () => {
    const sheet = sheetAt(
      await backend.fromXlsxWorkbook(validation_below_dimension("A2:A1048576"), {
        resourceLimits: { maxRowsPerSheet: 100 },
      }),
    );
    expect(sheet.validationRules).toEqual([
      expect.objectContaining({
        range: expect.objectContaining({ start: { row: 1, col: 0 }, end: { row: 99, col: 0 } }),
      }),
    ]);
    expect(sheet.rowCount).toBe(100);
  });

  it("ports cases 36-37: imports multi-author comments with exact whitespace and newlines", async () => {
    const { warnings, onWarning: on_warning } = collectWarnings();
    const comments = `<?xml version="1.0"?><comments xmlns="${TRANSITIONAL_MAIN}"><authors><author>Cuke</author><author>Not Cuke</author></authors><commentList><comment ref="A1" authorId="0"><text><r><rPr><b/></rPr><t xml:space="preserve"> Cuke:\nFirst Comment </t></r></text></comment><comment ref="D1" authorId="0"><text><t xml:space="preserve">trailing </t></text></comment><comment ref="A2" authorId="1"><text><t xml:space="preserve"> both \n spaced </t></text></comment></commentList></comments>`;
    const imported = await backend.fromXlsxWorkbook(
      rawXlsx({
        sheets: [
          {
            xml: worksheet('<dimension ref="A1:D2"/><sheetData/>'),
            relationships: `<Relationship Id="rId1" Type="${TRANSITIONAL_REL}/comments" Target="../comments1.xml"/>`,
          },
        ],
        extraOverrides: [
          '<Override PartName="/xl/comments1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml"/>',
        ],
        extraFiles: { "xl/comments1.xml": comments },
      }),
      { onWarning: on_warning },
    );
    const id = sheetAt(imported).id;
    expect(sheetAt(imported).notes).toEqual([
      { addr: { sheet: id, row: 0, col: 0 }, text: " Cuke:\nFirst Comment " },
      { addr: { sheet: id, row: 0, col: 3 }, text: "trailing " },
      { addr: { sheet: id, row: 1, col: 0 }, text: " both \n spaced " },
    ]);
    expect(warnings).toEqual([expect.objectContaining({ code: "rich-text", cell: "A1" })]);
  });

  it("ports case 39: never fetches external targets and resolves internal parent targets within OPC root", async () => {
    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = await backend.fromXlsxWorkbook(
      rawXlsx({
        sheets: [
          {
            xml: worksheet(
              '<sheetData/><hyperlinks><hyperlink ref="A1" r:id="rIdExternal"/></hyperlinks>',
            ),
            relationships: `<Relationship Id="rIdExternal" Type="${TRANSITIONAL_REL}/hyperlink" Target="https://invalid.example/never-fetch" TargetMode="External"/><Relationship Id="rIdComments" Type="${TRANSITIONAL_REL}/comments" Target="../comments1.xml"/>`,
          },
        ],
        extraOverrides: [
          '<Override PartName="/xl/comments1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml"/>',
        ],
        extraFiles: {
          "xl/comments1.xml": `<?xml version="1.0"?><comments xmlns="${TRANSITIONAL_MAIN}"><authors><author>A</author></authors><commentList><comment ref="A1" authorId="0"><text><t>resolved parent</t></text></comment></commentList></comments>`,
        },
      }),
      { onWarning: on_warning },
    );
    const imported_sheet = sheetAt(imported);
    expect(imported_sheet.notes?.[0]?.text).toBe("resolved parent");
    expect(imported_sheet.hyperlinks).toEqual([
      {
        id: "xlsx-hyperlink-1-1",
        ranges: [
          {
            sheet: imported_sheet.id,
            start: { row: 0, col: 0 },
            end: { row: 0, col: 0 },
          },
        ],
        target: {
          kind: "external",
          url: "https://invalid.example/never-fetch",
        },
      },
    ]);
    expect(warnings).toEqual([]);
  });

  it("ports cases 40-41: rejects malformed or missing XML and ignores declared unknown extensions", async () => {
    const valid = one_sheet("<sheetData/>");
    const malformed = editParts(valid, {
      "xl/worksheets/sheet1.xml": "<worksheet><sheetData>",
    });
    await expect(backend.fromXlsxWorkbook(malformed)).rejects.toMatchObject(
      import_failure(/unexpected root element in xl\/worksheets\/sheet1\.xml/),
    );
    const missing = editParts(valid, { "xl/workbook.xml": null });
    await expect(backend.fromXlsxWorkbook(missing)).rejects.toMatchObject(
      import_failure(/xl\/workbook\.xml/),
    );

    const forward = await backend.fromXlsxWorkbook(
      one_sheet(
        '<sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>kept</t></is></c></row></sheetData><extLst><ext uri="{test}"><future:payload xmlns:future="urn:example:future"><future:value>ignored</future:value></future:payload></ext></extLst>',
      ),
    );
    expect(valuesOf(forward)).toEqual([literal("kept")]);
  });

  it("ports cases 42-44: enforces per-entry, entry-count, row, and column resource boundaries", async () => {
    await expect(
      backend.fromXlsxWorkbook(rawZip({ "huge.bin": "x".repeat(32) }, 0), {
        resourceLimits: { maxEntryUncompressedBytes: 16 },
      }),
    ).rejects.toMatchObject(resource_limit("maxEntryUncompressedBytes"));

    const ten_by_ten = one_sheet('<dimension ref="A1:J10"/><sheetData/>');
    await expect(
      backend.fromXlsxWorkbook(ten_by_ten, {
        resourceLimits: { maxArchiveEntries: 4 },
      }),
    ).rejects.toMatchObject(resource_limit("maxArchiveEntries"));
    const at_boundary = sheetAt(
      await backend.fromXlsxWorkbook(ten_by_ten, {
        resourceLimits: { maxRowsPerSheet: 10, maxColumnsPerSheet: 10 },
      }),
    );
    expect([at_boundary.rowCount, at_boundary.columns.length]).toEqual([10, 10]);

    for (const [resource, body] of [
      ["maxRowsPerSheet", '<dimension ref="A1:A11"/><sheetData><row r="11"/></sheetData>'],
      ["maxColumnsPerSheet", '<cols><col min="1" max="11" style="0"/></cols><sheetData/>'],
      [
        "maxColumnsPerSheet",
        '<dimension ref="A1:K1"/><sheetData><row r="1"><c r="K1"/></row></sheetData>',
      ],
    ] as const) {
      await expect(
        backend.fromXlsxWorkbook(one_sheet(body), {
          resourceLimits: { [resource]: 10 },
        }),
      ).rejects.toMatchObject(resource_limit(resource));
    }
  });
});

describe("local deterministic and adversarial XLSX gates", () => {
  it("is insertion-order invariant with canonical ZIP entries, relationships, styles, and timestamps", async () => {
    // The same workbook, with blocks and style keys in different orders.
    const build = (reordered: boolean) => {
      const styled = block([[2]], 1, 1);
      const text = block([["x"]]);
      const [cell] = styled.cells;
      if (!cell) throw new Error("the styled block has no cell");
      cell.style = reordered
        ? { font: { italic: true }, fill: { solid: "#AABBCC" } }
        : { font: { italic: true }, fill: { solid: "#AABBCC" } };
      const cell_style = reordered
        ? { font: { color: "#112233", bold: true } }
        : { font: { color: "#112233", bold: true } };
      return book([
        sheet("s", "Sheet1", [], {
          rowCount: 2,
          columns: [
            { key: "a", header: "A", width: 80 },
            {
              key: "b",
              header: "B",
              width: 90,
              cellStyle: cell_style,
            },
          ],
          cells: reordered ? [text, styled] : [styled, text],
        }),
      ]);
    };
    const [left, right] = await Promise.all([
      backend.toXlsxWorkbook(build(false)),
      backend.toXlsxWorkbook(build(true)),
    ]);
    expect(right).toEqual(left);
    patchEntries(left, ({ view, local }) => {
      // Local header modification time 0 and date 33: the DOS epoch, 1980-01-01.
      expect([view.getUint16(local + 10, true), view.getUint16(local + 12, true)]).toEqual([0, 33]);
    });
  });

  it("rejects with the exact abort reason while reading shared strings, without warnings", async () => {
    // abort.test.ts aborts at every check of written workbooks, which hold no shared strings.
    const reason = new Error("abort during shared strings");
    let checks = 0;
    const signal = {
      get aborted() {
        checks += 1;
        return checks >= 16;
      },
      reason,
    } as AbortSignal;
    const strings = Array.from({ length: 5_000 }, (_, index) => `<si><t>${index}</t></si>`);
    const { warnings, onWarning: on_warning } = collectWarnings();
    await expect(
      backend.fromXlsxWorkbook(
        one_sheet('<sheetData><row r="1"><c r="A1" t="s"><v>0</v></c></row></sheetData>', {
          sharedStrings: `<?xml version="1.0"?><sst xmlns="${TRANSITIONAL_MAIN}" count="5000" uniqueCount="5000">${strings.join("")}</sst>`,
        }),
        { signal, onWarning: on_warning },
      ),
    ).rejects.toBe(reason);
    expect(warnings).toEqual([]);
  });

  it("rejects ZIP local/central disagreements, duplicate logical entries, and encoded traversal", async () => {
    const valid = one_sheet("<sheetData/>");
    const mismatches: [RegExp, (view: DataView, local: number) => void][] = [
      [/filename/i, (view, local) => view.setUint8(local + 30, view.getUint8(local + 30) ^ 1)],
      [/CRC/, (view, local) => view.setUint32(local + 14, 0, true)],
      [
        /sizes/i,
        (view, local) => view.setUint32(local + 22, view.getUint32(local + 22, true) + 1, true),
      ],
    ];
    for (const [message, patch] of mismatches) {
      const patched = patchEntries(valid, ({ view, local, index }) => {
        if (index === 0) patch(view, local);
      });
      await expect(backend.fromXlsxWorkbook(patched)).rejects.toMatchObject(
        import_failure(message),
      );
    }

    const exact_duplicate = patchEntries(
      rawZip({ "a.xml": "a", "b.xml": "b" }, 0),
      ({ view, central, local, index }) => {
        if (index !== 1) return;
        view.setUint8(central + 46, "a".charCodeAt(0));
        view.setUint8(local + 30, "a".charCodeAt(0));
      },
    );
    const files = unzipSync(valid);
    for (const duplicate of [
      exact_duplicate,
      rawZip({ "A.xml": "a", "a.xml": "b" }),
      rawZip({ "a.xml": "a", "%61.xml": "b" }),
      rawZip({ ...files, "XL/%77orkbook.xml": files["xl/workbook.xml"] ?? "" }),
    ]) {
      await expect(backend.fromXlsxWorkbook(duplicate)).rejects.toMatchObject(
        import_failure(/duplicate/i),
      );
    }
    await expect(
      backend.fromXlsxWorkbook(rawZip({ ...files, "xl/%2e%2e/evil.xml": strToU8("<evil/>") })),
    ).rejects.toMatchObject(import_failure(/unsafe part name/i));
  });

  it("rejects wrong roots or namespaces while tolerating extensions only under valid roots", async () => {
    const base = rawXlsx({
      styles: stylesXml(BASE_STYLES_BODY),
      sheets: [
        {
          xml: worksheet("<sheetData/>"),
          relationships: `<Relationship Id="rId1" Type="${TRANSITIONAL_REL}/comments" Target="../comments1.xml"/>`,
        },
      ],
      extraOverrides: [
        '<Override PartName="/xl/comments1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml"/>',
      ],
      extraFiles: {
        "xl/comments1.xml": `<?xml version="1.0"?><comments xmlns="${TRANSITIONAL_MAIN}"><authors/><commentList/></comments>`,
      },
    });
    for (const [part, namespace] of [
      ["xl/workbook.xml", TRANSITIONAL_MAIN],
      ["xl/worksheets/sheet1.xml", TRANSITIONAL_MAIN],
      ["xl/styles.xml", TRANSITIONAL_MAIN],
      ["xl/comments1.xml", TRANSITIONAL_MAIN],
      ["_rels/.rels", PACKAGE_REL],
    ] as const) {
      const wrong = editParts(base, {
        [part]: (xml) => xml.replace(namespace, "urn:wrong"),
      });
      await expect(backend.fromXlsxWorkbook(wrong)).rejects.toMatchObject(
        import_failure(/namespace|unexpected root element/i),
      );
    }
  });

  it("makes native external edits win over stale value, style, name, note, and view sidecar data", async () => {
    const styled = block([["x"]]);
    const [cell] = styled.cells;
    if (!cell) throw new Error("the block has no cell");
    cell.style = { font: { bold: true } };
    const source = book(
      [
        sheet("s", "Sheet1", [], {
          cells: [styled],
          frozenRows: 1,
          notes: [{ addr: { sheet: "s", row: 0, col: 0 }, text: "old note" }],
        }),
      ],
      {
        namedRanges: [
          {
            name: "OldName",
            range: {
              sheet: "s",
              start: { row: 0, col: 0 },
              end: { row: 0, col: 0 },
            },
          },
        ],
      },
    );
    const imported = await backend.fromXlsxWorkbook(
      editParts(await backend.toXlsxWorkbook(source), {
        "xl/sharedStrings.xml": (xml) => xml.replace(">x</t>", ">native</t>"),
        "xl/worksheets/sheet1.xml": (xml) =>
          xml.replace(
            '<pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/>',
            '<pane xSplit="1" topLeftCell="B1" activePane="topRight" state="frozen"/>',
          ),
        "xl/styles.xml": (xml) => xml.replace("<b/>", "<i/>"),
        "xl/workbook.xml": (xml) => xml.replace('name="OldName"', 'name="NewName"'),
        "xl/comments1.xml": (xml) => xml.replace("old note", "new note"),
        // Shown in Excel: the note's client data gains `<x:Visible/>`, here between line breaks.
        "xl/drawings/vmlDrawing1.vml": (vml) =>
          vml.replace(
            "</x:Column></x:ClientData>",
            "</x:Column>\n   <x:Visible/>\n  </x:ClientData>",
          ),
      }),
    );
    const imported_sheet = sheetAt(imported);
    expect(valuesOf(imported)).toEqual([literal("native")]);
    expect(imported_sheet.cells[0]?.cells[0]?.style).toEqual({ font: { italic: true } });
    expect(imported.workbook.namedRanges?.[0]?.name).toBe("NewName");
    expect(imported_sheet.notes?.[0]).toMatchObject({ text: "new note", visible: true });
    expect([imported_sheet.frozenRows, imported_sheet.frozenCols]).toEqual([undefined, 1]);
  });

  it("refuses a file with more bytes than maxOutputBytes", async () => {
    const source = book([sheet("s", "Sheet1", [["漢😀&<>"]])]);
    const size = (await backend.toXlsxWorkbook(source)).byteLength;
    const within = await backend.toXlsxWorkbook(source, {
      resourceLimits: { maxOutputBytes: size },
    });
    expect(within.byteLength).toBe(size);

    const limit = size - 1;
    const failure = await backend
      .toXlsxWorkbook(source, { resourceLimits: { maxOutputBytes: limit } })
      .then(
        () => undefined,
        (error: unknown) => error,
      );
    if (!(failure instanceof XlsxResourceError)) throw new Error("expected a resource error");
    expect(failure.resource).toBe("maxOutputBytes");
    expect(failure.actual).toBeGreaterThan(limit);
  });
});

describe("column formats of an imported sheet", () => {
  it("makes unformatted columns General and keeps each cell's stored type (#911)", async () => {
    const imported = await backend.fromXlsxWorkbook(
      one_sheet(
        '<sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>North</t></is></c><c r="B1"><v>5</v></c></row>' +
          '<row r="2"><c r="A2" t="inlineStr"><is><t>007</t></is></c><c r="B2" t="inlineStr"><is><t>x</t></is></c></row></sheetData>',
      ),
    );
    expect(sheetAt(imported).columns.map((column) => column.numberFormat)).toEqual([
      undefined,
      undefined,
    ]);
    expect(valuesOf(imported)).toEqual([
      literal("North"),
      literal(5),
      literal("007"),
      literal("x"),
    ]);
  });

  // Excel's Text format `@` makes everything typed into a cell text, formulas
  // too, so a column of texts doesn't get it by itself.
  // https://support.microsoft.com/en-us/office/available-number-formats-in-excel-0afe8f52-97db-41f1-b972-4b46e9f1e8d2
  it("writes a column in Excel's Text format only when it has that format", async () => {
    const orders = sheet("orders", "Orders", [["007", "008", 5]], {
      columns: [
        { key: "id", header: "A", width: 80 },
        { key: "code", header: "B", width: 80, numberFormat: "@" },
        { key: "qty", header: "C", width: 80 },
      ],
    });
    const written = await backend.toXlsxWorkbook(book([orders]));
    const cell_xfs = /<cellXfs[^>]*>([\s\S]*?)<\/cellXfs>/u.exec(
      partText(written, "xl/styles.xml"),
    )?.[1];
    const formats = [...(cell_xfs ?? "").matchAll(/<xf numFmtId="(\d+)"/gu)].map(
      (match) => match[1],
    );
    const column_format = (col: number) => {
      const style = new RegExp(`<col min="${col}"[^>]*style="(\\d+)"`, "u").exec(
        partText(written, "xl/worksheets/sheet1.xml"),
      )?.[1];
      return style === undefined ? "0" : formats[Number(style)];
    };
    expect([column_format(1), column_format(2), column_format(3)]).toEqual(["0", "49", "0"]);
    expect(packageProblems(written)).toEqual([]);

    const imported = await backend.fromXlsxWorkbook(written);
    expect(sheetAt(imported).columns.map((column) => column.numberFormat)).toEqual([
      undefined,
      "@",
      undefined,
    ]);
    expect(valuesOf(imported)).toEqual([literal("007"), literal("008"), literal(5)]);
    // Excel's view, without the metadata: the stored text stays text.
    expect(valuesOf(await backend.fromXlsxWorkbook(withoutSidecar(written)))).toEqual([
      literal("007"),
      literal("008"),
      literal(5),
    ]);
  });
});

describe("external case mapping", () => {
  // The mapping carries the upstream attribution of the ported vectors, so each
  // test it names must still run, and a case without one must say it was dropped.
  it("names only tests that exist", () => {
    const sources = readdirSync(TEST_DIRECTORY)
      .filter((name) => name.endsWith(".test.ts"))
      .map((name) => readFileSync(new URL(name, TEST_DIRECTORY), "utf8"));
    const exists = (name: string) => {
      const at = name.indexOf(" > ");
      const suite = JSON.stringify(name.slice(0, at));
      const title = JSON.stringify(name.slice(at + 3));
      return sources.some(
        (source) => source.includes(`describe(${suite}`) && source.includes(title),
      );
    };

    const named = [
      ...caseMapping.cases.flatMap((entry) =>
        entry.testName === undefined ? [] : [entry.testName],
      ),
      ...caseMapping.localOnlyTests,
    ];
    expect(named.filter((name) => !exists(name))).toEqual([]);
    expect(
      caseMapping.cases.filter(
        (entry) => entry.testName === undefined && entry.status !== "dropped",
      ),
    ).toEqual([]);
  });
});
