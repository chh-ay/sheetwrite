import { describe, expect, it } from "bun:test";

import type { ConditionalFormatPredicate, WorkbookSnapshot } from "@sheetwrite/core";

import { sheetwriteWorkbookBackend as backend } from "../src/workbook.js";
import { rawXlsx, TRANSITIONAL_REL, worksheet } from "./raw-opc.js";
import {
  book,
  collectWarnings,
  partText,
  range,
  sheet,
  sheetAt,
  styleAt,
} from "./workbook-fixtures.js";

/** A source sheet with A1 "Report" and the extra worksheet parts, beside an empty destination sheet. */
function authored_vector(
  options: { worksheetExtra?: string; target?: string; external?: boolean } = {},
): Uint8Array {
  return rawXlsx({
    sheets: [
      {
        name: "Source",
        xml: worksheet(
          `<dimension ref="A1:B2"/><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Report</t></is></c></row></sheetData>${options.worksheetExtra ?? ""}`,
        ),
        ...(options.target
          ? {
              relationships: `<Relationship Id="rId1" Type="${TRANSITIONAL_REL}/hyperlink" Target="${options.target}"${options.external === false ? "" : ' TargetMode="External"'}/>`,
            }
          : {}),
      },
      { name: "Destination Sheet", xml: worksheet('<dimension ref="A1:B2"/><sheetData/>') },
    ],
  });
}

function source_snapshot(): WorkbookSnapshot {
  return book([
    sheet(
      "source",
      "Source",
      [
        ["Report", null],
        ["Destination", null],
      ],
      {
        rowCount: 2,
        hyperlinks: [
          {
            id: "external-link",
            ranges: [range("source", 0, 0)],
            target: { kind: "external", url: "https://example.com/report?q=1" },
            display: "Report",
          },
          {
            id: "internal-link",
            ranges: [range("source", 1, 0)],
            target: { kind: "internal", range: range("destination", 1, 1) },
            display: "Destination",
          },
        ],
        conditionalFormats: [
          {
            range: range("source", 0, 1, 1, 1),
            when: { kind: "formula", source: '=A1<>""' },
            style: { font: { bold: true }, fill: { solid: "#ABCDEF" } },
            stopIfTrue: true,
          },
        ],
      },
    ),
    sheet("destination", "Destination Sheet", [[null, null], []]),
  ]);
}

