import { beforeAll, describe, expect, it } from "bun:test";

import {
  type CellValue,
  initSheetwrite,
  type PivotDefinition,
  type SheetSnapshot,
  SheetwriteStore,
  toXlsxWorkbook,
  type WorkbookTable,
  type WorkbookTableTotalsFunction,
} from "@sheetwrite/core";

import { xlsxAddon } from "../src/addon.js";
import { sheetwriteWorkbookBackend as backend } from "../src/workbook.js";
import {
  BASE_STYLES_BODY,
  rawXlsx,
  stylesXml,
  TRANSITIONAL_MAIN,
  TRANSITIONAL_REL,
  worksheet,
} from "./raw-opc.js";
import {
  book,
  cellsOf,
  cellTexts,
  collectWarnings,
  columns,
  formula,
  type GridCell,
  partNames,
  partText,
  range,
  sheet,
  sheetAt,
  valuesOf,
  withoutSidecar,
} from "./workbook-fixtures.js";

const TABLE_PART = "xl/tables/table1.xml";

/** Sheet "Raw" with `rows` and one native table part. */
function native_table_package(
  table_xml: string,
  options: { workbookExtra?: string; styles?: string; worksheetExtra?: string; rows?: string } = {},
): Uint8Array {
  return rawXlsx({
    sheets: [
      {
        name: "Raw",
        xml: worksheet(
          `<sheetData>${options.rows ?? '<row r="1"><c r="A1" t="inlineStr"><is><t>Amount</t></is></c></row>'}</sheetData>${options.worksheetExtra ?? ""}<tableParts count="1"><tablePart r:id="rId1"/></tableParts>`,
        ),
        relationships: `<Relationship Id="rId1" Type="${TRANSITIONAL_REL}/table" Target="../tables/table1.xml"/>`,
      },
    ],
    workbookExtra: options.workbookExtra,
    styles: options.styles,
    extraOverrides: [
      `<Override PartName="/${TABLE_PART}" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml"/>`,
    ],
    extraFiles: { [TABLE_PART]: table_xml },
  });
}

function rule_table(rules: string, column_rules = "", column_attributes = ""): string {
  return `<table xmlns="${TRANSITIONAL_MAIN}" id="1" displayName="Sales" ref="A1:A4" totalsRowCount="1">${rules}<tableColumns count="1"><tableColumn id="1" name="Amount"${column_attributes}>${column_rules}</tableColumn></tableColumns></table>`;
}

/** Rows of the `rule_table` range whose totals cell holds `formula_element`. */
function totals_cell_row(formula_element: string): string {
  return `<row r="1"><c r="A1" t="inlineStr"><is><t>Amount</t></is></c></row><row r="4"><c r="A4">${formula_element}<v>0</v></c></row>`;
}

const import_table = async (
  table_xml: string,
  options?: Parameters<typeof native_table_package>[1],
) => sheetAt(await backend.fromXlsxWorkbook(native_table_package(table_xml, options))).tables?.[0];

/** Import `table_xml`, export it, and import the exported table part again on its own. */
async function reimported(table_xml: string, options?: Parameters<typeof native_table_package>[1]) {
  const { warnings, onWarning: on_warning } = collectWarnings();
  const imported = await backend.fromXlsxWorkbook(native_table_package(table_xml, options), {
    onWarning: on_warning,
  });
  const saved = partText(
    await backend.toXlsxWorkbook(imported, { onWarning: on_warning }),
    TABLE_PART,
  );
  return {
    table: sheetAt(imported).tables?.[0],
    saved,
    again: await import_table(saved),
    warnings,
  };
}

