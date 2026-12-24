import { describe, expect, it } from "bun:test";

import {
  type CalculationSettings,
  type CellValue,
  type DataValidationComparison,
  dateToSerial,
  formatNumber,
  initSheetwrite,
  MAX_VALIDATION_RULES,
  SheetwriteStore,
} from "@sheetwrite/core";

import { sheetwriteWorkbookBackend as backend } from "../src/workbook.js";
import {
  BASE_STYLES_BODY,
  packageProblems,
  PACKAGE_REL,
  rawXlsx,
  type RawXlsxOptions,
  stylesXml,
  TRANSITIONAL_MAIN,
  TRANSITIONAL_REL,
  worksheet,
} from "./raw-opc.js";
import {
  book,
  collectWarnings,
  editParts,
  formula,
  partNames,
  partText,
  range,
  sheet,
  sheetAt,
  valuesOf,
} from "./workbook-fixtures.js";

const literal = (value: string | number): CellValue => ({ kind: "literal", value });
const one_sheet = (body: string, options: Omit<RawXlsxOptions, "sheets"> = {}) =>
  rawXlsx({ ...options, sheets: [{ name: "Raw", xml: worksheet(body, options.strict) }] });
const number_sheet = () =>
  sheet("s", "Sheet1", [], {
    rowCount: 2,
    columns: [{ key: "a", header: "A", width: 80 }],
  });
const round_trip = async (bytes: Uint8Array) =>
  backend.fromXlsxWorkbook(await backend.toXlsxWorkbook(await backend.fromXlsxWorkbook(bytes)));