describe("XLSX hyperlink and conditional-format fidelity", () => {
  it("exports hyperlink appearance into native cell styles without relying on metadata", async () => {
    const source = source_snapshot();
    const first = sheetAt(source);
    const [column] = first.columns;
    const cells = first.cells[0];
    const [external_cell, internal_cell] = cells?.cells ?? [];
    if (!column || !cells || !external_cell || !internal_cell) {
      throw new Error("the source sheet lost its cells");
    }
    column.cellStyle = { font: { bold: true, color: "#ABCDEF" } };
    external_cell.style = { font: { color: "#123456", underline: "single" } };
    internal_cell.style = { font: { color: "#654321", underline: "none" } };
    cells.cells.push({ rowOffset: 0, colOffset: 1, value: { kind: "literal", value: "Default" } });
    first.hyperlinks?.push({
      id: "default-link",
      ranges: [range("source", 0, 1)],
      target: { kind: "external", url: "https://example.com/default" },
    });
    const bytes = await backend.toXlsxWorkbook(source);
    // Import only the native worksheet and style parts: the metadata sheet must not
    // be able to supply the hyperlink appearance under test.
    const relationships = partText(bytes, "xl/worksheets/_rels/sheet1.xml.rels").match(
      /<Relationship\b[^>]*\/>/g,
    );
    const imported = await backend.fromXlsxWorkbook(
      rawXlsx({
        sheets: [
          {
            name: "Source",
            xml: partText(bytes, "xl/worksheets/sheet1.xml"),
            relationships: relationships?.join(""),
          },
          { name: "Destination Sheet", xml: worksheet("<sheetData/>") },
        ],
        styles: partText(bytes, "xl/styles.xml"),
        sharedStrings: partText(bytes, "xl/sharedStrings.xml"),
      }),
    );
    // A cell with a format of its own shows nothing of its column's or of a link's look.
    expect(styleAt(imported, 0, 0)).toEqual({ font: { color: "#123456", underline: "single" } });
    expect(styleAt(imported, 1, 0)).toEqual({ font: { color: "#654321" } });
    // An absent OOXML <u> is the native false value.
    expect(styleAt(imported, 1, 0)?.font?.underline).toBeUndefined();
    expect(styleAt(imported, 0, 1)).toEqual({ font: { color: "#0563c1", underline: "single" } });
  });

  it.each([
    ['ref="A1" r:id="rId1"', "Report"],
    ['ref="A1" location="&apos;Destination Sheet&apos;!A1"', "Report"],
    ['ref="A1" r:id="rId1" display="Explicit"', "Explicit"],
    ['ref="A1" r:id="rId1" display=""', ""],
  ])("uses cell text only when hyperlink display is omitted: %s", async (attributes, display) => {
    const imported = await backend.fromXlsxWorkbook(
      authored_vector({
        worksheetExtra: `<hyperlinks><hyperlink ${attributes}/></hyperlinks>`,
        target: "https://example.com/report",
      }),
    );
    expect(sheetAt(imported).hyperlinks?.[0]?.display).toBe(display);
    const reimported = await backend.fromXlsxWorkbook(await backend.toXlsxWorkbook(imported));
    expect(sheetAt(reimported).hyperlinks?.[0]?.display).toBe(display);
  });

  it("round-trips external relationships, stable internal targets, display/style, formula, and stop", async () => {
    const source = source_snapshot();
    const bytes = await backend.toXlsxWorkbook(source);
    const sheet_xml = partText(bytes, "xl/worksheets/sheet1.xml");
    expect(sheet_xml).toContain('<hyperlink ref="A1" r:id="rId1" display="Report"/>');
    expect(sheet_xml).toContain('location="&apos;Destination Sheet&apos;!B2"');
    expect(sheet_xml).toContain('type="expression"');
    expect(sheet_xml).toContain('stopIfTrue="1"');
    expect(partText(bytes, "xl/worksheets/_rels/sheet1.xml.rels")).toContain(
      'Target="https://example.com/report?q=1" TargetMode="External"',
    );

    const imported = sheetAt(await backend.fromXlsxWorkbook(bytes));
    expect(imported.hyperlinks).toEqual(sheetAt(source).hyperlinks);
    expect(imported.conditionalFormats).toEqual(sheetAt(source).conditionalFormats);
  });

  it("keeps a plain http link from an Excel file and writes it back", async () => {
    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = await backend.fromXlsxWorkbook(
      authored_vector({
        worksheetExtra:
          '<hyperlinks><hyperlink ref="A1" r:id="rId1" display="Report"/></hyperlinks>',
        target: "http://example.com/report?q=1",
      }),
      { onWarning: on_warning },
    );
    expect(warnings.filter((warning) => warning.code === "hyperlink")).toEqual([]);
    expect(sheetAt(imported).hyperlinks).toEqual([
      expect.objectContaining({
        ranges: [range("source", 0, 0)],
        target: { kind: "external", url: "http://example.com/report?q=1" },
        display: "Report",
      }),
    ]);

    const bytes = await backend.toXlsxWorkbook(imported);
    expect(partText(bytes, "xl/worksheets/_rels/sheet1.xml.rels")).toContain(
      'Target="http://example.com/report?q=1" TargetMode="External"',
    );
    expect(sheetAt(await backend.fromXlsxWorkbook(bytes)).hyperlinks).toEqual(
      sheetAt(imported).hyperlinks,
    );
  });

  it("writes an element for each range of a link and reads them back as one link", async () => {
    const source = source_snapshot();
    const [link] = sheetAt(source).hyperlinks!;
    link!.ranges = [range("source", 0, 0), range("source", 1, 1)];

    const bytes = await backend.toXlsxWorkbook(source);
    const sheet_xml = partText(bytes, "xl/worksheets/sheet1.xml");
    expect(
      sheet_xml.match(/<hyperlink ref="(?:A1|B2)" r:id="rId\d+" display="Report"\/>/g),
    ).toHaveLength(2);
    expect(sheetAt(await backend.fromXlsxWorkbook(bytes)).hyperlinks).toEqual(
      sheetAt(source).hyperlinks,
    );
  });

  it("reads a link to deleted cells as broken and writes it back", async () => {
    const imported = await backend.fromXlsxWorkbook(
      authored_vector({
        worksheetExtra: '<hyperlinks><hyperlink ref="A1" location="#REF!"/></hyperlinks>',
        target: "https://example.com/",
      }),
    );
    expect(sheetAt(imported).hyperlinks?.map(({ target }) => target)).toEqual([{ kind: "broken" }]);

    const bytes = await backend.toXlsxWorkbook(imported);
    expect(partText(bytes, "xl/worksheets/sheet1.xml")).toContain('location="#REF!"');
  });

  it("drops unsafe external schemes with a warning and rejects traversing internal targets", async () => {
    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = await backend.fromXlsxWorkbook(
      authored_vector({
        worksheetExtra:
          '<hyperlinks><hyperlink ref="A1" r:id="rId1" display="Unsafe"/></hyperlinks>',
        target: "javascript:alert(1)",
      }),
      { onWarning: on_warning },
    );
    expect(sheetAt(imported).hyperlinks ?? []).toEqual([]);
    expect(warnings).toContainEqual(
      expect.objectContaining({ code: "hyperlink", sheet: "Source", cell: "A1" }),
    );

    const traversal = authored_vector({
      worksheetExtra: '<hyperlinks><hyperlink ref="A1" r:id="rId1"/></hyperlinks>',
      target: "../../../escape.xml",
      external: false,
    });
    await expect(backend.fromXlsxWorkbook(traversal)).rejects.toMatchObject({
      operation: "xlsx-import",
    });
  });

  it("drops malformed colour scales and data bars with warnings and keeps rules past 32", async () => {
    const { warnings, onWarning: on_warning } = collectWarnings();
    const rules = Array.from(
      { length: 33 },
      (_, index) =>
        `<conditionalFormatting sqref="A1"><cfRule type="expression" priority="${index + 10}"><formula>TRUE</formula></cfRule></conditionalFormatting>`,
    ).join("");
    const imported = await backend.fromXlsxWorkbook(
      authored_vector({
        worksheetExtra: `<conditionalFormatting sqref="A1"><cfRule type="colorScale" priority="2"><colorScale/></cfRule></conditionalFormatting><conditionalFormatting sqref="A1"><cfRule type="dataBar" priority="3"><dataBar/></cfRule></conditionalFormatting>${rules}`,
      }),
      { onWarning: on_warning },
    );
    expect(sheetAt(imported).conditionalFormats).toHaveLength(33);
    expect(
      warnings.filter((warning) => warning.code === "format-loss").length,
    ).toBeGreaterThanOrEqual(2);
  });

  const X14 = 'xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main"';
  const XM = 'xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main"';
  const x14_rules = (rules: string): string =>
    `<extLst><ext uri="{78C0D931-6437-407d-A8EE-F0AAD7539E65}" ${X14}><x14:conditionalFormattings><x14:conditionalFormatting ${XM}>${rules}<xm:sqref>A1:A2</xm:sqref></x14:conditionalFormatting></x14:conditionalFormattings></ext></extLst>`;
  const rule = (body: string): string =>
    `<conditionalFormatting sqref="A1:A2">${body}</conditionalFormatting>`;

  it.each<[string, ConditionalFormatPredicate]>([
    [
      rule(
        '<cfRule type="cellIs" priority="1" operator="between"><formula>1</formula><formula>$B$1</formula></cfRule>',
      ),
      { kind: "compare", operator: "between", min: 1, max: "=$B$1" },
    ],
    [
      rule(
        '<cfRule type="cellIs" priority="1" operator="notEqual"><formula>"x"</formula></cfRule>',
      ),
      { kind: "compare", operator: "notEqual", value: '="x"' },
    ],
    [
      rule(
        '<cfRule type="cellIs" priority="1" operator="greaterThanOrEqual"><formula>$B$1</formula></cfRule>',
      ),
      { kind: "compare", operator: "greaterThanOrEqual", value: "=$B$1" },
    ],
    [
      rule('<cfRule type="beginsWith" priority="1" operator="beginsWith" text="Re"/>'),
      { kind: "text", operator: "beginsWith", text: "Re" },
    ],
    [rule('<cfRule type="notContainsBlanks" priority="1"/>'), { kind: "noBlanks" }],
    [rule('<cfRule type="containsErrors" priority="1"/>'), { kind: "errors" }],
    [
      rule('<cfRule type="timePeriod" priority="1" timePeriod="lastMonth"/>'),
      { kind: "date", period: "lastMonth" },
    ],
    [
      rule('<cfRule type="top10" priority="1" percent="1" bottom="1" rank="10"/>'),
      { kind: "top", rank: 10, percent: true, bottom: true },
    ],
    [
      rule(
        '<cfRule type="aboveAverage" priority="1" aboveAverage="0" equalAverage="1" stdDev="2"/>',
      ),
      { kind: "average", below: true, orEqual: true, stdDev: 2 },
    ],
    [rule('<cfRule type="duplicateValues" priority="1"/>'), { kind: "duplicates" }],
    [rule('<cfRule type="uniqueValues" priority="1"/>'), { kind: "unique" }],
    [
      rule(
        '<cfRule type="colorScale" priority="1"><colorScale><cfvo type="min"/><cfvo type="percentile" val="50"/><cfvo type="max"/><color rgb="FFF8696B"/><color rgb="FFFFEB84"/><color rgb="FF63BE7B"/></colorScale></cfRule>',
      ),
      {
        kind: "colorScale",
        points: [
          { type: "min", color: "#F8696B" },
          { type: "percentile", value: 50, color: "#FFEB84" },
          { type: "max", color: "#63BE7B" },
        ],
      },
    ],
    [
      rule(
        `<cfRule type="dataBar" priority="1"><dataBar><cfvo type="min"/><cfvo type="max"/><color rgb="FF638EC6"/></dataBar><extLst><ext uri="{B025F937-C7B1-47D3-B67F-A62EFF666E3E}" ${X14}><x14:id>{00000000-0000-0000-0000-000000000001}</x14:id></ext></extLst></cfRule>`,
      ) +
        x14_rules(
          '<x14:cfRule type="dataBar" id="{00000000-0000-0000-0000-000000000001}"><x14:dataBar minLength="0" maxLength="100" border="1" negativeBarBorderColorSameAsPositive="0"><x14:cfvo type="autoMin"/><x14:cfvo type="autoMax"/><x14:borderColor rgb="FF638EC6"/><x14:negativeFillColor rgb="FFFF0000"/><x14:negativeBorderColor rgb="FFC00000"/><x14:axisColor rgb="FF000000"/></x14:dataBar></x14:cfRule>',
        ),
      {
        kind: "dataBar",
        min: { type: "autoMin" },
        max: { type: "autoMax" },
        color: "#638EC6",
        minLength: 0,
        maxLength: 100,
        borderColor: "#638EC6",
        negativeColor: "#FF0000",
        negativeBorderColor: "#C00000",
        axisColor: "#000000",
      },
    ],
    [
      rule(
        '<cfRule type="iconSet" priority="1"><iconSet iconSet="3Arrows" showValue="0"><cfvo type="percent" val="0"/><cfvo type="percent" val="33"/><cfvo type="percent" val="67" gte="0"/></iconSet></cfRule>',
      ),
      {
        kind: "iconSet",
        icons: "3Arrows",
        showValue: false,
        thresholds: [
          { type: "percent", value: 0 },
          { type: "percent", value: 33 },
          { type: "percent", value: 67, operator: ">" },
        ],
      },
    ],
    [
      x14_rules(
        '<x14:cfRule type="iconSet" priority="1" id="{00000000-0000-0000-0000-000000000002}"><x14:iconSet iconSet="3Stars" custom="1"><x14:cfvo type="percent"><xm:f>0</xm:f></x14:cfvo><x14:cfvo type="num"><xm:f>$B$1</xm:f></x14:cfvo><x14:cfvo type="percent"><xm:f>67</xm:f></x14:cfvo><x14:cfIcon iconSet="3Arrows" iconId="0"/><x14:cfIcon iconSet="NoIcons" iconId="0"/><x14:cfIcon iconSet="3Stars" iconId="2"/></x14:iconSet></x14:cfRule>',
      ),
      {
        kind: "iconSet",
        icons: "3Stars",
        thresholds: [
          { type: "percent", value: 0 },
          { type: "number", value: "=$B$1" },
          { type: "percent", value: 67 },
        ],
        customIcons: [{ set: "3Arrows", index: 0 }, null, { set: "3Stars", index: 2 }],
      },
    ],
  ])("imports and round-trips Excel's rule %#", async (xml, when) => {
    const imported = await backend.fromXlsxWorkbook(authored_vector({ worksheetExtra: xml }));
    expect(sheetAt(imported).conditionalFormats?.map((format) => format.when)).toEqual([when]);

    const reimported = await backend.fromXlsxWorkbook(await backend.toXlsxWorkbook(imported));
    expect(sheetAt(reimported).conditionalFormats?.map((format) => format.when)).toEqual([when]);
  });

  it("keeps a rule over several areas as one rule, its areas in Applies to order", async () => {
    const xml =
      '<conditionalFormatting sqref="A2 A1"><cfRule type="expression" priority="1"><formula>A2&gt;1</formula></cfRule><cfRule type="top10" priority="2" rank="2"/></conditionalFormatting>';
    const imported = await backend.fromXlsxWorkbook(authored_vector({ worksheetExtra: xml }));
    const cell = (row: number) => ({
      sheet: sheetAt(imported).id,
      start: { row, col: 0 },
      end: { row, col: 0 },
    });
    const areas = (formats = sheetAt(imported).conditionalFormats) =>
      formats?.map(({ range, ranges }) => [range, ranges]);
    expect(areas()).toEqual([
      [cell(1), [cell(0)]],
      [cell(1), [cell(0)]],
    ]);
    expect(sheetAt(imported).conditionalFormats?.[0]?.when).toEqual({
      kind: "formula",
      source: "=A2>1",
    });

    const reimported = await backend.fromXlsxWorkbook(await backend.toXlsxWorkbook(imported));
    expect(areas(sheetAt(reimported).conditionalFormats)).toEqual(areas());
  });

  it("reads rule formulas in editor spelling and writes them in file spelling, as Excel shows and saves them", async () => {
    const xml =
      '<conditionalFormatting sqref="A1:A2"><cfRule type="expression" priority="1"><formula>_xlfn.XOR(A1&gt;1,B1&gt;1)</formula></cfRule><cfRule type="cellIs" priority="2" operator="greaterThan"><formula>_xlfn.IFNA($B$1,0)</formula></cfRule></conditionalFormatting>';
    const imported = await backend.fromXlsxWorkbook(authored_vector({ worksheetExtra: xml }));
    const [expression, comparison] = sheetAt(imported).conditionalFormats ?? [];
    // References stay written for A1, the rule's top-left, as in the file.
    expect(expression?.when).toEqual({ kind: "formula", source: "=XOR(A1>1,B1>1)" });
    expect(comparison?.when).toMatchObject({ kind: "compare", value: "=IFNA($B$1,0)" });

    const exported = partText(await backend.toXlsxWorkbook(imported), "xl/worksheets/sheet1.xml");
    expect(exported).toContain("<formula>_xlfn.XOR(A1&gt;1,B1&gt;1)</formula>");
    expect(exported).toContain("<formula>_xlfn.IFNA($B$1,0)</formula>");
  });

  it("drops malformed, unsafe, and over-budget conditional rules independently", async () => {
    const { warnings, onWarning: on_warning } = collectWarnings();
    const rules = [
      '<cfRule type="cellIs" priority="-1" operator="equal"><formula>1</formula></cfRule>',
      '<cfRule type="cellIs" priority="2" operator="between"><formula>1</formula></cfRule>',
      `<cfRule type="expression" priority="3"><formula>=${"A".repeat(8_192)}</formula></cfRule>`,
      '<cfRule type="expression" priority="4"><formula>[1]Sheet1!A1</formula></cfRule>',
      '<cfRule type="containsBlanks" priority="5" dxfId="bad"/>',
      '<cfRule type="containsBlanks" priority="6" dxfId="999"/>',
    ].join("");
    const imported = await backend.fromXlsxWorkbook(
      authored_vector({
        worksheetExtra: `<conditionalFormatting sqref="A1">${rules}</conditionalFormatting>`,
      }),
      { onWarning: on_warning },
    );
    expect(sheetAt(imported).conditionalFormats).toBeUndefined();
    expect(
      warnings.filter((warning) => warning.code === "format-loss").length,
    ).toBeGreaterThanOrEqual(6);
  });
});