describe("native XLSX workbook tables", () => {
  describe("a table whose rows are all deleted", () => {
    beforeAll(async () => {
      await initSheetwrite({ addons: [xlsxAddon()] });
    });
    const sales = (extra: Partial<WorkbookTable> = {}): WorkbookTable => ({
      id: "sales",
      name: "Sales",
      range: range("s", 0, 0, 0, 1),
      columns: [
        { id: "region", name: "Region" },
        { id: "amount", name: "Amount" },
      ],
      headerRow: true,
      totalsRow: false,
      ...extra,
    });
    const pivot: PivotDefinition = {
      id: "p",
      name: "PivotTable1",
      source: { table: "sales" },
      anchor: { row: 0, col: 0 },
      rows: [0],
      columns: [],
      values: [{ field: 1, aggregation: "SUM" }],
    };
    const HEADER: GridCell[] = ["Region", "Amount"];
    /** The file of the live workbook, which hands over its own cells, and that of its snapshot. */
    const save_both = async (rows: GridCell[][], extra: Partial<SheetSnapshot>) => {
      const source = book([
        sheet("s", "Data", rows, { rowCount: 20, tables: [sales()], ...extra }),
        sheet("r", "Report", [], { rowCount: 20, columns: columns(4), pivots: [pivot] }),
        sheet("f", "Formulas", [[formula("=SUM(Sales[Amount])")], [formula("=ROWS(Sales)")]]),
      ]);
      const store = SheetwriteStore.fromSnapshot(source);
      const files = [];
      for (const workbook of [source, store]) {
        const { warnings, onWarning: on_warning } = collectWarnings();
        const bytes = await toXlsxWorkbook(workbook, { onWarning: on_warning });
        const told = warnings.map(({ message }) => message).filter((one) => one.includes("no row"));
        files.push({ bytes, told, formulas: partText(bytes, "xl/worksheets/sheet3.xml") });
      }
      store.dispose();
      return files;
    };

    it("is written with the empty row below it", async () => {
      for (const { bytes, told, formulas } of await save_both([HEADER], {})) {
        expect(partText(bytes, TABLE_PART)).toContain('ref="A1:B2"');
        expect(formulas).toContain("SUM(Sales[Amount])");
        expect(told).toEqual([]);
        const again = await backend.fromXlsxWorkbook(bytes);
        expect(sheetAt(again).tables?.[0]?.range.end).toEqual({ row: 1, col: 1 });
      }
    });

    it.each([
      ["below an empty row", [HEADER]],
      ["with a value below it", [HEADER, ["below", 1]]],
    ] as [string, GridCell[][]][])(
      "is saved %s when a measure of the data model reads it",
      async (_name, rows) => {
        const measure = {
          id: "m",
          name: "Sold",
          table: "sales",
          formula: "=SUM(Sales[Amount])",
        };
        const source = book(
          [
            sheet("s", "Data", rows, { rowCount: 20, tables: [sales()] }),
            sheet("r", "Report", [], {
              rowCount: 20,
              columns: columns(4),
              pivots: [
                {
                  ...pivot,
                  source: {
                    model: { table: "sales", fields: [{ table: "sales", column: "region" }] },
                  },
                  values: [{ measure: "m" }],
                },
              ],
            }),
          ],
          { dataModel: { relationships: [], measures: [measure] } },
        );
        const store = SheetwriteStore.fromSnapshot(source);
        for (const workbook of [source, store]) {
          const bytes = await toXlsxWorkbook(workbook);
          const again = await backend.fromXlsxWorkbook(bytes);
          expect(valuesOf(again).slice(0, 2)).toEqual([
            { kind: "literal", value: "Region" },
            { kind: "literal", value: "Amount" },
          ]);
        }
        store.dispose();
      },
    );

    const with_totals = sales({ range: range("s", 0, 0, 1, 1), totalsRow: true });
    it.each([
      ["a value", [HEADER, [null, "below"]], {}],
      ["its totals row", [HEADER, ["Total", 0]], { tables: [with_totals] }],
      ["its blank totals row", [HEADER], { tables: [with_totals] }],
      ["a merged cell", [HEADER], { merges: [{ r0: 1, c0: 1, r1: 2, c1: 1 }] }],
      [
        "a pivot table",
        [HEADER],
        { pivots: [{ ...pivot, id: "below", name: "PivotTable2", anchor: { row: 1, col: 0 } }] },
      ],
    ] as [string, GridCell[][], Partial<SheetSnapshot>][])(
      "is left out and named when %s is below it, and no formula names it",
      async (_name, rows, extra) => {
        for (const { bytes, told, formulas } of await save_both(rows, extra)) {
          expect(partNames(bytes).filter((name) => name.includes("/tables/"))).toEqual([]);
          expect(formulas).not.toContain("Sales");
          expect(told).toHaveLength(1);
          expect(told[0]).toContain("Sales");
          const again = await backend.fromXlsxWorkbook(withoutSidecar(bytes));
          const texts = valuesOf(again).map((cell) => ("value" in cell ? cell.value : null));
          expect(texts).toEqual(
            expect.arrayContaining(rows.flat().filter((cell) => cell !== null)),
          );
        }
      },
    );
  });

  it("round-trips Sheetwrite stable identities through native table parts and sidecar metadata", async () => {
    const source = book([
      sheet("sheet-stable", "Data", [["Amount"], [1], [2], ["Total"]], {
        tables: [
          {
            id: "table-stable",
            name: "Sales",
            range: range("sheet-stable", 0, 0, 3, 0),
            columns: [{ id: "column-stable", name: "Amount", totalsRowLabel: "Total" }],
            headerRow: true,
            totalsRow: true,
            style: { name: "TableStyleMedium2", showRowStripes: true },
          },
        ],
      }),
    ]);
    const bytes = await backend.toXlsxWorkbook(source);
    const link = /<tableParts count="1"><tablePart r:id="(\w+)"\/><\/tableParts>/u.exec(
      partText(bytes, "xl/worksheets/sheet1.xml"),
    )?.[1];
    expect(partText(bytes, "xl/worksheets/_rels/sheet1.xml.rels")).toMatch(
      new RegExp(`Id="${link}"[^>]*/table" Target="/${TABLE_PART}"`, "u"),
    );
    const table_xml = partText(bytes, TABLE_PART);
    for (const fragment of [
      'displayName="Sales"',
      'ref="A1:A4"',
      'totalsRowLabel="Total"',
      'name="TableStyleMedium2"',
    ]) {
      expect(table_xml).toContain(fragment);
    }
    expect(sheetAt(await backend.fromXlsxWorkbook(bytes)).tables).toEqual(sheetAt(source).tables);
  });

  it.each([
    [
      "values and grouped dates",
      '<filters blank="1" calendarType="gregorian"><filter val="A&amp;B"/><dateGroupItem year="2026" month="10" day="25" dateTimeGrouping="day"/></filters>',
    ],
    [
      "custom comparisons",
      '<customFilters and="1"><customFilter operator="greaterThanOrEqual" val="10"/><customFilter operator="lessThan" val="20"/></customFilters>',
    ],
    ["top percentages", '<top10 top="0" percent="1" val="25" filterVal="12.5"/>'],
    [
      "dynamic dates",
      '<dynamicFilter type="thisMonth" val="46296" maxVal="46327" valIso="2026-10-01T00:00:00Z" maxValIso="2026-11-01T00:00:00Z"/>',
    ],
    ["icons", '<iconFilter iconSet="3Arrows" iconId="1"/>'],
  ])(
    "round-trips native table autofilter %s without relying on the sidecar",
    async (_name, criteria) => {
      const { table, again, warnings } = await reimported(
        rule_table(
          `<autoFilter ref="A1:A3"><filterColumn colId="0" hiddenButton="1" showButton="0">${criteria}</filterColumn></autoFilter>`,
        ),
      );
      expect(table?.autoFilter).toMatchObject({
        name: "autoFilter",
        attributes: { ref: "A1:A3" },
        children: [
          { name: "filterColumn", attributes: { colId: "0", hiddenButton: "1", showButton: "0" } },
        ],
      });
      expect(table?.unsupportedFeatures).toBeUndefined();
      expect(again?.autoFilter).toEqual(table?.autoFilter);
      expect(warnings.filter((warning) => warning.code === "unsupported-feature")).toEqual([]);
    },
  );

  // Excel 16.0 (build 20625) takes all of these, and changes none.
  it.each([
    "ទំនិញ",
    "ខ្មែរ",
    "ราคา",
    "ที่",
    "मूल्य",
    "سِعْر",
    "gia\u0301",
    "gi\u00E1",
    "😀",
    "a€b",
    "\u0E35a",
    "→",
    "½",
  ])("opens, calculates and saves a table called %s", async (name) => {
    const { warnings, onWarning: on_warning } = collectWarnings();
    const file = native_table_package(
      `<table xmlns="${TRANSITIONAL_MAIN}" id="1" name="${name}" displayName="${name}" ref="A1:A3"><tableColumns count="1"><tableColumn id="1" name="តម្លៃ"/></tableColumns></table>`,
      {
        rows: `<row r="1"><c r="A1" t="inlineStr"><is><t>តម្លៃ</t></is></c><c r="C1"><f>SUM(${name}[តម្លៃ])</f><v>0</v></c></row><row r="2"><c r="A2"><v>3</v></c></row><row r="3"><c r="A3"><v>4</v></c></row>`,
      },
    );
    const opened = await backend.fromXlsxWorkbook(file, { onWarning: on_warning });
    const saved = await backend.toXlsxWorkbook(opened, { onWarning: on_warning });

    expect(warnings).toEqual([]);
    expect(partText(saved, TABLE_PART)).toContain(`displayName="${name}"`);
    const cells = partText(saved, "xl/worksheets/sheet1.xml");
    expect(cells).toContain(`SUM(${name}[តម្លៃ])</f><v>7</v>`);
  });

  it("keeps Excel autofilters that carry revision uid attributes", async () => {
    const { table, warnings } = await reimported(
      rule_table(
        '<autoFilter xmlns:xr="http://schemas.microsoft.com/office/spreadsheetml/2014/revision" ref="A1:A3" xr:uid="{00000000-0001-0000-0000-000000000000}"><filterColumn colId="0"><filters><filter val="1"/></filters></filterColumn></autoFilter>',
      ),
    );
    expect(table?.autoFilter?.attributes).toEqual({ ref: "A1:A3" });
    expect(warnings.filter((warning) => warning.code === "unsupported-feature")).toEqual([]);
  });

  it("re-anchors filter and sort refs to a table range moved by structure edits", async () => {
    const imported = await backend.fromXlsxWorkbook(
      native_table_package(
        rule_table(
          '<autoFilter ref="A1:A3"><filterColumn colId="0"><filters><filter val="1"/></filters></filterColumn></autoFilter><sortState ref="A2:A3"><sortCondition ref="A2:A3"/></sortState>',
        ),
      ),
    );
    const moved = sheetAt(imported);
    const table = moved.tables?.[0];
    if (!table) throw new Error("fixture table was not imported");
    // A store row insert above the table moves only `range`, like rebaseSheetRows.
    moved.rowCount = Math.max(moved.rowCount, 7);
    table.range = range(table.range.sheet, 2, 0, 6, 0);
    const { warnings, onWarning: on_warning } = collectWarnings();
    const saved = partText(
      await backend.toXlsxWorkbook(imported, { onWarning: on_warning }),
      TABLE_PART,
    );
    for (const fragment of [
      'ref="A3:A7"',
      '<autoFilter ref="A3:A6">',
      '<sortState ref="A4:A6">',
      '<sortCondition ref="A4:A6">',
    ]) {
      expect(saved).toContain(fragment);
    }
    expect(warnings.filter((warning) => warning.code === "unsupported-feature")).toEqual([]);
  });

  it("does not emit a sort condition whose column left the table", async () => {
    const imported = await backend.fromXlsxWorkbook(
      native_table_package(
        rule_table('<sortState ref="A2:A3"><sortCondition ref="A2:A3"/></sortState>'),
      ),
    );
    const condition = sheetAt(imported).tables?.[0]?.sortState?.children[0];
    if (!condition) throw new Error("fixture sort condition was not imported");
    condition.attributes.ref = "C2:C3";
    const { warnings, onWarning: on_warning } = collectWarnings();
    const saved = partText(
      await backend.toXlsxWorkbook(imported, { onWarning: on_warning }),
      TABLE_PART,
    );
    expect(saved).not.toContain("sortState");
    expect(warnings).toContainEqual(
      expect.objectContaining({ code: "unsupported-feature", sheet: "Raw" }),
    );
  });

  it.each([false, true])("round-trips table sort state nested in autofilter=%s", async (nested) => {
    const sort =
      '<sortState ref="A2:A3" caseSensitive="1" columnSort="0" sortMethod="stroke"><sortCondition ref="A2:A3" descending="1" sortBy="value" customList="Low,Medium,High"/></sortState>';
    const { table, again } = await reimported(
      rule_table(nested ? `<autoFilter ref="A1:A3">${sort}</autoFilter>` : sort),
    );
    expect(nested ? table?.autoFilter?.children[0] : table?.sortState).toMatchObject({
      name: "sortState",
      attributes: { ref: "A2:A3", caseSensitive: "1", columnSort: "0", sortMethod: "stroke" },
      children: [
        { name: "sortCondition", attributes: { customList: "Low,Medium,High", descending: "1" } },
      ],
    });
    expect(again).toEqual(table);
  });

  it("round-trips calculated-column and custom totals formulas including array rules", async () => {
    const { table, again } = await reimported(
      rule_table(
        "",
        '<calculatedColumnFormula array="1">IF([@Amount]&gt;0,[@Amount]*2,0)</calculatedColumnFormula><totalsRowFormula array="1">A2:A3*2</totalsRowFormula>',
        ' totalsRowFunction="custom"',
      ),
      { rows: totals_cell_row('<f t="array" ref="A4">A2:A3*2</f>') },
    );
    const column = table?.columns[0];
    expect(column).toMatchObject({
      totalsRowFunction: "custom",
      calculatedColumnFormula: {
        name: "calculatedColumnFormula",
        attributes: { array: "1" },
        text: "IF([@Amount]>0,[@Amount]*2,0)",
      },
      totalsRowFormula: {
        name: "totalsRowFormula",
        attributes: { array: "1" },
        text: "A2:A3*2",
      },
    });
    expect(again?.columns[0]).toEqual(column);
  });

  it.each<[WorkbookTableTotalsFunction, number]>([
    ["average", 101],
    ["countNums", 102],
    ["count", 103],
    ["max", 104],
    ["min", 105],
    ["stdDev", 107],
    ["sum", 109],
    ["var", 110],
  ])("round-trips native totals-row aggregate %s", async (aggregate, code) => {
    const { table, saved } = await reimported(
      rule_table("", "", ` totalsRowFunction="${aggregate}"`),
      { rows: totals_cell_row(`<f>SUBTOTAL(${code},Sales[Amount])</f>`) },
    );
    expect(table?.columns[0]?.totalsRowFunction).toBe(aggregate);
    expect(saved).toContain(`totalsRowFunction="${aggregate}"`);
  });

  // Excel refuses to open a file whose table part and totals-row cell disagree. For formulas
  // and text these are the forms it writes itself; it keeps any other value under a function.
  it.each<[string, CellValue | null, string, string, readonly string[]]>([
    [
      "a listed function",
      formula("=SUBTOTAL(104,T[x])"),
      ' totalsRowFunction="max"',
      "SUBTOTAL(104,T[x])",
      [],
    ],
    [
      "a function outside the list",
      formula("=SUBTOTAL(9,T[x])"),
      ' totalsRowFunction="custom"><totalsRowFormula>SUBTOTAL(9,T[x])</totalsRowFormula>',
      "SUBTOTAL(9,T[x])",
      [],
    ],
    [
      "another formula",
      formula('=SUM(T[x])&" kg"'),
      ' totalsRowFunction="custom"><totalsRowFormula>SUM(T[x])&amp;&quot; kg&quot;</totalsRowFormula>',
      "SUM(T[x])&amp;&quot; kg&quot;",
      [],
    ],
    [
      "an array formula",
      formula("=A2:A3*2"),
      ' totalsRowFunction="custom"><totalsRowFormula array="1">A2:A3*2</totalsRowFormula>',
      "A2:A3*2",
      [],
    ],
    [
      "text",
      { kind: "literal", value: "a &\nb" },
      ' totalsRowLabel="a &amp;_x000A_b"',
      "a &amp;&#10;b",
      [],
    ],
    ["a number", { kind: "literal", value: 5 }, ' totalsRowFunction="sum"', "<v>5</v>", []],
    ["a boolean", { kind: "literal", value: true }, ' totalsRowFunction="sum"', "<v>1</v>", []],
    [
      "an error value",
      { kind: "error", error: "#N/A" },
      ' totalsRowFunction="sum"',
      "<v>#N/A</v>",
      [],
    ],
    [
      "a formula Excel refuses",
      formula("=SUM("),
      ' totalsRowFunction="sum"',
      "<v>#VALUE!</v>",
      ["formula-loss"],
    ],
    ["nothing", null, "", "", []],
  ])(
    "declares a totals-row cell that holds %s, whatever the table stored",
    async (_name, value, declared, written, expected_warnings) => {
      const { warnings, onWarning: on_warning } = collectWarnings();
      const bytes = await backend.toXlsxWorkbook(
        book([
          sheet("s", "Data", [["x"], [1], [2], [value]], {
            columns: [{ key: "x", header: "x", width: 80, numberFormat: "0.00" }],
            tables: [
              {
                id: "t",
                name: "T",
                range: range("s", 0, 0, 3, 0),
                columns: [{ id: "c", name: "x", totalsRowLabel: "Old", totalsRowFunction: "sum" }],
                headerRow: true,
                totalsRow: true,
              },
            ],
          }),
        ]),
        { onWarning: on_warning },
      );
      const part = partText(bytes, TABLE_PART);
      const column = /<tableColumn id="1" name="x"(.*?)<\/tableColumn>/su.exec(part)?.[1];
      expect(column).toBe(declared.includes("><") ? declared : `${declared}>`);
      const worksheet_part = "xl/worksheets/sheet1.xml";
      const cell = /<c r="A4"[^>]*>(.*?)<\/c>/su.exec(partText(bytes, worksheet_part))?.[1] ?? "";
      const cell_formula = /<f[^>]*>(.*?)<\/f>/su.exec(cell)?.[1];
      expect(cellTexts(bytes, worksheet_part).get("A4") ?? cell_formula ?? cell).toBe(written);
      expect(warnings.map(({ code }): string => code)).toEqual([...expected_warnings]);
    },
  );

  it("writes the table references of a table as Excel saves them, and reads them back as it shows them", async () => {
    const name = "Price [net]";
    const cells = [
      ["Qty", name, formula("=SUM(T)")],
      [2, 5, formula("=T[@Qty]*T[@[Price '[net']]]")],
      [3, formula("=[@Qty]*2"), formula("=SUM(T[[#Data],[Qty]:[Price '[net']]])")],
      ["Total", formula("=SUBTOTAL(109,[Price '[net']])")],
    ];
    const source = book([
      sheet("s", "Data", cells, {
        tables: [
          {
            id: "t",
            name: "T",
            range: range("s", 0, 0, 3, 1),
            columns: [
              { id: "q", name: "Qty" },
              { id: "p", name },
            ],
            headerRow: true,
            totalsRow: true,
          },
        ],
      }),
    ]);
    const bytes = await backend.toXlsxWorkbook(source);
    const worksheet_xml = partText(bytes, "xl/worksheets/sheet1.xml");
    expect([...worksheet_xml.matchAll(/<f[^>]*>(.*?)<\/f>/gsu)].map((match) => match[1])).toEqual([
      "SUM(T[])",
      "T[[#This Row],[Qty]]*T[[#This Row],[Price '[net']]]",
      "T[[#This Row],[Qty]]*2",
      "SUM(T[[#Data],[Qty]:[Price '[net']]])",
      "SUBTOTAL(109,T[Price '[net']])",
    ]);
    expect(partText(bytes, TABLE_PART)).toContain(' name="Price [net]" totalsRowFunction="sum"');
    const again = await backend.fromXlsxWorkbook(withoutSidecar(bytes));
    expect(sheetAt(again).tables?.[0]?.columns[1]?.name).toBe(name);
    expect(valuesOf(again).filter(({ kind }) => kind === "formula")).toEqual(
      cells.flat().filter((cell) => typeof cell === "object"),
    );
  });

  it("keeps a line break in a header, which Excel compares with the header cell", async () => {
    const name = "Unit\nprice";
    const bytes = await backend.toXlsxWorkbook(
      book([
        sheet("s", "Data", [[name], [1]], {
          tables: [
            {
              id: "t",
              name: "T",
              range: range("s", 0, 0, 1, 0),
              columns: [{ id: "c", name }],
              headerRow: true,
              totalsRow: false,
            },
          ],
        }),
      ]),
    );
    expect(partText(bytes, TABLE_PART)).toContain(' name="Unit_x000A_price"');
    const again = await backend.fromXlsxWorkbook(withoutSidecar(bytes));
    expect(sheetAt(again).tables?.[0]?.columns[0]?.name).toBe(name);
  });

  it("reads back a totals-row text longer than a name may be", async () => {
    const text = "n".repeat(300);
    const { table, warnings } = await reimported(rule_table("", "", ` totalsRowLabel="${text}"`), {
      rows: `<row r="1"><c r="A1" t="inlineStr"><is><t>Amount</t></is></c></row><row r="4"><c r="A4" t="inlineStr"><is><t>${text}</t></is></c></row>`,
    });
    expect(table?.columns[0]?.totalsRowLabel).toBe(text);
    expect(warnings).toEqual([]);
  });

  it("remaps color filter and sort differential styles after worksheet rules register first", async () => {
    const options = {
      styles: stylesXml(
        `${BASE_STYLES_BODY}<dxfs count="2"><dxf><fill><patternFill><bgColor rgb="FFFF0000"/></patternFill></fill></dxf><dxf><font><color rgb="FF008000"/></font></dxf></dxfs>`,
      ),
      worksheetExtra:
        '<conditionalFormatting sqref="A2:A3"><cfRule type="expression" dxfId="1" priority="1"><formula>TRUE()</formula></cfRule></conditionalFormatting>',
    };
    const imported = await backend.fromXlsxWorkbook(
      native_table_package(
        rule_table(
          '<autoFilter ref="A1:A3"><filterColumn colId="0"><colorFilter dxfId="0" cellColor="1"/></filterColumn></autoFilter><sortState ref="A2:A3"><sortCondition ref="A2:A3" sortBy="cellColor" dxfId="0"/></sortState>',
        ),
        options,
      ),
    );
    const table = sheetAt(imported).tables?.[0];
    expect(table?.autoFilter?.children[0]?.children[0]?.differentialStyle).toEqual({
      fill: { solid: "#FF0000" },
    });
    const bytes = await backend.toXlsxWorkbook(imported);
    const saved = partText(bytes, TABLE_PART);
    expect(saved.match(/dxfId="1"/g)).toHaveLength(2);
    expect(partText(bytes, "xl/worksheets/sheet1.xml")).toContain('dxfId="0"');
    const again = await import_table(saved, { styles: partText(bytes, "xl/styles.xml") });
    expect(again?.autoFilter).toEqual(table?.autoFilter);
    expect(again?.sortState).toEqual(table?.sortState);
  });

  it("does not reactivate external-data formulas stored as calculated or totals rules", async () => {
    const { table, saved, warnings } = await reimported(
      rule_table(
        "",
        "<calculatedColumnFormula>'[private.xlsx]Sheet1'!A1</calculatedColumnFormula><totalsRowFormula>WEBSERVICE(&quot;https://example.com&quot;)</totalsRowFormula>",
        ' totalsRowFunction="custom"',
      ),
    );
    const column = table?.columns[0];
    expect([
      column?.calculatedColumnFormula,
      column?.totalsRowFormula,
      column?.totalsRowFunction,
    ]).toEqual([undefined, undefined, undefined]);
    expect(warnings.filter((warning) => warning.message.includes("was dropped"))).toHaveLength(2);
    expect(saved).not.toContain("private.xlsx");
    expect(saved).not.toContain("WEBSERVICE");
  });

  it("keeps formulas whose table columns have numeric or file-like names", async () => {
    const header = (ref: string, text: string) =>
      `<c r="${ref}" t="inlineStr"><is><t>${text}</t></is></c>`;
    const imported = await backend.fromXlsxWorkbook(
      native_table_package(
        `<table xmlns="${TRANSITIONAL_MAIN}" id="1" displayName="Sales" ref="A1:B3"><tableColumns count="2"><tableColumn id="1" name="2023"/><tableColumn id="2" name="report.xlsx"><calculatedColumnFormula>Sales[[#This Row],[2023]]+1</calculatedColumnFormula></tableColumn></tableColumns></table>`,
        {
          rows:
            `<row r="1">${header("A1", "2023")}${header("B1", "report.xlsx")}<c r="C1"><f>SUM(Sales[2023])</f></c><c r="D1"><f>[1]Data!A1</f></c></row>` +
            '<row r="2"><c r="A2"><v>5</v></c><c r="B2"><v>1</v></c><c r="C2"><f>SUM(Sales[report.xlsx])</f></c><c r="D2"><f>[Budget.xlsx]Data!A1</f></c></row>' +
            '<row r="3"><c r="A3"><v>7</v></c><c r="B3"><v>2</v></c><c r="C3"><f>Sales[[#Headers],[2023]]</f></c><c r="D3"><f>\'C:\\Books\\[Budget.xlsx]Data\'!A1</f></c></row>',
        },
      ),
    );
    const sources = ["=SUM(Sales[2023])", "=SUM(Sales[report.xlsx])", "=Sales[[#Headers],[2023]]"];
    expect(
      cellsOf(imported)
        .filter((cell) => cell.col >= 2)
        .map((cell) => cell.value),
    ).toEqual([
      formula(sources[0] ?? ""),
      { kind: "literal", value: "=[1]Data!A1" },
      formula(sources[1] ?? ""),
      formula("=[Budget.xlsx]Data!A1"),
      formula(sources[2] ?? ""),
      formula("='C:\\Books\\[Budget.xlsx]Data'!A1"),
    ]);
    const calculated = "Sales[[#This Row],[2023]]+1";
    expect(sheetAt(imported).tables?.[0]?.columns[1]?.calculatedColumnFormula?.text).toBe(
      calculated,
    );

    const bytes = await backend.toXlsxWorkbook(imported);
    const saved = partText(bytes, "xl/worksheets/sheet1.xml");
    for (const source of sources) expect(saved).toContain(`<f>${source.slice(1)}</f>`);
    expect(partText(bytes, TABLE_PART)).toContain(
      `<calculatedColumnFormula>${calculated}</calculatedColumnFormula>`,
    );
  });

  // The engine leaves such a table out. Only the grid of 0.8 still reads tables by itself.
  it("refuses a table that has the name of a defined name, as Excel does", async () => {
    const imported = backend.fromXlsxWorkbook(
      native_table_package(
        `<?xml version="1.0"?><table xmlns="${TRANSITIONAL_MAIN}" id="1" displayName="sales" ref="A1:A2"><tableColumns count="1"><tableColumn id="1" name="Amount"/></tableColumns></table>`,
        {
          workbookExtra:
            '<definedNames><definedName name="Sales">Raw!$A$1</definedName></definedNames>',
        },
      ),
    );

    await expect(imported).rejects.toThrow("Sales, because a table has the same name");
  });
});