describe("raw spec-authored OOXML fidelity", () => {
  it("keeps scoped formula names and Excel LAMBDA prefixes through native OOXML", async () => {
    const imported = await backend.fromXlsxWorkbook(
      one_sheet("<sheetData/>", {
        workbookExtra:
          '<definedNames><definedName name="MYFN">_xlfn.LAMBDA(_xlpm.value,_xlpm.value+1)</definedName><definedName name="Rate" localSheetId="0">0.2</definedName></definedNames>',
      }),
    );
    expect(imported.workbook.namedRanges).toEqual([
      { name: "MYFN", formula: "=LAMBDA(value,value+1)" },
      { name: "Rate", scope: sheetAt(imported).id, formula: "=0.2" },
    ]);

    const bytes = await backend.toXlsxWorkbook(imported);
    expect(partText(bytes, "xl/workbook.xml")).toContain(
      '<definedName name="MYFN">_xlfn.LAMBDA(_xlpm.value,_xlpm.value+1)</definedName>',
    );
    expect((await backend.fromXlsxWorkbook(bytes)).workbook.namedRanges).toEqual(
      imported.workbook.namedRanges,
    );
  });

  it("keeps an Excel table slicer, drops a timeline over a missing PivotTable, and loads their #N/A names", async () => {
    await initSheetwrite();
    const office_2007 = "http://schemas.microsoft.com/office/2007/relationships";
    const office_2011 = "http://schemas.microsoft.com/office/2011/relationships";
    const x14 = "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main";
    const x15 = "http://schemas.microsoft.com/office/spreadsheetml/2010/11/main";
    const drawing_ns =
      'xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"';
    // One shape per view, as Excel draws it: the view inside a graphic frame, with a fallback box.
    const shape = (requires: string, uri: string, element: string, id: number, row: number) =>
      `<mc:AlternateContent><mc:Choice Requires="${requires}"><xdr:twoCellAnchor editAs="oneCell"><xdr:from><xdr:col>3</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>${row}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>6</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>${row + 8}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to><xdr:graphicFrame macro=""><xdr:nvGraphicFramePr><xdr:cNvPr id="${id}" name="${id}"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></xdr:xfrm><a:graphic><a:graphicData uri="${uri}">${element}</a:graphicData></a:graphic></xdr:graphicFrame><xdr:clientData/></xdr:twoCellAnchor></mc:Choice><mc:Fallback><xdr:twoCellAnchor editAs="oneCell"><xdr:from><xdr:col>3</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>${row}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>6</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>${row + 8}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to><xdr:sp macro="" textlink=""><xdr:nvSpPr><xdr:cNvPr id="0" name=""/><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr></xdr:sp><xdr:clientData/></xdr:twoCellAnchor></mc:Fallback></mc:AlternateContent>`;
    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = await backend.fromXlsxWorkbook(
      rawXlsx({
        sheets: [
          {
            name: "Raw",
            xml: worksheet(
              '<dimension ref="A1:B5"/><sheetData><row r="1"><c r="A1" t="b"><f>ISNA(Slicer_Region)</f><v>1</v></c><c r="B1" t="e"><f>NativeTimeline_Date</f><v>#N/A</v></c></row>' +
                '<row r="3"><c r="A3" t="inlineStr"><is><t>Region</t></is></c><c r="B3" t="inlineStr"><is><t>Amount</t></is></c></row>' +
                '<row r="4"><c r="A4" t="inlineStr"><is><t>North</t></is></c><c r="B4"><v>1</v></c></row>' +
                '<row r="5"><c r="A5" t="inlineStr"><is><t>South</t></is></c><c r="B5"><v>2</v></c></row></sheetData>' +
                '<drawing r:id="rId3"/><tableParts count="1"><tablePart r:id="rId4"/></tableParts>' +
                `<extLst><ext uri="{3A4CF648-6AED-40f4-86FF-DC5316D8AED3}" xmlns:x15="${x15}"><x14:slicerList xmlns:x14="${x14}"><x14:slicer r:id="rId1"/></x14:slicerList></ext><ext uri="{7E03D99C-DC04-49d9-9315-930204A7B6E9}" xmlns:x15="${x15}"><x15:timelineRefs><x15:timelineRef r:id="rId2"/></x15:timelineRefs></ext></extLst>`,
            ),
            relationships:
              `<Relationship Id="rId1" Type="${office_2007}/slicer" Target="../slicers/slicer1.xml"/>` +
              `<Relationship Id="rId2" Type="${office_2011}/timeline" Target="../timelines/timeline1.xml"/>` +
              `<Relationship Id="rId3" Type="${TRANSITIONAL_REL}/drawing" Target="../drawings/drawing1.xml"/>` +
              `<Relationship Id="rId4" Type="${TRANSITIONAL_REL}/table" Target="../tables/table3.xml"/>`,
          },
        ],
        workbookExtra:
          '<definedNames><definedName name="NativeTimeline_Date">#N/A</definedName><definedName name="Slicer_Region">#N/A</definedName></definedNames>' +
          `<extLst><ext uri="{46BE6895-7355-4a93-B00E-2C351335B9C9}" xmlns:x15="${x15}"><x15:slicerCaches xmlns:x14="${x14}"><x14:slicerCache r:id="rId8"/></x15:slicerCaches></ext><ext uri="{D0CA8CA8-9F24-4464-BF8E-62219DCF47F9}" xmlns:x15="${x15}"><x15:timelineCacheRefs><x15:timelineCacheRef r:id="rId9"/></x15:timelineCacheRefs></ext></extLst>`,
        workbookRelationships:
          `<Relationship Id="rId8" Type="${office_2007}/slicerCache" Target="slicerCaches/slicerCache1.xml"/>` +
          `<Relationship Id="rId9" Type="${office_2011}/timelineCache" Target="timelineCaches/timelineCache1.xml"/>`,
        extraFiles: {
          "xl/tables/table3.xml": `<table xmlns="${TRANSITIONAL_MAIN}" id="3" name="Sales" displayName="Sales" ref="A3:B5" totalsRowShown="0"><autoFilter ref="A3:B5"/><tableColumns count="2"><tableColumn id="5" name="Region"/><tableColumn id="7" name="Amount"/></tableColumns><tableStyleInfo name="TableStyleMedium2" showFirstColumn="0" showLastColumn="0" showRowStripes="1" showColumnStripes="0"/></table>`,
          "xl/slicerCaches/slicerCache1.xml": `<slicerCacheDefinition xmlns="${x14}" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" mc:Ignorable="x" xmlns:x="${TRANSITIONAL_MAIN}" name="Slicer_Region" sourceName="Region"><extLst><x:ext uri="{2F2917AC-EB37-4324-AD4E-5DD8C200BD13}" xmlns:x15="${x15}"><x15:tableSlicerCache tableId="3" column="5"/></x:ext></extLst></slicerCacheDefinition>`,
          "xl/slicers/slicer1.xml": `<slicers xmlns="${x14}"><slicer name="Region" cache="Slicer_Region" caption="Region" rowHeight="241300"/></slicers>`,
          "xl/timelineCaches/timelineCache1.xml": `<timelineCacheDefinition xmlns="${x15}" name="NativeTimeline_Date" sourceName="Date"><pivotTables><pivotTable tabId="1" name="PivotTable1"/></pivotTables><state minimalRefreshVersion="6" lastRefreshVersion="6" pivotCacheId="1" filterType="unknown"/></timelineCacheDefinition>`,
          "xl/timelines/timeline1.xml": `<timelines xmlns="${x15}"><timeline name="Date" cache="NativeTimeline_Date" caption="Date" level="2" selectionLevel="2"/></timelines>`,
          "xl/drawings/drawing1.xml": `<xdr:wsDr ${drawing_ns}>${shape("sle15", "http://schemas.microsoft.com/office/drawing/2010/slicer", '<sle:slicer xmlns:sle="http://schemas.microsoft.com/office/drawing/2010/slicer" name="Region"/>', 2, 0)}${shape("tsle", "http://schemas.microsoft.com/office/drawing/2012/timeslicer", '<tsle:timeslicer xmlns:tsle="http://schemas.microsoft.com/office/drawing/2012/timeslicer" name="Date"/>', 3, 9)}</xdr:wsDr>`,
        },
        extraOverrides: [
          '<Override PartName="/xl/tables/table3.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml"/>',
          '<Override PartName="/xl/slicerCaches/slicerCache1.xml" ContentType="application/vnd.ms-excel.slicerCache+xml"/>',
          '<Override PartName="/xl/slicers/slicer1.xml" ContentType="application/vnd.ms-excel.slicer+xml"/>',
          '<Override PartName="/xl/timelineCaches/timelineCache1.xml" ContentType="application/vnd.ms-excel.timelineCache+xml"/>',
          '<Override PartName="/xl/timelines/timeline1.xml" ContentType="application/vnd.ms-excel.timeline+xml"/>',
          '<Override PartName="/xl/drawings/drawing1.xml" ContentType="application/vnd.openxmlformats-officedocument.drawing+xml"/>',
        ],
      }),
      { onWarning: on_warning },
    );
    const store = SheetwriteStore.fromSnapshot(imported);
    const raw = sheetAt(imported).id;

    expect(store.getWorkbook().namedRanges).toEqual([
      { name: "NativeTimeline_Date", formula: "=#N/A" },
      { name: "Slicer_Region", formula: "=#N/A" },
    ]);
    expect(store.getCell({ sheet: raw, row: 0, col: 0 }).resolved).toBe(true);
    expect(store.getCell({ sheet: raw, row: 0, col: 1 }).resolved).toBe("#N/A");
    expect(warnings).toEqual([
      expect.objectContaining({
        code: "unsupported-feature",
        part: "xl/timelines/timeline1.xml",
        message:
          'Excel timeline "Date" was dropped: the PivotTable "PivotTable1" it filters is missing',
      }),
    ]);

    // Excel renumbers the table 1 and its column 1, and lists the slicer where Excel lists table slicers.
    const saved = await backend.toXlsxWorkbook(store.exportSnapshot());
    expect(packageProblems(saved)).toEqual([]);
    expect(partText(saved, "xl/slicerCaches/slicerCache1.xml")).toContain(
      '<x15:tableSlicerCache tableId="1" column="1"/>',
    );
    expect(partText(saved, "xl/tables/table1.xml")).toContain('name="Sales"');
    expect(partText(saved, "xl/slicers/slicer1.xml")).toContain('name="Region"');
    const drawing = partText(saved, "xl/drawings/drawing1.xml");
    expect(drawing).toContain('name="Region"');
    expect(drawing).not.toContain("timeslicer");
    expect(partNames(saved).filter((part) => /timeline/i.test(part))).toEqual([]);
    const related = (part: string, extension: string) => {
      const id = new RegExp(`<ext uri="${extension}"[^]*?r:id="([^"]+)"`).exec(
        partText(saved, part),
      )?.[1];
      const relationships = part.replace(/([^/]+)$/, "_rels/$1.rels");
      return new RegExp(`Id="${id}"[^>]*Target="([^"]+)"`).exec(
        partText(saved, relationships),
      )?.[1];
    };
    expect(related("xl/workbook.xml", "\\{46BE6895-7355-4a93-B00E-2C351335B9C9\\}")).toBe(
      "/xl/slicerCaches/slicerCache1.xml",
    );
    expect(related("xl/worksheets/sheet1.xml", "\\{3A4CF648-6AED-40f4-86FF-DC5316D8AED3\\}")).toBe(
      "/xl/slicers/slicer1.xml",
    );
    expect(
      (await backend.fromXlsxWorkbook(saved)).workbook.xlsxSource?.graphs.map(
        ({ target }) => target,
      ),
    ).toEqual(
      expect.arrayContaining(["xl/slicerCaches/slicerCache1.xml", "xl/slicers/slicer1.xml"]),
    );

    // Beside a live PivotTable slicer, Excel repairs the file unless the workbook lists the
    // PivotTable slicer caches before the table slicer caches, and each list once.
    const with_pivot = store.exportSnapshot();
    const pivot_sheet = sheet("report", "Report", [[null]], {
      rowCount: 30,
      pivots: [
        {
          id: "by-region",
          name: "By region",
          source: { range: { sheet: raw, start: { row: 2, col: 0 }, end: { row: 4, col: 1 } } },
          anchor: { row: 0, col: 0 },
          rows: [0],
          columns: [],
          values: [{ field: 1, aggregation: "SUM" }],
        },
      ],
    });
    pivot_sheet.order = with_pivot.sheets.length;
    pivot_sheet.slicers = [
      {
        kind: "slicer",
        id: "pivot-region",
        name: "Pivot region",
        anchor: { row: 20, col: 0, offsetX: 0, offsetY: 0, width: 144, height: 192 },
        pivots: ["by-region"],
        field: 0,
      },
    ];
    with_pivot.sheets.push(pivot_sheet);
    const both = await backend.toXlsxWorkbook(with_pivot);
    expect(packageProblems(both)).toEqual([]);
    expect(
      [...partText(both, "xl/workbook.xml").matchAll(/<ext uri="(\{[^}]+\})"/gu)].map(
        (match) => match[1],
      ),
    ).toEqual(["{BBE1A952-AA13-448e-AADC-164F8A28A991}", "{46BE6895-7355-4a93-B00E-2C351335B9C9}"]);
    // Excel names a new cache after its source field, numbered past the kept table slicer's.
    expect(partText(both, "xl/slicerCaches/slicerCache2.xml")).toContain(
      'name="Slicer_Region1" sourceName="Region"',
    );
    expect(partText(both, "xl/workbook.xml")).toContain(
      '<definedName name="Slicer_Region1">#N/A</definedName>',
    );
    store.dispose();
  });

  it("drops a defined name the engine refuses with a warning and loads the rest", async () => {
    await initSheetwrite();
    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = await backend.fromXlsxWorkbook(
      one_sheet("<sheetData/>", {
        workbookExtra:
          '<definedNames><definedName name="Broken">SUM(1</definedName><definedName name="Kept">Raw!$A$1</definedName></definedNames>',
      }),
      { onWarning: on_warning },
    );
    const store = SheetwriteStore.fromSnapshot(imported);

    expect(store.getWorkbook().namedRanges?.map((named) => named.name)).toEqual(["Kept"]);
    expect(warnings.map(({ code, name }) => ({ code, name }))).toEqual([
      { code: "unsupported-feature", name: "Broken" },
    ]);
    store.dispose();
  });

  it("drops a cell formula Excel refuses at entry and keeps the cell's value, on import and export", async () => {
    await initSheetwrite();
    // Excel 16.0 refuses these at entry and removes them from a file it opens.
    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = await backend.fromXlsxWorkbook(
      one_sheet(
        '<sheetData><row r="1"><c r="A1"><f>COUNTIF(1,1)</f><v>5</v></c><c r="B1" t="e"><f>ABS(1,2)</f><v>#VALUE!</v></c><c r="C1"><f>SUM(1,2)</f><v>3</v></c></row></sheetData>',
      ),
      { onWarning: on_warning },
    );
    expect(valuesOf(imported)).toEqual([
      literal(5),
      { kind: "error", error: "#VALUE!" },
      formula("=SUM(1,2)"),
    ]);
    expect(warnings.map(({ code, cell }) => ({ code, cell }))).toEqual([
      { code: "formula-loss", cell: "A1" },
      { code: "formula-loss", cell: "B1" },
    ]);

    // The values a store gives the two formulas, as core passes them to the writer.
    const exported = collectWarnings();
    const bytes = await backend.toXlsxWorkbook(
      book([sheet("s", "Sheet1", [[formula("=ROW(1)"), formula("=SUM(1,2)")]])]),
      { onWarning: exported.onWarning },
      {
        formulaValues: new Map([
          [
            "s",
            [
              { row: 0, col: 0, value: "#VALUE!" },
              { row: 0, col: 1, value: 3 },
            ],
          ],
        ]),
      },
    );
    expect(partText(bytes, "xl/worksheets/sheet1.xml")).toContain(
      '<c r="A1" t="e"><v>#VALUE!</v></c><c r="B1"><f>SUM(1,2)</f><v>3</v></c>',
    );
    expect(exported.warnings.map(({ code, cell }) => ({ code, cell }))).toEqual([
      { code: "formula-loss", cell: "A1" },
    ]);
    expect(packageProblems(bytes)).toEqual([]);
  });

  it("accepts Strict namespaces and relationship types", async () => {
    const imported = await backend.fromXlsxWorkbook(
      one_sheet(
        '<sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Strict</t></is></c></row></sheetData>',
        {
          strict: true,
        },
      ),
    );
    expect(valuesOf(imported)).toEqual([literal("Strict")]);
  });

  it("uses a shared master despite wrong slave text and infers 28 omitted references", async () => {
    const cells = Array.from({ length: 28 }, (_, col) =>
      col === 0
        ? '<c><f t="shared" si="0" ref="A1:AB1">\'Q1\'!A1&amp;"A1"</f></c>'
        : `<c><f t="shared" si="0">${col === 1 ? "WRONG1" : ""}</f></c>`,
    ).join("");
    const values = valuesOf(
      await backend.fromXlsxWorkbook(
        one_sheet(`<dimension ref="A1:AB1"/><sheetData><row r="1">${cells}</row></sheetData>`),
      ),
    );
    expect(values).toHaveLength(28);
    expect([values[1], values[26], values[27]]).toEqual([
      formula("='Q1'!B1&\"A1\""),
      formula("='Q1'!AA1&\"A1\""),
      formula("='Q1'!AB1&\"A1\""),
    ]);
  });

  it("moves whole columns and rows of a shared master and keeps names past the last column", async () => {
    const imported = await backend.fromXlsxWorkbook(
      one_sheet(
        '<dimension ref="A1:D4"/><sheetData>' +
          '<row r="1"><c r="C1"><f t="shared" si="0" ref="C1:D1">SUM(A:A)+XYZ1</f></c><c r="D1"><f t="shared" si="0"/></c></row>' +
          '<row r="3"><c r="A3"><f t="shared" si="1" ref="A3:A4">SUM(1:1)*XFD1</f></c></row>' +
          '<row r="4"><c r="A4"><f t="shared" si="1"/></c></row>' +
          "</sheetData>",
      ),
    );
    expect(valuesOf(imported)).toEqual(
      // XYZ1 is an undefined name. Excel shows `=@Undefined*2` for one.
      ["=SUM(A:A)+@XYZ1", "=SUM(B:B)+@XYZ1", "=SUM(1:1)*XFD1", "=SUM(2:2)*XFD2"].map(formula),
    );
  });

  it("warns and keeps the master's text, as Excel does, when a shared master does not lex", async () => {
    const { warnings, onWarning: on_warning } = collectWarnings();
    // An unterminated string: the engine's lexer cannot read it.
    const imported = await backend.fromXlsxWorkbook(
      one_sheet(
        '<dimension ref="A1:A3"/><sheetData>' +
          '<row r="1"><c r="A1"><f t="shared" si="0" ref="A1:A3">B1&amp;$C$1&amp;"open</f></c></row>' +
          '<row r="2"><c r="A2"><f t="shared" si="0">B2&amp;$C$1&amp;"own</f></c></row>' +
          '<row r="3"><c r="A3"><f t="shared" si="0"/></c></row>' +
          "</sheetData>",
      ),
      { onWarning: on_warning },
    );
    expect(valuesOf(imported)).toEqual(
      ['=B1&$C$1&"open', '=B1&$C$1&"open', '=B1&$C$1&"open'].map(formula),
    );
    expect(
      warnings
        .filter((warning) => warning.code === "formula-loss")
        .map((warning) => [warning.sheet, warning.cell]),
    ).toEqual(["A1", "A2", "A3"].map((cell) => ["Raw", cell]));
  });

  it("neutralizes external formulas and external-link workbook graphs", async () => {
    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = await backend.fromXlsxWorkbook(
      one_sheet('<sheetData><row r="1"><c r="A1"><f>\'[1]Data\'!A1</f></c></row></sheetData>', {
        workbookRelationships: `<Relationship Id="rId9" Type="${TRANSITIONAL_REL}/externalLink" Target="externalLinks/externalLink1.xml"/>`,
      }),
      { onWarning: on_warning },
    );
    expect(valuesOf(imported)).toEqual([literal("='[1]Data'!A1")]);
    expect(warnings.map((warning) => warning.code)).toEqual(
      expect.arrayContaining(["external-relationship", "external-formula"]),
    );
  });

  it("keeps the saved value of a formula that asks a server or another program, and warns", async () => {
    const formulas = ['_xlfn.WEBSERVICE("https://example.com/")', 'RTD("server",,"topic")'];
    const { warnings, onWarning: on_warning } = collectWarnings();
    const rows = formulas.map(
      (source, row) =>
        `<row r="${row + 1}"><c r="A${row + 1}" t="str"><f>${source}</f><v>saved</v></c></row>`,
    );

    const imported = await backend.fromXlsxWorkbook(
      one_sheet(`<sheetData>${rows.join("")}</sheetData>`),
      { onWarning: on_warning },
    );

    expect(valuesOf(imported)).toEqual([literal("saved"), literal("saved")]);
    expect(warnings.map((warning) => [warning.code, warning.cell])).toEqual([
      ["external-formula", "A1"],
      ["external-formula", "A2"],
    ]);
  });

  describe("external workbook links", () => {
    const LINK_PART = "xl/externalLinks/externalLink1.xml";
    const link_part = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?><externalLink xmlns="${TRANSITIONAL_MAIN}" xmlns:r="${TRANSITIONAL_REL}"><externalBook r:id="rId1"><sheetNames><sheetName val="Annual Plan"/></sheetNames><sheetDataSet><sheetData sheetId="0"><row r="10"><cell r="C10"><v>7</v></cell><cell r="D10" t="str"><v>North</v></cell></row><row r="11"><cell r="C11"><v>5</v></cell><cell r="D11" t="e"><v>#N/A</v></cell></row></sheetData></sheetDataSet></externalBook></externalLink>`;
    const target = "file:///C:\\Reports\\Budget%202024.xlsx";
    const linked = (formulas: readonly string[], part = link_part) =>
      one_sheet(
        `<sheetData>${formulas.map((source, row) => `<row r="${row + 1}"><c r="A${row + 1}"><f>${source}</f></c></row>`).join("")}</sheetData>`,
        {
          workbookExtra:
            '<externalReferences><externalReference r:id="rId9"/></externalReferences>',
          workbookRelationships: `<Relationship Id="rId9" Type="${TRANSITIONAL_REL}/externalLink" Target="externalLinks/externalLink1.xml"/>`,
          extraOverrides: [
            '<Override PartName="/xl/externalLinks/externalLink1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.externalLink+xml"/>',
          ],
          extraFiles: {
            [LINK_PART]: part,
            "xl/externalLinks/_rels/externalLink1.xml.rels": `<?xml version="1.0"?><Relationships xmlns="${PACKAGE_REL}"><Relationship Id="rId1" Type="${TRANSITIONAL_REL}/externalLinkPath" Target="${target}" TargetMode="External"/></Relationships>`,
          },
        },
      );
    const SHEET_PART = "xl/worksheets/sheet1.xml";

    it("imports the saved values and keeps formulas that read them live", async () => {
      const imported = await backend.fromXlsxWorkbook(
        linked(["SUM('[1]Annual Plan'!C10:C11)", "'[1]Annual Plan'!D11"]),
      );
      expect(imported.workbook.externalLinks).toEqual([
        {
          book: "Budget 2024.xlsx",
          target,
          sheets: [
            {
              name: "Annual Plan",
              cells: [
                { row: 9, col: 2, value: 7 },
                { row: 9, col: 3, value: "North" },
                { row: 10, col: 2, value: 5 },
                { row: 10, col: 3, value: { error: "#N/A" } },
              ],
            },
          ],
        },
      ]);
      expect(valuesOf(imported)).toEqual([
        formula("=SUM('[Budget 2024.xlsx]Annual Plan'!C10:C11)"),
        formula("='[Budget 2024.xlsx]Annual Plan'!D11"),
      ]);
    });

    it("tells a linked sheet that was never read from an empty one", async () => {
      const part = link_part
        .replace(
          "</sheetNames>",
          '<sheetName val="Empty"/><sheetName val="Failed"/><sheetName val="Listed"/></sheetNames>',
        )
        .replace(
          "</sheetDataSet>",
          '<sheetData sheetId="1"/><sheetData sheetId="2" refreshError="1"/></sheetDataSet>',
        );
      const unread_sheets = async (bytes: Uint8Array) => {
        const { workbook } = await backend.fromXlsxWorkbook(bytes);
        const sheets = workbook.externalLinks?.[0]?.sheets ?? [];
        return sheets.filter((sheet) => sheet.isUnread).map((sheet) => sheet.name);
      };
      const file = linked(["[1]Empty!A9", "[1]Failed!A9"], part);
      expect(await unread_sheets(file)).toEqual(["Failed", "Listed"]);

      const changed = await backend.fromXlsxWorkbook(file);
      const linked_cell = changed.workbook.externalLinks?.[0]?.sheets[0]?.cells[0];
      if (!linked_cell) throw new Error("the link has no saved cell");
      linked_cell.value = 9;
      expect(await unread_sheets(await backend.toXlsxWorkbook(changed))).toEqual([
        "Failed",
        "Listed",
      ]);
    });

    it("writes an unchanged link back byte for byte and a changed one from its values", async () => {
      const imported = await backend.fromXlsxWorkbook(linked(["SUM('[1]Annual Plan'!C10:C11)"]));
      const kept = await backend.toXlsxWorkbook(imported);
      expect(partText(kept, LINK_PART)).toBe(link_part);
      expect(partText(kept, "xl/workbook.xml")).toMatch(
        /<\/sheets><externalReferences><externalReference r:id="rId\d+"\/><\/externalReferences>/,
      );
      expect(partText(kept, SHEET_PART)).toContain("<f>SUM('[1]Annual Plan'!C10:C11)</f>");

      const changed = structuredClone(imported);
      const linked_cell = changed.workbook.externalLinks?.[0]?.sheets[0]?.cells[0];
      if (!linked_cell) throw new Error("the link has no saved cell");
      linked_cell.value = 9;
      const changed_sheet = sheetAt(changed);
      changed_sheet.rowCount = 2;
      changed_sheet.cells.push({
        startRow: 1,
        startCol: 0,
        rowCount: 1,
        colCount: 1,
        cells: [{ rowOffset: 0, colOffset: 0, value: formula("=[Sales.xlsx]Q1!A1") }],
      });
      const written = await backend.toXlsxWorkbook(changed);
      expect(partNames(written)).not.toContain(LINK_PART);
      expect(partText(written, "xl/externalLinks/sheetwriteLink1.xml")).toContain(
        '<cell r="C10"><v>9</v></cell>',
      );
      expect(partText(written, "xl/externalLinks/sheetwriteLink2.xml")).toContain(
        '<sheetName val="Q1"/>',
      );
      expect(partText(written, SHEET_PART)).toContain("<f>SUM('[1]Annual Plan'!C10:C11)</f>");
      expect(partText(written, SHEET_PART)).toContain("<f>[2]Q1!A1</f>");
      const reimported = await backend.fromXlsxWorkbook(written);
      expect(reimported.workbook.externalLinks?.map((link) => link.book)).toEqual([
        "Budget 2024.xlsx",
        "Sales.xlsx",
      ]);
    });

    // ECMA-376 Part 1, §18.14.5: a link part keeps the defined names of the
    // linked workbook, and `[1]!Total` names one in a formula.
    it("imports, keeps and rewrites the defined names of a link and formulas that use them", async () => {
      const named_part = link_part.replace(
        "</sheetNames>",
        '</sheetNames><definedNames><definedName name="Total" refersTo="=\'Annual Plan\'!$C$10"/>' +
          '<definedName name="Local" refersTo="=\'Annual Plan\'!$C$11" sheetId="0"/></definedNames>',
      );
      const imported = await backend.fromXlsxWorkbook(
        linked(["[1]!Total*2", "'[1]Annual Plan'!Local"], named_part),
      );
      const names = [
        { name: "Total", refersTo: "='Annual Plan'!$C$10" },
        { name: "Local", refersTo: "='Annual Plan'!$C$11", sheet: "Annual Plan" },
      ];
      expect(imported.workbook.externalLinks?.[0]?.names).toEqual(names);
      expect(valuesOf(imported)).toEqual([
        // As in Excel, although each name stands for one cell.
        formula("=@'Budget 2024.xlsx'!Total*2"),
        formula("=@'[Budget 2024.xlsx]Annual Plan'!Local"),
      ]);

      const kept = await backend.toXlsxWorkbook(imported);
      expect(partText(kept, SHEET_PART)).toContain("<f>[1]!Total*2</f>");
      expect(partText(kept, LINK_PART)).toBe(named_part);

      const changed = structuredClone(imported);
      const linked_cell = changed.workbook.externalLinks?.[0]?.sheets[0]?.cells[0];
      if (!linked_cell) throw new Error("the link has no saved cell");
      linked_cell.value = 9;
      const written = await backend.toXlsxWorkbook(changed);
      expect(partText(written, "xl/externalLinks/sheetwriteLink1.xml")).toContain(
        '<sheetNames><sheetName val="Annual Plan"/></sheetNames><definedNames>' +
          '<definedName name="Total" refersTo="=&apos;Annual Plan&apos;!$C$10"/>' +
          '<definedName name="Local" refersTo="=&apos;Annual Plan&apos;!$C$11" sheetId="0"/>' +
          "</definedNames><sheetDataSet>",
      );
      expect((await backend.fromXlsxWorkbook(written)).workbook.externalLinks?.[0]?.names).toEqual(
        names,
      );
    });

    // Excel 16 calls the Euro Currency Tools add-in's function through a link
    // to the add-in; a plain EUROCONVERT( in the file is #NAME? there.
    it("reads the add-in's EUROCONVERT as the function and writes its link back", async () => {
      const library =
        "http://schemas.microsoft.com/office/2006/relationships/xlExternalLinkPath/xlLibrary";
      const add_in_part = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?><externalLink xmlns="${TRANSITIONAL_MAIN}" xmlns:r="${TRANSITIONAL_REL}"><externalBook r:id="rId1"><sheetNames><sheetName val="1033"/></sheetNames></externalBook></externalLink>`;
      const imported = await backend.fromXlsxWorkbook(
        one_sheet(
          '<sheetData><row r="1"><c r="A1"><f>[1]!EUROCONVERT(1,"DEM","EUR")</f></c>' +
            '<c r="B1"><f>"EUROCONVERT("&amp;[1]!EUROCONVERT(2,"DEM","EUR",TRUE)</f></c></row></sheetData>',
          {
            workbookExtra:
              '<externalReferences><externalReference r:id="rId9"/></externalReferences>',
            workbookRelationships: `<Relationship Id="rId9" Type="${TRANSITIONAL_REL}/externalLink" Target="externalLinks/externalLink1.xml"/>`,
            extraOverrides: [
              '<Override PartName="/xl/externalLinks/externalLink1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.externalLink+xml"/>',
            ],
            extraFiles: {
              [LINK_PART]: add_in_part,
              "xl/externalLinks/_rels/externalLink1.xml.rels": `<?xml version="1.0"?><Relationships xmlns="${PACKAGE_REL}"><Relationship Id="rId1" Type="${library}" Target="EUROTOOL.XLAM" TargetMode="External"/></Relationships>`,
            },
          },
        ),
      );
      expect(imported.workbook.externalLinks ?? []).toEqual([]);
      expect(valuesOf(imported)).toEqual([
        formula('=EUROCONVERT(1,"DEM","EUR")'),
        formula('="EUROCONVERT("&EUROCONVERT(2,"DEM","EUR",TRUE)'),
      ]);

      const written = await backend.toXlsxWorkbook(imported);
      expect(partText(written, SHEET_PART)).toContain(
        "<f>[1]!EUROCONVERT(1,&quot;DEM&quot;,&quot;EUR&quot;)</f>",
      );
      expect(partText(written, SHEET_PART)).toContain(
        "<f>&quot;EUROCONVERT(&quot;&amp;[1]!EUROCONVERT(2,&quot;DEM&quot;,&quot;EUR&quot;,TRUE)</f>",
      );
      expect(partText(written, "xl/externalLinks/_rels/sheetwriteLink1.xml.rels")).toContain(
        `Type="${library}" Target="EUROTOOL.XLAM"`,
      );
      expect(partText(written, "xl/externalLinks/sheetwriteLink1.xml")).not.toContain(
        "<sheetNames></sheetNames>",
      );
      expect(valuesOf(await backend.fromXlsxWorkbook(written))).toEqual(valuesOf(imported));
    });
  });

  it("converts date1904 serials, preserves serial 60, and parses t=d as UTC wall time", async () => {
    const styles = stylesXml(BASE_STYLES_BODY.replace('numFmtId="0"', 'numFmtId="14"'));
    const body =
      '<sheetData><row r="1"><c r="A1" s="0"><v>0</v></c><c r="B1" s="0"><v>60</v></c><c r="C1" t="d"><v>2020-01-02T03:04:05</v></c></row></sheetData>';
    const mac = await backend.fromXlsxWorkbook(
      one_sheet(body, { workbookPr: '<workbookPr date1904="1"/>', styles }),
    );
    expect(valuesOf(mac)).toEqual([
      literal(1462),
      literal(1522),
      literal(dateToSerial(new Date(Date.UTC(2020, 0, 2, 3, 4, 5)))),
    ]);
    expect(valuesOf(await backend.fromXlsxWorkbook(one_sheet(body, { styles })))[1]).toEqual(
      literal(60),
    );

    // The 1904 workbook's serials 0 and 60 import as 1900-system serials 1462 and 1522 and
    // show as real 1904 dates: the 1904 system has no fictional day. Only the 1900
    // workbook's serial 60 shows as 29 February 1900.
    expect(formatNumber(1462, "yyyy-mm-dd dddd")).toBe("1904-01-01 Friday");
    expect(formatNumber(1522, "yyyy-mm-dd dddd")).toBe("1904-03-01 Tuesday");
    expect(formatNumber(1521, "yyyy-mm-dd")).toBe("1904-02-29");
    expect(formatNumber(60, "yyyy-mm-dd dddd")).toBe("1900-02-29 Wednesday");
  });

  it("maps validation defaults, policies, whole semantics, and multiple ranges without broadening", async () => {
    const decimal = (attributes: string, sqref: string) =>
      `<dataValidation type="decimal" operator="between" showErrorMessage="1" ${attributes} sqref="${sqref}"><formula1>0</formula1><formula2>1</formula2></dataValidation>`;
    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = await backend.fromXlsxWorkbook(
      one_sheet(
        `<dimension ref="A1:D2"/><sheetData/><dataValidations count="4"><dataValidation type="whole" operator="between" sqref="A1 A2"><formula1>1</formula1><formula2>3</formula2></dataValidation><dataValidation type="decimal" operator="equal" showErrorMessage="1" errorStyle="stop" sqref="B1"><formula1>2</formula1></dataValidation>${decimal('errorStyle="warning"', "C1")}${decimal(`errorStyle="information" prompt="${"x".repeat(256)}"`, "D1")}</dataValidations>`,
      ),
      { onWarning: on_warning },
    );
    const rules = sheetAt(imported).validationRules ?? [];
    expect(rules[0]).toMatchObject({
      condition: {
        kind: "number",
        comparison: { operator: "between", min: 1, max: 3 },
        integer: true,
      },
      policy: "allow",
      allowBlank: false,
    });
    expect(rules.map((rule) => rule.policy)).toEqual(["allow", "allow", "reject", "warn", "warn"]);
    expect(rules.at(-1)?.helpText).toBeUndefined();
    expect(warnings).toContainEqual(expect.objectContaining({ code: "validation-loss" }));
  });

  it("drops a validation rule whose formula is longer than Excel's 255 characters and keeps the import", async () => {
    const long = `LEN(C1)=${"1+".repeat(150)}1`;
    const rule = (attributes: string, sqref: string, formulas: string) =>
      `<dataValidation ${attributes} showErrorMessage="1" sqref="${sqref}">${formulas}</dataValidation>`;
    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = await backend.fromXlsxWorkbook(
      one_sheet(
        `<dimension ref="A1:D1"/><sheetData/><dataValidations count="4">${[
          rule('type="custom"', "A1", `<formula1>${long}</formula1>`),
          rule('type="list"', "B1", `<formula1>${long}</formula1>`),
          rule(
            'type="whole" operator="between"',
            "C1",
            `<formula1>0</formula1><formula2>${long}</formula2>`,
          ),
          rule('type="custom"', "D1", "<formula1>ISNUMBER(D1)</formula1>"),
        ].join("")}</dataValidations>`,
      ),
      { onWarning: on_warning },
    );
    expect(sheetAt(imported).validationRules).toMatchObject([
      { condition: { kind: "custom", formula: "=ISNUMBER(D1)" } },
    ]);
    expect(warnings.filter((warning) => warning.code === "validation-loss")).toHaveLength(3);
  });

  it("round-trips the error alert and the input message of a validation rule", async () => {
    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = await backend.fromXlsxWorkbook(
      one_sheet(
        `<dimension ref="A1:B1"/><sheetData/><dataValidations count="2"><dataValidation type="whole" operator="greaterThan" allowBlank="1" showInputMessage="1" showErrorMessage="1" errorStyle="information" errorTitle="Too small" error="Enter more than 0." promptTitle="Quantity" prompt="Units ordered." sqref="A1"><formula1>0</formula1></dataValidation><dataValidation type="whole" operator="greaterThan" showInputMessage="0" showErrorMessage="0" errorStyle="warning" prompt="Hidden." sqref="B1"><formula1>0</formula1></dataValidation></dataValidations>`,
      ),
      { onWarning: on_warning },
    );
    expect(warnings).toEqual([]);
    const expected = [
      {
        policy: "warn",
        errorStyle: "information",
        errorTitle: "Too small",
        helpText: "Enter more than 0.",
        inputTitle: "Quantity",
        inputMessage: "Units ordered.",
      },
      { policy: "allow", errorStyle: "warning", showInputMessage: false, inputMessage: "Hidden." },
    ];
    expect(sheetAt(imported).validationRules).toMatchObject(expected);
    expect(sheetAt(imported).validationRules?.[0]?.showInputMessage).toBeUndefined();

    const exported = await backend.toXlsxWorkbook(imported);
    const xml = partText(exported, "xl/worksheets/sheet1.xml");
    expect(xml).toContain('errorStyle="information"');
    expect(xml).toContain('promptTitle="Quantity"');
    expect(xml).toContain('showInputMessage="0"');
    expect(sheetAt(await backend.fromXlsxWorkbook(exported)).validationRules).toMatchObject(
      expected,
    );
  });

  it(`keeps the first ${MAX_VALIDATION_RULES} validation rules of a sheet and drops the rest with a warning`, async () => {
    const rule = (row: number) =>
      `<dataValidation type="list" errorStyle="warning" showErrorMessage="1" sqref="A${row}"><formula1>$Z$1:$Z$32767</formula1></dataValidation>`;
    const count = MAX_VALIDATION_RULES + 5;
    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = await backend.fromXlsxWorkbook(
      one_sheet(
        `<dimension ref="A1:A${count}"/><sheetData/><dataValidations count="${count}">${Array.from({ length: count }, (_, index) => rule(index + 1)).join("")}</dataValidations>`,
      ),
      { onWarning: on_warning },
    );
    const rules = sheetAt(imported).validationRules ?? [];
    expect(rules).toHaveLength(MAX_VALIDATION_RULES);
    // The rules of rows 1 to 1,000 are kept.
    expect(Math.max(...rules.map((rule) => rule.range.start.row))).toBe(MAX_VALIDATION_RULES - 1);
    expect(warnings).toEqual([expect.objectContaining({ code: "validation-loss" })]);
  });

  it("round-trips every Data Validation type, formula sources and bounds, and the dropdown flag", async () => {
    const rule = (attributes: string, sqref: string, formulas = "") =>
      `<dataValidation ${attributes} showErrorMessage="1" sqref="${sqref}">${formulas}</dataValidation>`;
    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = await backend.fromXlsxWorkbook(
      one_sheet(
        `<dimension ref="A1:F1"/><sheetData/><dataValidations count="6">${[
          rule('type="list" showDropDown="1"', "A1", "<formula1>$H$2:$H$5</formula1>"),
          rule('type="list"', "B1", "<formula1>Regions</formula1>"),
          rule('type="custom"', "C1", "<formula1>COUNTIF($C:$C,C1)=1</formula1>"),
          rule(
            'type="time" operator="between"',
            "D1",
            "<formula1>0.375</formula1><formula2>0.75</formula2>",
          ),
          rule('type="date" operator="greaterThanOrEqual"', "E1", "<formula1>TODAY()</formula1>"),
          rule('type="none" promptTitle="Note" prompt="Any value."', "F1"),
        ].join("")}</dataValidations>`,
      ),
      { onWarning: on_warning },
    );
    expect(warnings).toEqual([]);
    const expected = [
      { condition: { kind: "list", source: "=$H$2:$H$5" }, inCellDropdown: false },
      { condition: { kind: "list", source: "=Regions" } },
      { condition: { kind: "custom", formula: "=COUNTIF($C:$C,C1)=1" } },
      { condition: { kind: "time", comparison: { operator: "between", min: 0.375, max: 0.75 } } },
      {
        condition: {
          kind: "date",
          comparison: { operator: "greaterThanOrEqual", value: "=TODAY()" },
        },
      },
      { condition: { kind: "any" }, inputTitle: "Note", inputMessage: "Any value." },
    ];
    expect(sheetAt(imported).validationRules).toMatchObject(expected);

    const exported = await backend.toXlsxWorkbook(imported);
    const xml = partText(exported, "xl/worksheets/sheet1.xml");
    expect(xml).toContain("<formula1>COUNTIF($C:$C,C1)=1</formula1>");
    expect(xml).toContain('showDropDown="1"');
    expect(sheetAt(await backend.fromXlsxWorkbook(exported)).validationRules).toMatchObject(
      expected,
    );
  });

  it("maps every native validation comparison operator without broadening", async () => {
    const comparisons: DataValidationComparison[] = [
      { operator: "between", min: 2, max: 4 },
      { operator: "notBetween", min: 2, max: 4 },
      { operator: "equal", value: 2 },
      { operator: "notEqual", value: 2 },
      { operator: "greaterThan", value: 2 },
      { operator: "lessThan", value: 2 },
      { operator: "greaterThanOrEqual", value: 2 },
      { operator: "lessThanOrEqual", value: 2 },
    ];
    const kinds = {
      whole: { kind: "number", integer: true },
      decimal: { kind: "number" },
      date: { kind: "date" },
      textLength: { kind: "textLength" },
    };
    const native_rules = Object.keys(kinds).flatMap((type) =>
      comparisons.map((comparison) => {
        const formulas =
          "value" in comparison
            ? `<formula1>${comparison.value}</formula1>`
            : `<formula1>${comparison.min}</formula1><formula2>${comparison.max}</formula2>`;
        return `<dataValidation type="${type}" operator="${comparison.operator}" showErrorMessage="1" sqref="A1">${formulas}</dataValidation>`;
      }),
    );
    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = await backend.fromXlsxWorkbook(
      one_sheet(
        `<dimension ref="A1"/><sheetData/><dataValidations count="${native_rules.length}">${native_rules.join("")}</dataValidations>`,
      ),
      { onWarning: on_warning },
    );
    expect(warnings).toEqual([]);
    const rules = sheetAt(imported).validationRules ?? [];
    expect(rules).toHaveLength(native_rules.length);
    expect(rules.map((rule) => rule.condition)).toEqual(
      expect.arrayContaining(
        Object.values(kinds).flatMap((kind) =>
          comparisons.map((comparison) => ({
            ...kind,
            comparison,
          })),
        ),
      ),
    );

    const source = book([
      {
        ...number_sheet(),
        validationRules: comparisons.map((comparison, index) => ({
          id: `comparison-${index}`,
          range: range("s", 0, 0),
          condition: { kind: "number", comparison },
          policy: "reject",
        })),
      },
    ]);
    const exported = await backend.toXlsxWorkbook(source);
    const xml = partText(exported, "xl/worksheets/sheet1.xml");
    expect(xml).toContain(`<dataValidations count="${comparisons.length}">`);
    for (const comparison of comparisons)
      expect(xml).toContain(`operator="${comparison.operator}"`);
    const round_tripped = await backend.fromXlsxWorkbook(exported);
    expect(sheetAt(round_tripped).validationRules?.map((rule) => rule.condition)).toEqual(
      expect.arrayContaining(comparisons.map((comparison) => ({ kind: "number", comparison }))),
    );
  });

  it("resolves theme tint and indexed colors for font, solid fill, and border zero", async () => {
    const theme = `<?xml version="1.0"?><a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:themeElements><a:clrScheme name="Raw"><a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1><a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1><a:dk2><a:srgbClr val="1F497D"/></a:dk2><a:lt2><a:srgbClr val="EEECE1"/></a:lt2><a:accent1><a:srgbClr val="4472C4"/></a:accent1><a:accent2><a:srgbClr val="ED7D31"/></a:accent2><a:accent3><a:srgbClr val="A5A5A5"/></a:accent3><a:accent4><a:srgbClr val="FFC000"/></a:accent4><a:accent5><a:srgbClr val="5B9BD5"/></a:accent5><a:accent6><a:srgbClr val="70AD47"/></a:accent6><a:hlink><a:srgbClr val="0563C1"/></a:hlink><a:folHlink><a:srgbClr val="954F72"/></a:folHlink></a:clrScheme></a:themeElements></a:theme>`;
    const styles = stylesXml(
      '<fonts count="1"><font><color theme="1"/><sz val="12"/></font></fonts><fills count="3"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor theme="4" tint="0.4"/></patternFill></fill></fills><borders count="1"><border><left style="thin"><color indexed="2"/></left></border></borders><cellXfs count="1"><xf numFmtId="0" fontId="0" fillId="2" borderId="0"/></cellXfs>',
    );
    const imported = await backend.fromXlsxWorkbook(
      one_sheet('<sheetData><row r="1"><c r="A1" s="0"><v>1</v></c></row></sheetData>', {
        styles,
        theme,
      }),
    );
    const style = sheetAt(imported).cells[0]?.cells[0]?.style;
    expect(style).toMatchObject({
      color: "#000000",
      backgroundColor: "#8EA9DB",
      border: { left: { color: "#FF0000", width: 1, style: "solid" } },
    });
    // Font 0 is the workbook default, so its 12pt size is not a per-cell style.
    expect(style?.fontSize).toBeUndefined();
  });

  it("escapes SpreadsheetML control tokens without confusing literal escape text", async () => {
    const text = "\u0001_x0041_😀";
    const bytes = await backend.toXlsxWorkbook(book([sheet("s", "Sheet1", [[text]])]));
    expect(partText(bytes, "xl/sharedStrings.xml")).toContain("_x0001__x005F_x0041_😀");
    expect(valuesOf(await backend.fromXlsxWorkbook(bytes))).toEqual([literal(text)]);
  });

  it("keeps typed error constants error cells through import and export, as Excel does", async () => {
    const bytes = one_sheet(
      '<sheetData><row r="1"><c r="A1" t="e"><v>#DIV/0!</v></c><c r="B1" t="e"><v>#N/A</v></c></row></sheetData>',
    );
    const exported = await backend.toXlsxWorkbook(await backend.fromXlsxWorkbook(bytes));
    expect(partText(exported, "xl/worksheets/sheet1.xml")).toContain('t="e"><v>#N/A</v>');
    expect(valuesOf(await round_trip(bytes))).toEqual([
      { kind: "error", error: "#DIV/0!" },
      { kind: "error", error: "#N/A" },
    ]);

    // Excel 16.0 saves a typed #SPILL! and #CALC! as #VALUE! with a rich
    // value that holds the error (errorType 8 and 13), and a typed
    // #GETTING_DATA as #N/A.
    const richdata = "http://schemas.microsoft.com/office/spreadsheetml/2017/richdata";
    const relationships = "http://schemas.microsoft.com/office/2017/06/relationships";
    const excel = one_sheet(
      '<sheetData><row r="1"><c r="A1" vm="1" t="e"><v>#VALUE!</v></c><c r="B1" vm="2" t="e"><v>#VALUE!</v></c></row></sheetData>',
      {
        workbookRelationships:
          `<Relationship Id="rId8" Type="${TRANSITIONAL_REL}/sheetMetadata" Target="metadata.xml"/>` +
          `<Relationship Id="rId9" Type="${relationships}/rdRichValue" Target="richData/rdrichvalue.xml"/>` +
          `<Relationship Id="rId10" Type="${relationships}/rdRichValueStructure" Target="richData/rdrichvaluestructure.xml"/>`,
        extraFiles: {
          "xl/metadata.xml": `<metadata xmlns="${TRANSITIONAL_MAIN}" xmlns:xlrd="${richdata}"><metadataTypes count="1"><metadataType name="XLRICHVALUE" minSupportedVersion="120000"/></metadataTypes><futureMetadata name="XLRICHVALUE" count="2"><bk><extLst><ext uri="{3e2802c4-a4d2-4d8b-9148-e3be6c30e623}"><xlrd:rvb i="0"/></ext></extLst></bk><bk><extLst><ext uri="{3e2802c4-a4d2-4d8b-9148-e3be6c30e623}"><xlrd:rvb i="1"/></ext></extLst></bk></futureMetadata><valueMetadata count="2"><bk><rc t="1" v="0"/></bk><bk><rc t="1" v="1"/></bk></valueMetadata></metadata>`,
          "xl/richData/rdrichvalue.xml": `<rvData xmlns="${richdata}" count="2"><rv s="0"><v>8</v><v>0</v></rv><rv s="0"><v>13</v><v>0</v></rv></rvData>`,
          "xl/richData/rdrichvaluestructure.xml": `<rvStructures xmlns="${richdata}" count="1"><s t="_error"><k n="errorType" t="i"/><k n="subType" t="i"/></s></rvStructures>`,
        },
        extraOverrides: [
          '<Override PartName="/xl/metadata.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheetMetadata+xml"/>',
          '<Override PartName="/xl/richData/rdrichvalue.xml" ContentType="application/vnd.ms-excel.rdrichvalue+xml"/>',
          '<Override PartName="/xl/richData/rdrichvaluestructure.xml" ContentType="application/vnd.ms-excel.rdrichvaluestructure+xml"/>',
        ],
      },
    );
    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = await backend.fromXlsxWorkbook(excel, { onWarning: on_warning });
    expect(warnings).toEqual([]);
    expect(valuesOf(imported)).toEqual([
      { kind: "error", error: "#SPILL!" },
      { kind: "error", error: "#CALC!" },
    ]);
    const typed = book([
      sheet("s", "Typed", [
        [
          { kind: "error", error: "#SPILL!" },
          { kind: "error", error: "#CALC!" },
          { kind: "error", error: "#GETTING_DATA" },
        ],
      ]),
    ]);
    const export_report = collectWarnings();
    const written = await backend.toXlsxWorkbook(typed, { onWarning: export_report.onWarning });
    expect(export_report.warnings).toEqual([
      expect.objectContaining({ cell: "C1", message: expect.stringContaining("#GETTING_DATA") }),
    ]);
    expect(partText(written, "xl/worksheets/sheet1.xml")).toContain(
      '<c r="A1" vm="1" t="e"><v>#VALUE!</v></c><c r="B1" vm="2" t="e"><v>#VALUE!</v></c><c r="C1" t="e"><v>#N/A</v></c>',
    );
    expect(partText(written, "xl/richData/rdrichvalue.xml")).toContain(
      '<rv s="0"><v>8</v><v>0</v></rv><rv s="0"><v>13</v><v>0</v></rv>',
    );
    expect(packageProblems(written)).toEqual([]);
    expect(valuesOf(await backend.fromXlsxWorkbook(written))).toEqual([
      { kind: "error", error: "#SPILL!" },
      { kind: "error", error: "#CALC!" },
      { kind: "error", error: "#N/A" },
    ]);
  });

  it("reads calcPr iteration settings, repairs damaged limits, and writes them back", async () => {
    const cases: [calcPr: string, expected: CalculationSettings | undefined][] = [
      [
        '<calcPr calcId="191029" iterate="1" iterateCount="50" iterateDelta="0.01"/>',
        { iterate: true, maxIterations: 50, maxChange: 0.01 },
      ],
      // Limits set while iteration is off survive, so turning it on later keeps them.
      ['<calcPr iterateCount="7"/>', { iterate: false, maxIterations: 7, maxChange: 0.001 }],
      [
        '<calcPr iterate="true" iterateCount="40000" iterateDelta="-1"/>',
        { iterate: true, maxIterations: 32_767, maxChange: 0.001 },
      ],
      ['<calcPr calcId="191029" iterateCount="100" iterateDelta="0.001"/>', undefined],
    ];
    for (const [calc_pr, expected] of cases) {
      const bytes = one_sheet("<sheetData/>", { workbookExtra: calc_pr });
      expect((await backend.fromXlsxWorkbook(bytes)).workbook.calculation).toEqual(expected);
      expect((await round_trip(bytes)).workbook.calculation).toEqual(expected);
    }

    const plain = await backend.toXlsxWorkbook(book([number_sheet()]));
    expect(partText(plain, "xl/workbook.xml")).toContain(
      '<calcPr fullCalcOnLoad="1" forceFullCalc="1"/>',
    );
    const iterative = book([number_sheet()], {
      calculation: { iterate: true, maxIterations: 50, maxChange: 0.01 },
    });
    expect(partText(await backend.toXlsxWorkbook(iterative), "xl/workbook.xml")).toContain(
      '<calcPr fullCalcOnLoad="1" iterate="1" iterateCount="50" iterateDelta="0.01" forceFullCalc="1"/>',
    );
  });

  it("writes every canonical conditional predicate and direct whole-sheet sort state natively", async () => {
    const target = range("s", 0, 0, 1, 0);
    const style = {
      bold: true,
      color: "#112233",
      backgroundColor: "#DDEEFF",
      border: { all: { color: "#334455", width: 2, style: "dotted" as const } },
      align: "right" as const,
      wrap: true,
    };
    const source = book([
      {
        ...number_sheet(),
        conditionalFormats: [
          { range: target, when: { kind: "greaterThan", value: 4 }, style },
          { range: target, when: { kind: "lessThan", value: 9 }, style },
          { range: target, when: { kind: "equal", value: true }, style },
          { range: target, when: { kind: "equal", value: null }, style },
          { range: target, when: { kind: "contains", text: "fold" }, style },
          { range: target, when: { kind: "contains", text: "Case", matchCase: true }, style },
        ],
        sortKeys: [{ col: 0, ascending: false }],
      },
    ]);
    const bytes = await backend.toXlsxWorkbook(source);
    const xml = partText(bytes, "xl/worksheets/sheet1.xml");
    for (const type of ["cellIs", "containsBlanks", "containsText", "expression"]) {
      expect(xml).toContain(`type="${type}"`);
    }
    expect(xml).toContain('<sortState ref="A1:A2">');
    const styles = partText(bytes, "xl/styles.xml");
    expect(styles).toContain('<dxfs count="1">');
    expect(styles).toContain('<patternFill><bgColor rgb="FFDDEEFF"/></patternFill>');
    const imported = sheetAt(await backend.fromXlsxWorkbook(bytes));
    expect(imported.conditionalFormats).toEqual(sheetAt(source).conditionalFormats);
    expect(imported.sortKeys).toEqual(sheetAt(source).sortKeys);

    const externally_edited = await backend.fromXlsxWorkbook(
      editParts(bytes, {
        "xl/worksheets/sheet1.xml": (text) =>
          text.replace("<formula>4</formula>", "<formula>6</formula>"),
        "xl/styles.xml": (text) => text.replace("FFDDEEFF", "FFABCDEF"),
      }),
    );
    expect(sheetAt(externally_edited).conditionalFormats?.[0]).toMatchObject({
      when: { kind: "greaterThan", value: 6 },
      style: { backgroundColor: "#ABCDEF" },
    });
  });

  it("reads the AutoFilter and warns rather than changing authorization semantics", async () => {
    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = sheetAt(
      await backend.fromXlsxWorkbook(
        one_sheet(
          '<dimension ref="A1:A2"/><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Header</t></is></c></row><row r="2"><c r="A2"><v>1</v></c></row></sheetData><sheetProtection sheet="1"/><autoFilter ref="A1:A2"><filterColumn colId="0"><filters><filter val="1"/></filters></filterColumn></autoFilter><sortState ref="A1:A2"><sortCondition ref="A1:A2" descending="1"/></sortState>',
        ),
        { onWarning: on_warning },
      ),
    );
    expect(imported.autoFilter).toEqual({
      range: { sheet: imported.id, start: { row: 0, col: 0 }, end: { row: 1, col: 0 } },
    });
    expect(imported.filters).toEqual([[0, { kind: "values", values: [1] }]]);
    expect([imported.protectedRanges, imported.sortKeys]).toEqual([undefined, undefined]);
    expect(imported.sortState?.attributes.ref).toBe("A1:A2");
    expect(warnings).toEqual([
      expect.objectContaining({ code: "unsupported-feature", sheet: "Raw" }),
    ]);
  });
});
