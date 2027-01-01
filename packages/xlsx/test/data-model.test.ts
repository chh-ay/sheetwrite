import { beforeAll, expect, it } from "bun:test";
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";

import {
  type Style,
  type DocumentOp,
  fromXlsxWorkbook,
  initSheetwrite,
  SheetwriteStore,
  type PivotDefinition,
  type PivotFilter,
  type PowerQueryCodec,
  type SavedQuery,
  type SnapshotCell,
  type TableRelationship,
  toXlsxWorkbook,
  type SheetSnapshot,
  type WorkbookSnapshot,
  type WorkbookTable,
} from "@sheetwrite/core";
import { OpenExcelModel, shownFormat } from "@sheetwrite/core/codec";
import { strFromU8, strToU8, unzipSync, zipSync } from "fflate";

import { sheetwriteWorkbookBackend, xlsxAddon } from "../src/index.js";
import { readExcelMeasures } from "../src/model/measure-import.js";
import { keptDataModelFresh } from "../src/preservation.js";
import { writeModelBackup } from "./model-backup.js";
import { modelFile, modelFiles } from "./model-rules.js";
import { packageProblems } from "./raw-opc.js";
import {
  book,
  cellTexts,
  cellsOf,
  collectWarnings,
  editParts,
  formula,
  partText,
  range,
  sheet,
  sheetAt,
  withoutSidecar,
} from "./workbook-fixtures.js";

beforeAll(async () => {
  await initSheetwrite({ addons: [xlsxAddon()] });
});

const table = (
  id: string,
  name: string,
  col: number,
  columns: [string, string][],
): WorkbookTable => ({
  id,
  name,
  range: range("data", 0, col, 2, col + 1),
  columns: columns.map(([column_id, column_name]) => ({ id: column_id, name: column_name })),
  headerRow: true,
  totalsRow: false,
});

function measures_in(part: Uint8Array | undefined) {
  return part && readExcelMeasures({ files: (isWanted) => modelFiles(part, isWanted) });
}

const orders_to_customers: TableRelationship = {
  id: "orders-customers",
  from: { table: "orders", column: "customer" },
  to: { table: "customers", column: "id" },
};

const by_region: PivotDefinition = {
  id: "by-region",
  name: "By region",
  source: {
    model: {
      table: "orders",
      fields: [
        { table: "customers", column: "region" },
        { table: "orders", column: "amount" },
      ],
    },
  },
  anchor: { row: 4, col: 0 },
  rows: [0],
  columns: [],
  values: [{ field: 1, aggregation: "SUM" }],
};

/**
 * Orders and Customers tables on Data, with `data_model` and `pivots` when given;
 * `customers_name` renames the Customers table.
 */
function authored(
  data_model?: WorkbookSnapshot["workbook"]["dataModel"],
  pivots: PivotDefinition[] = [],
  customers_name = "Customers",
): WorkbookSnapshot {
  return book(
    [
      sheet(
        "data",
        "Data",
        [
          ["Customer", "Amount", null, "ID", "Region"],
          [1, 10, null, 1, "East"],
          [2, 5, null, 2, "West"],
        ],
        {
          rowCount: 10,
          tables: [
            table("orders", "Orders", 0, [
              ["customer", "Customer"],
              ["amount", "Amount"],
            ]),
            table("customers", customers_name, 3, [
              ["id", "ID"],
              ["region", "Region"],
            ]),
          ],
          ...(pivots.length > 0 ? { pivots } : {}),
        },
      ),
    ],
    data_model ? { dataModel: data_model } : {},
  );
}

// Excel names (All) in the page field, and one chosen item too (recorded in Excel 16.0.20625).
it.each([
  ["(All)", undefined, "North", "[Customers].[Region].[All]"],
  ["(All) beside a blank", undefined, null, "[Customers].[Region].[All]"],
  ["a chosen item that is the only one", ["East"], "East", "[Customers].[Region].&amp;[East]"],
] as const)("keeps a model pivot's report filter at %s", async (_name, only, west, page) => {
  const filter: PivotFilter = only ? { field: 0, only: [...only] } : { field: 0 };
  const by_customer: PivotDefinition = {
    ...by_region,
    source: {
      model: {
        table: "orders",
        fields: [
          { table: "customers", column: "region" },
          { table: "orders", column: "amount" },
          { table: "orders", column: "customer" },
        ],
      },
    },
    rows: [2],
    filters: [filter],
  };
  const model = { relationships: [orders_to_customers] };
  const opened = await fromXlsxWorkbook(
    withoutSidecar(await toXlsxWorkbook(authored(model, [by_customer]))),
  );
  expect(sheetAt(opened).pivots?.[0]?.filters).toMatchObject([only ? { only: [...only] } : {}]);

  for (const { cells } of sheetAt(opened).cells) {
    for (const cell of cells) {
      if (cell.value.kind === "literal" && cell.value.value === "West") {
        cell.value = { kind: "literal", value: west };
      }
    }
  }
  const saved = partText(await toXlsxWorkbook(opened), "xl/pivotTables/pivotTable1.xml");
  expect(/<pageField [^>]*name="([^"]*)"/.exec(saved)?.[1]).toBe(page);
});

it("round-trips relationships, measures and model pivots through Sheetwrite metadata", async () => {
  const measure = { id: "total", name: "Total", table: "orders", formula: "=SUM(Orders[Amount])" };
  const { warnings, onWarning: on_warning } = collectWarnings();
  for (const data_model of [
    { relationships: [orders_to_customers], measures: [measure] },
    { relationships: [], measures: [measure] },
  ]) {
    const pivots = data_model.relationships.length > 0 ? [by_region] : [];
    const reopened = await fromXlsxWorkbook(
      await toXlsxWorkbook(authored(data_model, pivots), { onWarning: on_warning }),
    );
    expect(reopened.workbook.dataModel).toEqual(data_model);
    expect(sheetAt(reopened).pivots).toEqual(pivots.length > 0 ? pivots : undefined);
  }
  // The model pivot is written as a pivot over Excel's data model, and reopens as itself.
  expect(warnings).toEqual([]);
});

it("writes the data model as Excel's own, or keeps it in metadata when DAX cannot express it", async () => {
  const data = sheet(
    "data",
    "Data",
    [
      ["Customer", "Amount", null, "ID", "Region"],
      [1, 10, null, 1, "East"],
      [2, 5.5, null, 2, "West"],
    ],
    {
      tables: [
        table("orders", "Orders", 0, [
          ["customer", "Customer"],
          ["amount", "Amount"],
        ]),
        table("customers", "Customers", 3, [
          ["id", "ID"],
          ["region", "Region"],
        ]),
      ],
    },
  );
  for (const [formula, written] of [
    ['=CALCULATE(SUM(Orders[Amount]), Customers[Region]="West")', true],
    ["=DIVIDE(SUM(Orders[Amount]), COUNTROWS(Orders))", true],
    ["=CALCULATE(SUM(Orders[Amount]), DATEADD(Orders[Customer], -1, MONTH))", true],
    ['=TOTALYTD(SUM(Orders[Amount]), Orders[Customer], "6/30")', true],
    ["=SUMPRODUCT(Orders[Amount])", false],
  ] as const) {
    const measure = { id: "west", name: "West", table: "orders", formula };
    const data_model = { relationships: [orders_to_customers], measures: [measure] };
    const { warnings, onWarning: on_warning } = collectWarnings();
    const saved = await toXlsxWorkbook(book([data], { dataModel: data_model }), {
      onWarning: on_warning,
    });

    expect(packageProblems(saved)).toEqual([]);
    const workbook = partText(saved, "xl/workbook.xml");
    expect(workbook.includes("<x15:modelRelationship ")).toBe(written);
    expect(partText(saved, "[Content_Types].xml").includes("model+data")).toBe(written);
    expect(warnings.length > 0).toBe(!written);
    // Either way the model reopens from Sheetwrite's metadata.
    expect((await fromXlsxWorkbook(saved)).workbook.dataModel).toEqual(data_model);
  }
});

it("writes a model pivot as Excel's own, laid out from the model and showing its output until then", async () => {
  // Excel's pivot over the same model: page Customer 1, rows Region, its implicit Sum of Amount and a measure.
  const pivot: PivotDefinition = {
    ...by_region,
    source: {
      model: {
        table: "orders",
        fields: [
          ...("model" in by_region.source ? by_region.source.model.fields : []),
          { table: "orders", column: "customer" },
        ],
      },
    },
    anchor: { row: 4, col: 0 },
    values: [{ field: 1, aggregation: "SUM" }, { measure: "total" }],
    filters: [{ field: 2, only: [1] }],
  };
  const input = authored(
    {
      relationships: [orders_to_customers],
      measures: [{ id: "total", name: "Total", table: "orders", formula: "=SUM(Orders[Amount])" }],
    },
    [pivot],
  );
  const cells = [
    ["Customer", 1, null],
    [null, null, null],
    ["Region", "Sum of Amount", "Total"],
    ["East", 10, 10],
    ["Total", 10, 10],
  ];
  const { warnings, onWarning: on_warning } = collectWarnings();
  const saved = await sheetwriteWorkbookBackend.toXlsxWorkbook(
    input,
    { onWarning: on_warning },
    {
      pivotOutputs: [
        {
          sheet: "data",
          items: [
            {
              id: "by-region",
              cells,
              numberFormats: cells.map((row) => row.map(() => null)),
              // The report filter row, the blank row and the header row; then one label column.
              headerRows: 3,
              labelCols: 1,
              reportCols: 3,
            },
          ],
        },
      ],
    },
  );

  expect(warnings).toEqual([]);
  expect(packageProblems(saved)).toEqual([]);
  const cache = partText(saved, "xl/pivotCache/pivotCacheDefinition1.xml");
  expect(cache).toMatch(/<cacheSource type="external" connectionId="\d+"\/>/u);
  expect(cache).toContain('uniqueName="[Measures].[Sum of Amount]"');
  const table = partText(saved, "xl/pivotTables/pivotTable1.xml");
  expect(table).toContain('<location ref="A7:C9"');
  expect(table).toContain('name="[Orders].[Customer].&amp;[1]"');
  // Its layout as the output shows it, which Excel's GETPIVOTDATA reads until a refresh.
  expect(cache).toContain('<sharedItems count="1"><s v="East"/></sharedItems>');
  expect(table).toContain('<items count="1"><item x="0"/></items>');
  expect(table).toContain('<rowItems count="2"><i><x/></i><i t="grand"><x/></i></rowItems>');
  expect(table).toContain('<colItems count="2"><i><x/></i><i i="1"><x v="1"/></i></colItems>');
  // Until Excel lays the pivot out, and where the data model is not loaded, its output shows as cells.
  const texts = cellTexts(saved, "xl/worksheets/sheet1.xml");
  expect([texts.get("A5"), texts.get("A7")]).toEqual(["Customer", "Region"]);
  expect(partText(saved, "xl/worksheets/sheet1.xml")).toMatch(/<c r="C9"[^>]*><v>10<\/v>/u);

  const reopened = await sheetwriteWorkbookBackend.fromXlsxWorkbook(saved);
  expect(sheetAt(reopened).pivots).toEqual([
    { ...pivot, savedOutput: { rows: 5, cols: 3, cells: cells.flat() } },
  ]);
  expect(cellsOf(reopened).filter((cell) => cell.row >= 4)).toEqual([]);
});

it("writes the data model as Excel's own, or keeps it in metadata when DAX cannot express it", async () => {
  const data = sheet(
    "data",
    "Data",
    [
      ["Customer", "Amount", null, "ID", "Region"],
      [1, 10, null, 1, "East"],
      [2, 5.5, null, 2, "West"],
    ],
    {
      tables: [
        table("orders", "Orders", 0, [
          ["customer", "Customer"],
          ["amount", "Amount"],
        ]),
        table("customers", "Customers", 3, [
          ["id", "ID"],
          ["region", "Region"],
        ]),
      ],
    },
  );
  for (const [formula, written] of [
    ['=CALCULATE(SUM(Orders[Amount]), Customers[Region]="West")', true],
    ["=SUMPRODUCT(Orders[Amount])", false],
  ] as const) {
    const measure = { id: "west", name: "West", table: "orders", formula };
    const data_model = { relationships: [orders_to_customers], measures: [measure] };
    const { warnings, onWarning: on_warning } = collectWarnings();
    const saved = await toXlsxWorkbook(book([data], { dataModel: data_model }), {
      onWarning: on_warning,
    });

    expect(packageProblems(saved)).toEqual([]);
    const workbook = partText(saved, "xl/workbook.xml");
    expect(workbook.includes("<x15:modelRelationship ")).toBe(written);
    expect(partText(saved, "[Content_Types].xml").includes("model+data")).toBe(written);
    expect(warnings.length > 0).toBe(!written);
    // Either way the model reopens from Sheetwrite's metadata.
    expect((await fromXlsxWorkbook(saved)).workbook.dataModel).toEqual(data_model);
  }
});

it("spells GETPIVOTDATA over a model pivot in Excel's model names, and back in captions", async () => {
  const pivot: PivotDefinition = {
    ...by_region,
    values: [{ field: 1, aggregation: "SUM" }, { measure: "total" }],
  };
  const input = authored(
    {
      relationships: [orders_to_customers],
      measures: [{ id: "total", name: "Total", table: "orders", formula: "=SUM(Orders[Amount])" }],
    },
    [pivot],
  );
  const report = sheet(
    "report",
    "Report",
    [
      [formula('=GETPIVOTDATA("Total",Data!$A$5,"Region","East")')],
      [formula('=GETPIVOTDATA("Sum of Amount",Data!$A$5)')],
      [formula('=GETPIVOTDATA("Amount",Data!$A$5,"Region","West")')],
      // A call that names no model pivot stays as written.
      [formula('=GETPIVOTDATA("Total",Data!$H$1,"Region","East")')],
    ],
    { order: 1 },
  );
  const { warnings, onWarning: on_warning } = collectWarnings();
  const saved = await toXlsxWorkbook(
    { ...input, sheets: [...input.sheets, report] },
    { onWarning: on_warning },
  );
  expect(warnings).toEqual([]);

  // Excel shows #REF! for captions over a pivot on the data model.
  const xml = partText(saved, "xl/worksheets/sheet2.xml");
  const formulas = [...xml.matchAll(/<f>([^<]*)<\/f>/gu)].map((match) => match[1]);
  expect(formulas).toEqual([
    "GETPIVOTDATA(&quot;[Measures].[Total]&quot;,Data!$A$5,&quot;[Customers].[Region]&quot;,&quot;[Customers].[Region].&amp;[East]&quot;)",
    "GETPIVOTDATA(&quot;[Measures].[Sum of Amount]&quot;,Data!$A$5)",
    "GETPIVOTDATA(&quot;[Measures].[Sum of Amount]&quot;,Data!$A$5,&quot;[Customers].[Region]&quot;,&quot;[Customers].[Region].&amp;[West]&quot;)",
    "GETPIVOTDATA(&quot;Total&quot;,Data!$H$1,&quot;Region&quot;,&quot;East&quot;)",
  ]);

  const reopened = await fromXlsxWorkbook(saved);
  expect(cellsOf(reopened, 1).map((cell) => cell.value)).toEqual([
    formula('=GETPIVOTDATA("Total",Data!$A$5,"Region","East")'),
    formula('=GETPIVOTDATA("Sum of Amount",Data!$A$5)'),
    formula('=GETPIVOTDATA("Sum of Amount",Data!$A$5,"Region","West")'),
    formula('=GETPIVOTDATA("Total",Data!$H$1,"Region","East")'),
  ]);
});

it("writes a model pivot's current output as cells, and reopens it as the pivot", async () => {
  const pivot: PivotDefinition = {
    ...by_region,
    values: [{ field: 1, aggregation: "SUM", numberFormat: "0.00" }, { measure: "share" }],
  };
  const input = authored(
    {
      relationships: [orders_to_customers],
      measures: [{ id: "share", name: "Share", table: "orders", formula: "=SUM(Orders[Amount])" }],
    },
    [pivot],
  );
  // The total row was formatted before the pivot filled it: its cells hold a style and no value.
  const formatted = (col_offset: number, style: Style): SnapshotCell => ({
    rowOffset: 0,
    colOffset: col_offset,
    value: { kind: "literal", value: null },
    style,
  });
  sheetAt(input).cells.push({
    startRow: 6,
    startCol: 1,
    rowCount: 1,
    colCount: 2,
    cells: [
      formatted(0, { numberFormat: { code: "#,##0" } }),
      formatted(1, { numberFormat: { code: "$#,##0" }, font: { bold: true } }),
    ],
  });
  // What core computes for the pivot: a header row, one region and the total.
  const pivot_outputs = [
    {
      sheet: "data",
      items: [
        {
          id: "by-region",
          cells: [
            ["Region", "Sum of Amount", "Share"],
            ["North", 7, 7],
            ["Total", 7, 7],
          ],
          numberFormats: [
            [null, null, null],
            [null, "0.00", null],
            [null, "0.00", null],
          ],
        },
      ],
    },
  ];
  const { warnings, onWarning: on_warning } = collectWarnings();
  const saved = await sheetwriteWorkbookBackend.toXlsxWorkbook(
    input,
    { onWarning: on_warning },
    { pivotOutputs: pivot_outputs },
  );

  const xml = partText(saved, "xl/worksheets/sheet1.xml");
  const texts = cellTexts(saved, "xl/worksheets/sheet1.xml");
  expect(texts.get("A5")).toBe("Region");
  expect(texts.get("A7")).toBe("Total");
  // The Sum value keeps its field's number format (0.00 is Excel's built-in 2); the measure is General.
  // The text columns are General, so style 1 is the Sum value's 0.00.
  expect(partText(saved, "xl/styles.xml")).toMatch(/<xf numFmtId="2"/u);
  expect(xml).toMatch(/<c r="B6" s="1"><v>7<\/v><\/c>/u);
  expect(xml).toMatch(/<c r="C6"><v>7<\/v><\/c>/u);
  expect(warnings.map((warning) => warning.message)).toEqual([
    expect.stringContaining("Pivot table By region was not written as a native pivot"),
  ]);
  // Excel repairs a worksheet that writes one cell twice, so an output cell over a formatted
  // cell is one record: the field's number format wins, the cell's other formatting stays.
  expect(packageProblems(saved)).toEqual([]);
  const plain = await sheetwriteWorkbookBackend.fromXlsxWorkbook(withoutSidecar(saved));
  // Without the sidecar, a column takes the number format that all its formatted cells share.
  const columns = sheetAt(plain).columns;
  expect(
    cellsOf(plain)
      .filter((cell) => cell.row === 6 && cell.col > 0)
      .map((cell) => [
        cell.col,
        cell.value,
        shownFormat(cell.style ?? null, columns[cell.col], {}),
      ]),
  ).toEqual([
    [1, { kind: "literal", value: 7 }, { numberFormat: { code: "0.00" } }],
    [2, { kind: "literal", value: 7 }, { numberFormat: { code: "$#,##0" }, font: { bold: true } }],
  ]);

  // Sheetwrite reopens the live pivot; its output cells are not user values.
  const reopened = await sheetwriteWorkbookBackend.fromXlsxWorkbook(saved);
  expect(sheetAt(reopened).pivots).toEqual([
    {
      ...pivot,
      savedOutput: {
        rows: 3,
        cols: 3,
        cells: ["Region", "Sum of Amount", "Share", "North", 7, 7, "Total", 7, 7],
      },
    },
  ]);
  expect(cellsOf(reopened).filter((cell) => cell.row >= 4)).toEqual([]);
});

it("keeps a cell another application changed inside a kept pivot's output", async () => {
  const pivot: PivotDefinition = {
    ...by_region,
    source: { model: { table: "orders", fields: [{ table: "orders", column: "amount" }] } },
    rows: [],
    values: [{ field: 0, aggregation: "SUM" }],
  };
  const pivot_outputs = [
    {
      sheet: "data",
      items: [
        { id: "by-region", cells: [["Sum of Amount"], [7]], numberFormats: [[null], [null]] },
      ],
    },
  ];
  const saved = await sheetwriteWorkbookBackend.toXlsxWorkbook(
    authored(undefined, [pivot]),
    {},
    { pivotOutputs: pivot_outputs },
  );
  // Excel saves 9 over the value 7.
  const edited = editParts(saved, {
    "xl/worksheets/sheet1.xml": (xml) => xml.replace(/(<c r="A6"[^>]*><v>)7(<\/v>)/u, "$19$2"),
  });

  const reopened = await sheetwriteWorkbookBackend.fromXlsxWorkbook(edited);
  expect(
    cellsOf(reopened)
      .filter((cell) => cell.row >= 4)
      .map((cell) => [cell.row, cell.value]),
  ).toEqual([[5, { kind: "literal", value: 9 }]]);
});

const DATA_MODEL_EXTENSION = `<extLst><ext uri="{FCE2AD5D-F65C-4FA6-A056-5C36A1767C68}" xmlns:x15="http://schemas.microsoft.com/office/spreadsheetml/2010/11/main"><x15:dataModel><x15:modelTables><x15:modelTable id="Orders-1" name="Orders" connection="WorksheetConnection_Orders"/><x15:modelTable id="Clients-2" name="Clients" connection="WorksheetConnection_Customers"/><x15:modelTable id="Calendar-3" name="Calendar" connection="ThisWorkbookDataModel"/></x15:modelTables><x15:modelRelationships><x15:modelRelationship fromTable="Orders" fromColumn="Customer" toTable="Clients" toColumn="ID"/><x15:modelRelationship fromTable="Orders" fromColumn="Amount" toTable="Clients" toColumn="Region"/><x15:modelRelationship fromTable="Orders" fromColumn="Customer" toTable="Calendar" toColumn="Date"/></x15:modelRelationships></x15:dataModel></ext></extLst>`;

const connection = (name: string, source: string, id: number) =>
  `<connection id="${id}" name="${name}" type="102" refreshedVersion="6" minRefreshableVersion="5"><extLst><ext uri="{DE250136-89BD-433C-8126-D09CA5730AF9}" xmlns:x15="http://schemas.microsoft.com/office/spreadsheetml/2010/11/main"><x15:connection id=""><x15:rangePr sourceName="${source}"/></x15:connection></ext></extLst></connection>`;

it("finds the worksheet tables of Excel's data model through their connections", async () => {
  const model = { relationships: [orders_to_customers] };
  for (const [table_name, source_name] of [
    // Excel names a table it added to the model by a hidden defined name.
    ["Customers", "_xlcn.WorksheetConnection_Customers"],
    ["Customers", "Customers"],
    ["\u00C4rzte", "A\u0308RZTE"],
  ] as const) {
    const saved = editParts(await toXlsxWorkbook(authored(model, [], table_name)), {
      "xl/connections.xml": (xml) =>
        xml.replace(
          `sourceName="_xlcn.WorksheetConnection_${table_name}"`,
          `sourceName="${source_name}"`,
        ),
    });
    const reopened = await fromXlsxWorkbook(saved);
    expect(reopened.workbook.dataModel).toEqual(model);
  }
});

it("keeps a data model that has only a hierarchy", async () => {
  const model = {
    relationships: [],
    hierarchies: [{ id: "place", name: "Place", table: "customers", levels: ["region", "id"] }],
  };
  const reopened = await fromXlsxWorkbook(await toXlsxWorkbook(authored(model)));
  expect(reopened.workbook.dataModel).toEqual(model);
});

it("takes the relationships that Excel's model has, with the ids that Sheetwrite saved", async () => {
  const measure = { id: "total", name: "Total", table: "orders", formula: "=SUM(Orders[Amount])" };
  const only_measure = { relationships: [], measures: [measure] };
  const both = { relationships: [orders_to_customers], measures: [measure] };
  const made_in_excel = {
    ...both,
    relationships: [{ ...orders_to_customers, id: "relationship-1" }],
  };
  const buyers = {
    id: "buyers",
    name: "Buyers",
    table: "customers",
    formula: "=COUNTROWS(Customers)",
  };
  const deleted_in_excel = { relationships: [], measures: [measure, buyers] };
  for (const { excel, saved, expected } of [
    { excel: both, saved: only_measure, expected: made_in_excel },
    { excel: both, saved: both, expected: both },
    {
      excel: deleted_in_excel,
      saved: { ...both, measures: [measure, buyers] },
      expected: deleted_in_excel,
    },
    // Excel's model never had the table Customers, so nobody deleted the relationship there.
    { excel: only_measure, saved: both, expected: both },
  ]) {
    const by_excel = unzipSync(await toXlsxWorkbook(authored(excel)));
    const from = (name: string) => by_excel[name] ?? new Uint8Array();
    const file = editParts(await toXlsxWorkbook(authored(saved)), {
      "xl/workbook.xml": strFromU8(from("xl/workbook.xml")),
      "xl/connections.xml": strFromU8(from("xl/connections.xml")),
      "xl/model/item.data": from("xl/model/item.data"),
    });
    expect((await fromXlsxWorkbook(file)).workbook.dataModel).toEqual(expected);
  }
});

it("imports the measures of Excel's model part, as far as the measure language evaluates them", async () => {
  // The MDX script of Excel's model ([MS-XLDM] 2.2.2): one command per measure.
  const commands = [
    "CALCULATE; \nCREATE MEMBER CURRENTCUBE.Measures.[__No measures defined] AS 1, VISIBLE = 0; ",
    "-- PowerPivot measures command (do not modify manually) --\n\n\nCREATE MEASURE 'Orders'[Total]=SUM(Orders[Amount]);\n",
    "-- PowerPivot measures command (do not modify manually) --\n\n\nCREATE MEASURE 'Clients'[East total]=CALCULATE([Total], 'Clients'[Region]=\"East\");\n",
    // A measure Excel made for a pivot's summary belongs to that pivot.
    "-- Excel measure command (do not modify manually) --\n\n\nCREATE MEASURE [Model].'Orders'[Sum of Amount]=SUM('Orders'[Amount]);\n",
    "-- PowerPivot measures command (do not modify manually) --\n\n\nCREATE MEASURE 'Orders'[Picked]=SELECTEDVALUE(Orders[Amount]);\n",
  ];
  const escaped = (text: string) =>
    text
      .replaceAll("&", "&amp;")
      .replaceAll("<", "&lt;")
      .replaceAll(">", "&gt;")
      .replaceAll('"', "&quot;");
  const script = `<MdxScript><Commands>${commands.map((text) => `<Command><Text>${escaped(text)}</Text></Command>`).join("")}</Commands></MdxScript>`;
  const cube = "4D1B1E83-0D43-4F41-8C3B-0E3F1A2B3C4D.0.db\\Model.0.cub";
  const item_data = writeModelBackup({
    databaseId: "4D1B1E83-0D43-4F41-8C3B-0E3F1A2B3C4D",
    partitions: [],
    groups: [
      {
        objectClass: 8,
        id: "MdxScript",
        name: "MdxScript",
        objectVersion: 0,
        folder: cube,
        objectId: "9C0D1E2F-3A4B-4C5D-8E6F-7A8B9C0D1E2F",
        files: [
          { path: `${cube}\\MdxScript.0.scr.xml`, content: new TextEncoder().encode(script) },
        ],
      },
    ],
  });
  // Sheetwrite saved Total doubled; Excel's edit wins and the measure keeps its ID.
  const saved_model = {
    relationships: [orders_to_customers],
    measures: [{ id: "total", name: "Total", table: "orders", formula: "=SUM(Orders[Amount])*2" }],
  };
  const saved = editParts(await toXlsxWorkbook(authored(saved_model)), {
    "xl/workbook.xml": (xml) =>
      xml
        .replace(/<definedNames>.*<\/definedNames>/su, "")
        .replace(/<extLst>.*<\/extLst>/su, "")
        .replace("</workbook>", `${DATA_MODEL_EXTENSION}</workbook>`),
    "xl/connections.xml": `<?xml version="1.0" encoding="UTF-8" standalone="yes"?><connections xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">${connection("WorksheetConnection_Orders", "Orders", 1)}${connection("WorksheetConnection_Customers", "Customers", 2)}</connections>`,
    "xl/model/item.data": item_data,
  });
  const { warnings, onWarning: on_warning } = collectWarnings();
  const reopened = await fromXlsxWorkbook(withoutSidecar(saved), { onWarning: on_warning });

  // The model table Clients is the worksheet table Customers.
  const table_names = new Map(
    (sheetAt(reopened).tables ?? []).map((table) => [table.id, table.name]),
  );
  expect(
    reopened.workbook.dataModel?.measures?.map(({ table, ...measure }) => ({
      ...measure,
      table: table_names.get(table),
    })),
  ).toEqual([
    { id: "measure-1", name: "Total", table: "Orders", formula: "=SUM(Orders[Amount])" },
    {
      id: "measure-2",
      name: "East total",
      table: "Customers",
      formula: '=CALCULATE([Total], Customers[Region]="East")',
    },
  ]);
  expect(warnings.map((warning) => warning.message)).toContain(
    "The measure Picked uses the function SELECTEDVALUE, which isn't available here, so it was left out.",
  );

  const with_metadata = await fromXlsxWorkbook(saved);
  expect(with_metadata.workbook.dataModel?.measures?.[0]).toEqual({
    id: "total",
    name: "Total",
    table: "orders",
    formula: "=SUM(Orders[Amount])",
  });
});

it("names the relationship to a column called ID `ID_`, as Excel does", async () => {
  // Excel 16.0.20625 adds `_` to the attribute relationship of a column whose name Analysis
  // Services reserves for a member property (ID, Key, Name, Unique_Name, Member_Name, …);
  // under the bare name Excel refuses to refresh the model: "'ID' is one of the reserved words".
  const saved = await toXlsxWorkbook(authored({ relationships: [orders_to_customers] }));
  const item_data = unzipSync(saved)["xl/model/item.data"];
  if (!item_data) throw new Error("the export wrote no data model");
  const customers = modelFile(item_data, (path) => /\\Customers\.\d+\.dim\.xml$/u.test(path));
  if (!customers) throw new Error("the data model has no Customers dimension");
  const relationships = [
    ...new TextDecoder()
      .decode(customers)
      .matchAll(
        /<AttributeRelationship><AttributeID>([^<]*)<\/AttributeID><Name>([^<]*)<\/Name>/gu,
      ),
  ].map(([, attribute, name]) => [attribute, name]);
  expect(relationships).toContainEqual(["ID", "ID_"]);
  expect(relationships).toContainEqual(["Region", "Region"]);
});

it("writes an inactive relationship as Excel does, and reads it back from Excel's model part", async () => {
  // Excel 16.0.20625 lists only active relationships in workbook.xml; an inactive one is in
  // item.data's table definitions, and no measure group refers to it.
  const inactive: TableRelationship = { ...orders_to_customers, active: false };
  const data_model = {
    relationships: [inactive],
    measures: [
      {
        id: "by-customer",
        name: "By customer",
        table: "orders",
        formula:
          "=CALCULATE(SUM(Orders[Amount]), USERELATIONSHIP(Orders[Customer], Customers[ID]))",
      },
    ],
  };
  const { warnings, onWarning: on_warning } = collectWarnings();
  const saved = await toXlsxWorkbook(authored(data_model), { onWarning: on_warning });

  expect(warnings).toEqual([]);
  expect(packageProblems(saved)).toEqual([]);
  expect(partText(saved, "[Content_Types].xml").includes("model+data")).toBe(true);
  expect(partText(saved, "xl/workbook.xml").includes("<x15:modelRelationship ")).toBe(false);

  const from_excel = await fromXlsxWorkbook(withoutSidecar(saved));
  // Without Sheetwrite's metadata the tables have new IDs; compare by name.
  const tables = sheetAt(from_excel).tables ?? [];
  const named = ({ table, column }: TableRelationship["from"]) => {
    const found = tables.find((candidate) => candidate.id === table);
    return `${found?.name}[${found?.columns.find((entry) => entry.id === column)?.name}]`;
  };
  expect(
    from_excel.workbook.dataModel?.relationships.map((relationship) => ({
      id: relationship.id,
      from: named(relationship.from),
      to: named(relationship.to),
      active: relationship.active,
    })),
  ).toEqual([
    { id: "relationship-1", from: "Orders[Customer]", to: "Customers[ID]", active: false },
  ]);
  expect(from_excel.workbook.dataModel?.measures?.[0]?.formula).toBe(
    data_model.measures[0]?.formula,
  );
  expect((await fromXlsxWorkbook(saved)).workbook.dataModel).toEqual(data_model);
});

it("writes a date table as Excel's model keeps one, and reads the mark back from it", async () => {
  // Excel 16.0.20625 keeps a marked date table as a dimension of type Time whose date column is
  // the attribute of type Date, and opens such a file with the table marked.
  const data_model = {
    relationships: [orders_to_customers],
    dateTables: [{ table: "customers", column: "id" }],
  };
  const dated = (snapshot: WorkbookSnapshot): WorkbookSnapshot => {
    const data = sheetAt(snapshot);
    data.columns = data.columns.map((column, index) =>
      index === 0 || index === 3 ? { ...column, numberFormat: "yyyy-mm-dd" } : column,
    );
    return snapshot;
  };
  const { warnings, onWarning: on_warning } = collectWarnings();
  const saved = await toXlsxWorkbook(dated(authored(data_model)), { onWarning: on_warning });

  expect(warnings).toEqual([]);
  const item_data = unzipSync(saved)["xl/model/item.data"];
  if (!item_data) throw new Error("the export wrote no data model");
  const customers = modelFile(item_data, (path) => /\\Customers\.\d+\.dim\.xml$/u.test(path));
  const xml = new TextDecoder().decode(customers);
  expect(xml).toContain("<MiningModelID/><Type>Time</Type>");
  expect(xml).toMatch(/<Attribute><Name>ID<\/Name>[\s\S]*?<Type>Date<\/Type>/u);

  const from_excel = await fromXlsxWorkbook(withoutSidecar(saved));
  const tables = sheetAt(from_excel).tables ?? [];
  expect(
    from_excel.workbook.dataModel?.dateTables?.map(({ table, column }) => {
      const found = tables.find((candidate) => candidate.id === table);
      return `${found?.name}[${found?.columns.find((entry) => entry.id === column)?.name}]`;
    }),
  ).toEqual(["Customers[ID]"]);
  expect((await fromXlsxWorkbook(saved)).workbook.dataModel).toEqual(data_model);

  // Excel marks only a column of dates; without date formats the model stays in metadata.
  await toXlsxWorkbook(authored(data_model), { onWarning: on_warning });
  expect(warnings.map((warning) => warning.message).join("\n")).toContain(
    "Customers[ID] marks a date table and doesn't hold only dates",
  );
});

it("writes a calculated column as Excel's model keeps one, and reads it back from it", async () => {
  // Excel 16.0.20625 keeps a calculated column as an attribute whose key binds to its DAX
  // expression and that names the type of its values, with its values stored as any column's,
  // and a table column flagged 3073. Without the type, its model holds the column as needing a
  // recalculation, and a measure over it fails until a refresh.
  const data_model = {
    relationships: [orders_to_customers],
    calculatedColumns: [{ id: "double", table: "orders", name: "Double", formula: "=[Amount]*2" }],
  };
  const by_double: PivotDefinition = {
    ...by_region,
    id: "by-double",
    source: {
      model: {
        table: "orders",
        fields: [
          { table: "orders", column: "double" },
          { table: "orders", column: "amount" },
        ],
      },
    },
  };
  const values = new Map([["double", [20, 10]]]);
  const { warnings, onWarning: on_warning } = collectWarnings();
  const saved = await sheetwriteWorkbookBackend.toXlsxWorkbook(
    authored(data_model, [by_double]),
    { onWarning: on_warning },
    { calculatedColumns: values },
  );

  expect(warnings).toEqual([]);
  expect(packageProblems(saved)).toEqual([]);
  const item_data = unzipSync(saved)["xl/model/item.data"];
  if (!item_data) throw new Error("the export wrote no data model");
  const orders = new TextDecoder().decode(
    modelFile(item_data, (path) => /\\Orders\.\d+\.dim\.xml$/u.test(path)),
  );
  expect(orders).toMatch(
    /<Attribute><Name>Double<\/Name>[\s\S]*?<ddl200:InferredDatatype>BigInt<\/ddl200:InferredDatatype><KeyColumns><KeyColumn><DataType>Empty<\/DataType>[\s\S]*?<Source xsi:type="ddl200_200:ExpressionBinding"><Expression>\[Amount\]\*2<\/Expression><\/Source><\/KeyColumn>/u,
  );
  const table_store = new TextDecoder().decode(
    modelFile(item_data, (path) => path.endsWith("\\Orders.0.tbl.xml")),
  );
  expect(table_store).toContain(
    '<XMObject class="XMRawColumn" name="Double" ProviderVersion="1"><Properties><Settings xsi:type="xsd:long">3073</Settings>',
  );
  // A pivot grouped by the calculated column is Excel's own.
  expect(partText(saved, "xl/pivotCache/pivotCacheDefinition1.xml")).toContain("[Orders].[Double]");

  const from_excel = await sheetwriteWorkbookBackend.fromXlsxWorkbook(withoutSidecar(saved));
  const orders_table = sheetAt(from_excel).tables?.find((entry) => entry.name === "Orders");
  expect(from_excel.workbook.dataModel?.calculatedColumns).toEqual([
    {
      id: "calculated-column-1",
      table: orders_table?.id ?? "",
      name: "Double",
      formula: "=[Amount]*2",
    },
  ]);
  expect((await fromXlsxWorkbook(saved)).workbook.dataModel).toEqual(data_model);

  // Exported from a store, the engine computes the values.
  const store = SheetwriteStore.fromSnapshot(authored(data_model));
  const from_store = unzipSync(await toXlsxWorkbook(store))["xl/model/item.data"];
  if (!from_store) throw new Error("the store's export wrote no data model");
  const dictionary = modelFile(from_store, (path) => path.endsWith("\\0.Orders.Double.dictionary"));
  expect(dictionary?.length).toBeGreaterThan(0);
  store.dispose();

  // A snapshot has no values of the column, so the export calculates them.
  const of_snapshot = await toXlsxWorkbook(authored(data_model), { onWarning: on_warning });
  expect(unzipSync(of_snapshot)[MODEL_PART]).toEqual(from_store);
});

it("writes a hierarchy as Excel's model keeps one, and reads it back from it", async () => {
  // Excel keeps a hierarchy in its dimension and cube dimension, and its members, level by level,
  // in a `U$<table>$<hierarchy>` table store of four columns (Microsoft's Human Resources sample).
  const geography = {
    id: "geography",
    table: "customers",
    name: "Geography",
    levels: ["region", "id"],
  };
  const data_model = { relationships: [orders_to_customers], hierarchies: [geography] };
  const { warnings, onWarning: on_warning } = collectWarnings();
  const saved = await toXlsxWorkbook(authored(data_model), { onWarning: on_warning });

  expect(warnings).toEqual([]);
  expect(packageProblems(saved)).toEqual([]);
  const item_data = unzipSync(saved)["xl/model/item.data"];
  if (!item_data) throw new Error("the export wrote no data model");
  const text = (pattern: RegExp) =>
    new TextDecoder().decode(modelFile(item_data, (path) => pattern.test(path)));
  expect(text(/\\Customers\.\d+\.dim\.xml$/u)).toMatch(
    /<Hierarchies><Hierarchy><Name>Geography<\/Name>[\s\S]*?<Levels><Level><Name>Region<\/Name>[\s\S]*?<SourceAttributeID>Region<\/SourceAttributeID>[\s\S]*?<SourceAttributeID>ID<\/SourceAttributeID>/u,
  );
  expect(text(/\\Model\.\d+\.cub\.xml$/u)).toContain(
    "<Hierarchies><Hierarchy><HierarchyID>Geography</HierarchyID>",
  );
  expect(text(/\\Customers\.0\.tbl\.xml$/u)).toContain(
    "<TableStore>$Region$0$ID$2$</TableStore><TableName>U$Customers$Geography</TableName>",
  );
  // East and West, then customer 1 under East and customer 2 under West: each stored over its Min.
  const column = (name: string): number[] => {
    const file = modelFile(item_data, (path) =>
      path.endsWith(`\\0.U$Customers$Geography.${name}.0.idf`),
    );
    if (file === undefined) throw new Error(`no ${name} file`);
    return [...new Int32Array(file.slice(8).buffer).subarray(0, 4)];
  };
  expect(column("MULTI_LEVEL_ID")).toEqual([3, 4, 3, 4]);
  expect(column("PARENT_POS")).toEqual([0, 0, 1, 2]);
  expect(column("FIRST_CHILD_POS")).toEqual([3, 4, 0, 0]);
  expect(column("CHILD_COUNT")).toEqual([2, 2, 0, 0]);

  // Without Sheetwrite's metadata, the levels name the worksheet table's columns.
  const from_excel = await fromXlsxWorkbook(withoutSidecar(saved));
  const customers = sheetAt(from_excel).tables?.find((entry) => entry.name === "Customers");
  expect(
    from_excel.workbook.dataModel?.hierarchies?.map(({ id, table, name, levels }) => ({
      id,
      table: table === customers?.id ? "Customers" : table,
      name,
      levels: levels.map(
        (level) => customers?.columns.find((entry) => entry.id === level)?.name ?? level,
      ),
    })),
  ).toEqual([
    { id: "hierarchy-1", table: "Customers", name: "Geography", levels: ["Region", "ID"] },
  ]);
  expect((await fromXlsxWorkbook(saved)).workbook.dataModel).toEqual(data_model);

  // A name the store's level list cannot hold keeps the model in metadata.
  const dollar = { ...data_model, hierarchies: [{ ...geography, name: "Geo$" }] };
  await toXlsxWorkbook(authored(dollar), { onWarning: on_warning });
  expect(warnings.map((warning) => warning.message).join("\n")).toContain(
    "Geo$ has a dollar sign in its name",
  );
});

/** A saved query that fills the Orders table, and a codec that writes its section. */
const orders_query: SavedQuery = {
  id: "orders-query",
  name: "Orders",
  source: {
    kind: "host",
    sourceId: "orders",
    columns: [
      { id: "customer", name: "Customer", type: "number" },
      { id: "amount", name: "Amount", type: "number" },
    ],
  },
  steps: [],
  output: { table: "orders", tableName: "Orders", anchor: { sheet: "data", row: 0, col: 0 } },
};
const orders_codec: PowerQueryCodec = {
  encode: (queries) => ({
    section: "section Section1;\n\nshared Orders = #table({}, {});\n",
    members: queries.map((query) => query.name),
    losses: [],
  }),
  decode: () => ({ queries: [], unsupported: [] }),
};

it("loads the table a saved query fills into the model through the query, as Excel does, and again after a reopen", async () => {
  // Excel 16.0.20625 loads a query "to a table and to the Data Model" through a data source
  // that names the query's connection, its connection string encrypted with the model's key;
  // the worksheet table is filled from the model.
  const codec = orders_codec;
  const snapshot = authored({ relationships: [orders_to_customers] });
  const queried = { ...snapshot, workbook: { ...snapshot.workbook, queries: [orders_query] } };
  const { warnings, onWarning: on_warning } = collectWarnings();
  const saved = await sheetwriteWorkbookBackend.toXlsxWorkbook(queried, {
    onWarning: on_warning,
    powerQuery: codec,
  });

  expect(warnings).toEqual([]);
  expect(packageProblems(saved)).toEqual([]);
  const data_source_of = (bytes: Uint8Array) => {
    const item_data = unzipSync(bytes)[MODEL_PART];
    const definition = item_data && modelFile(item_data, (path) => path.endsWith(".ds.xml"));
    return /<ID>([^<]*)<\/ID>/u.exec(new TextDecoder().decode(definition))?.[1];
  };
  for (const bytes of [
    saved,
    // Reopened and written again, the queries' and the model's connections are written anew.
    await sheetwriteWorkbookBackend.toXlsxWorkbook(
      await sheetwriteWorkbookBackend.fromXlsxWorkbook(saved, { powerQuery: codec }),
      { onWarning: on_warning, powerQuery: codec },
    ),
  ]) {
    const connections = partText(bytes, "xl/connections.xml");
    expect(connections).toContain(
      `name="Query - Orders" description="Connection to the &apos;Orders&apos; query in the workbook." type="100" refreshedVersion="8" minRefreshableVersion="5"><extLst><ext uri="{DE250136-89BD-433C-8126-D09CA5730AF9}" xmlns:x15="http://schemas.microsoft.com/office/spreadsheetml/2010/11/main"><x15:connection id="${data_source_of(bytes)}"/>`,
    );
    // Customers stays a worksheet table of the model; Orders is the query's.
    expect(partText(bytes, "xl/workbook.xml")).toContain(
      '<x15:modelTable id="Orders" name="Orders" connection="Query - Orders"/>',
    );
    expect(connections).toContain('name="WorksheetConnection_Customers"');
    // The worksheet table is filled from the model table.
    const model_connection =
      /<connection id="(\d+)"[^>]*name="ModelConnection_Orders"[^>]*><dbPr connection="Data Model Connection" command="Orders" commandType="3"\/>/u.exec(
        connections,
      )?.[1];
    expect(model_connection).toBeDefined();
    const query_table = Object.entries(unzipSync(bytes)).find(([name]) =>
      name.startsWith("xl/queryTables/"),
    )?.[1];
    expect(new TextDecoder().decode(query_table)).toMatch(
      new RegExp(
        `connectionId="${model_connection}"[\\s\\S]*<x15:queryTable sourceDataName="Query - Orders"/>`,
        "u",
      ),
    );
  }
});

/**
 * The export of a workbook whose query `My People` fills a table and whose query Orders fills
 * a table and the model, after `edit` changed its connections and a new measure made the
 * export write the model and its connections anew. Without a codec the export can't write
 * the queries' connections from the saved queries.
 */
async function with_connections_written_anew(
  edit: (connections: string) => string,
  power_query?: PowerQueryCodec,
) {
  const people = {
    ...table("people", "People", 0, [
      ["name", "Name"],
      ["age", "Age"],
    ]),
    range: range("people", 0, 0, 2, 1),
  };
  const people_sheet = sheet(
    "people",
    "People",
    [
      ["Name", "Age"],
      ["Ann", 40],
      ["Bo", 30],
    ],
    { order: 1, rowCount: 10, tables: [people] },
  );
  const people_query: SavedQuery = {
    ...orders_query,
    id: "people-query",
    name: "My People",
    output: { table: "people", tableName: "People", anchor: { sheet: "people", row: 0, col: 0 } },
  };
  const snapshot = authored({ relationships: [orders_to_customers] });
  const with_queries = await sheetwriteWorkbookBackend.toXlsxWorkbook(
    {
      ...snapshot,
      sheets: [...snapshot.sheets, people_sheet],
      workbook: { ...snapshot.workbook, queries: [orders_query, people_query] },
    },
    { powerQuery: orders_codec },
  );

  const reopened = await sheetwriteWorkbookBackend.fromXlsxWorkbook(
    editParts(with_queries, { "xl/connections.xml": edit }),
    { powerQuery: orders_codec },
  );
  const { warnings, onWarning: on_warning } = collectWarnings();
  const saved = await sheetwriteWorkbookBackend.toXlsxWorkbook(
    {
      ...reopened,
      workbook: {
        ...reopened.workbook,
        dataModel: {
          relationships: [orders_to_customers],
          measures: [
            { id: "total", name: "Total", table: "orders", formula: "=SUM(Orders[Amount])" },
          ],
        },
      },
    },
    { onWarning: on_warning, ...(power_query ? { powerQuery: power_query } : {}) },
  );
  const xml = partText(saved, "xl/connections.xml");
  const connections = new Map(
    [...xml.matchAll(/<(?:x:)?connection id="(\d+)"[^>]* name="([^"]*)"/gu)].map((match) => [
      match[1],
      match[2],
    ]),
  );
  const filled_by = Object.entries(unzipSync(saved))
    .filter(([name]) => name.startsWith("xl/queryTables/"))
    .map(([, part]) =>
      connections.get(/ connectionId="(\d+)"/u.exec(new TextDecoder().decode(part))?.[1]),
    );
  return { saved, xml, names: [...connections.values()], filledBy: filled_by, warnings };
}

it("writes a query table only with the connection that fills it, also when no saved query writes that connection", async () => {
  // Excel refuses a workbook whose query table names a missing connection.
  const {
    saved,
    filledBy: filled_by,
    warnings,
  } = await with_connections_written_anew((xml) => xml);

  expect(packageProblems(saved)).toEqual([]);
  // The table Orders keeps the query that filled it before the model changed.
  expect(filled_by).toEqual(["ModelConnection_Orders", "Query - My People"]);
  expect(warnings.filter(({ lost }) => lost !== undefined)).toEqual([]);
});

it("replaces the kept connection of a query whose name is quoted in the file", async () => {
  const { names, filledBy: filled_by } = await with_connections_written_anew(
    (xml) => xml.replace("Location=My People;", "Location=&quot;My People&quot;;"),
    orders_codec,
  );

  expect(names.filter((name) => name === "Query - My People")).toHaveLength(1);
  expect(filled_by).toContain("Query - My People");
});

it("writes the model's connections in the main namespace beside a kept one with a prefix", async () => {
  const { xml, filledBy: filled_by } = await with_connections_written_anew((connections) =>
    connections
      .replace("<connections xmlns=", "<x:connections xmlns:x=")
      .replaceAll(/<(\/?)(connections?|dbPr|olapPr|extLst|ext)\b/gu, "<$1x:$2"),
  );
  const main = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";

  expect(filled_by).toEqual(["ModelConnection_Orders", "Query - My People"]);
  expect(xml).toContain(`<connections xmlns="${main}">`);
  expect(/<x:connection [^>]*>/u.exec(xml)?.[0]).toContain(`xmlns:x="${main}"`);
});

/** Orders and Customers in a data model as a file has it; a query loads Orders, or none does. */
async function file_with_model(query: SavedQuery | undefined): Promise<Uint8Array> {
  const snapshot = authored({ relationships: [orders_to_customers] });
  return sheetwriteWorkbookBackend.toXlsxWorkbook(
    { ...snapshot, workbook: { ...snapshot.workbook, ...(query ? { queries: [query] } : {}) } },
    { powerQuery: orders_codec },
  );
}

/** The file as Sheetwrite saves it again after `edit`. */
async function saved_after(file: Uint8Array, edit: (snapshot: WorkbookSnapshot) => void) {
  const snapshot = structuredClone(
    await sheetwriteWorkbookBackend.fromXlsxWorkbook(file, { powerQuery: orders_codec }),
  );
  edit(snapshot);
  const { warnings, onWarning: on_warning } = collectWarnings();
  const saved = await sheetwriteWorkbookBackend.toXlsxWorkbook(snapshot, {
    onWarning: on_warning,
    powerQuery: orders_codec,
  });
  return { saved, warnings };
}

const MODEL_PART = "xl/model/item.data";

it.each([
  ["a query loads", orders_query],
  ["were added from the sheet", undefined],
] as const)(
  "keeps Excel's data model byte for byte after changes on the sheet with tables that %s",
  async (_loaded, query) => {
    const file = await file_with_model(query);
    const edits: Record<string, (sheet: SheetSnapshot) => void> = {
      nothing: () => {},
      "a note below the table": (data) => {
        data.rowCount += 5;
        data.cells.push({
          startRow: data.rowCount - 1,
          startCol: 0,
          rowCount: 1,
          colCount: 1,
          cells: [{ rowOffset: 0, colOffset: 0, value: { kind: "literal", value: "note" } }],
        });
      },
      "a wider column": (data) => {
        const [column] = data.columns;
        if (column) column.width = 240;
      },
      "a number in the table": (data) => {
        const cells = data.cells.flatMap((block) => block.cells);
        const cell = cells.find(
          ({ value }) => value.kind === "literal" && typeof value.value === "number",
        );
        if (cell) cell.value = { kind: "literal", value: 4711 };
      },
    };

    for (const [name, edit] of Object.entries(edits)) {
      const { saved, warnings } = await saved_after(file, (snapshot) => edit(sheetAt(snapshot, 0)));
      expect([name, packageProblems(saved)]).toEqual([name, []]);
      expect([name, unzipSync(saved)[MODEL_PART]]).toEqual([name, unzipSync(file)[MODEL_PART]]);
      for (const part of ["xl/connections.xml", "xl/workbook.xml"]) {
        const named = (bytes: Uint8Array) =>
          partText(bytes, part).match(/<connection id="\d+"|<x15:model\w+ [^>]*>|_xlcn[^<]*/gu);
        expect([name, named(saved)]).toEqual([name, named(file)]);
      }
      expect([name, warnings.filter((warning) => warning.lost !== undefined)]).toEqual([name, []]);
    }
  },
);

it.each(["Buyers", "Größe", "Doanh_thu_Hà_Nội", "顧客"])(
  "keeps Excel's data model when a table that it loads is renamed to %s",
  async (name) => {
    const count = {
      id: "count",
      name: "Count",
      table: "customers",
      formula: "=COUNTA(Customers[ID])",
    };
    const file = await sheetwriteWorkbookBackend.toXlsxWorkbook(
      authored({ relationships: [orders_to_customers], measures: [count] }),
    );
    const { saved: renamed, warnings } = await saved_after(file, (snapshot) => {
      const table = sheetAt(snapshot, 0).tables?.find((one) => one.name === "Customers");
      if (table) table.name = name;
      // The store renames the table in formulas, too, and leaves such names without quotes.
      const [measure] = snapshot.workbook.dataModel?.measures ?? [];
      if (measure) measure.formula = `=COUNTA(${name}[ID])`;
    });
    expect(warnings).toEqual([]);
    expect(unzipSync(renamed)[MODEL_PART]).toEqual(unzipSync(file)[MODEL_PART]);
    // The connection finds the table by this hidden name.
    expect(partText(renamed, "xl/workbook.xml")).toContain(
      `<definedName name="_xlcn.WorksheetConnection_Customers" hidden="1">${name}[]</definedName>`,
    );
  },
);

/** `file` as if Excel had written its data model: Excel names a folder of its own in it. */
function by_excel(file: Uint8Array): Uint8Array {
  const parts = unzipSync(file);
  const model = parts[MODEL_PART] ?? new Uint8Array();
  const utf16 = (text: string) => new Uint8Array(Buffer.from(text, "utf16le"));
  const at = Buffer.from(model).indexOf(utf16("C:\\Sheetwrite\\VertiPaq"));
  if (at < 0) throw new Error("the model names no folder");
  model.set(utf16("C:\\Users"), at);
  return zipSync(parts);
}

it("names a second relationship between two tables that a changed data model loses", async () => {
  // Two tables can have several relationships, of which one is active. The second one here starts
  // at a calculated column whose function isn't available.
  const buyer = { id: "buyer", table: "orders", name: "Buyer", formula: "=ABS(Orders[Customer])" };
  const by_buyer: TableRelationship = {
    id: "by-buyer",
    from: { table: "orders", column: "buyer" },
    to: orders_to_customers.to,
    active: false,
  };
  const written = await sheetwriteWorkbookBackend.toXlsxWorkbook(
    authored({ relationships: [orders_to_customers, by_buyer], calculatedColumns: [buyer] }),
    {},
    { calculatedColumns: new Map([["buyer", [1, 2]]]) },
  );
  const parts = unzipSync(by_excel(withoutSidecar(written)));
  const model = Buffer.from(parts[MODEL_PART] ?? []);
  for (let at = model.indexOf("ABS("); at >= 0; at = model.indexOf("ABS(")) model.write("ZZZ(", at);
  parts[MODEL_PART] = new Uint8Array(model);
  const file = zipSync(parts);

  const opening = collectWarnings();
  const opened = await fromXlsxWorkbook(file, { onWarning: opening.onWarning });
  const store = SheetwriteStore.fromSnapshot(opened);
  const orders = sheetAt(opened).tables?.[0]?.id ?? "";
  store.setMeasure({ id: "rows", name: "Rows", table: orders, formula: "=COUNTROWS(Orders)" });
  const saving = collectWarnings();
  await toXlsxWorkbook(store, { onWarning: saving.onWarning });

  const relationship = "the relationship from Orders[Buyer] to Customers[ID]";
  const naming = (text: string) =>
    expect.objectContaining({
      message: expect.stringMatching(new RegExp(RegExp.escape(text), "iu")),
    });
  expect(opening.warnings).toContainEqual(naming(relationship));
  expect(saving.warnings).toContainEqual(naming(relationship));
});

it("loses no relationship when its column got another name", async () => {
  const written = await toXlsxWorkbook(authored({ relationships: [orders_to_customers] }));
  const opened = await fromXlsxWorkbook(by_excel(withoutSidecar(written)));
  const store = SheetwriteStore.fromSnapshot(opened);
  const [orders] = sheetAt(opened).tables ?? [];
  if (!orders) throw new Error("the workbook has no table");
  const columns = orders.columns.map((column) =>
    column.name === "Customer" ? { ...column, name: "Buyer" } : column,
  );
  const patches = [
    { op: "updateTable", sheet: "data", tableId: orders.id, patch: { columns } },
  ] satisfies DocumentOp[];
  expect(store.applyTransaction({ patches }).status).toBe("applied");
  store.setMeasure({ id: "rows", name: "Rows", table: orders.id, formula: "=COUNTROWS(Orders)" });

  const { warnings, onWarning: on_warning } = collectWarnings();
  const saved = await toXlsxWorkbook(store, { onWarning: on_warning });
  expect(warnings).toEqual([]);
  const reopened = await fromXlsxWorkbook(by_excel(withoutSidecar(saved)));
  expect(reopened.workbook.dataModel?.relationships).toHaveLength(1);
});

/** `file` after `edit` changed the XML of the sheet's table `name`. */
function with_table_xml(file: Uint8Array, name: string, edit: (xml: string) => string): Uint8Array {
  const parts = unzipSync(file);
  const path = Object.keys(parts).find(
    (part) => part.startsWith("xl/tables/") && partText(file, part).includes(`name="${name}"`),
  );
  if (path === undefined) throw new Error(`no table ${name}`);
  parts[path] = strToU8(edit(partText(file, path)));
  return zipSync(parts);
}

it("names a column that only Excel's data model has and a changed model loses", async () => {
  const regions = {
    id: "regions",
    name: "Regions",
    table: "customers",
    formula: "=COUNTA(Customers[Region])",
  };
  const written = await sheetwriteWorkbookBackend.toXlsxWorkbook(
    authored({ relationships: [orders_to_customers], measures: [regions] }),
  );
  const file = with_table_xml(by_excel(withoutSidecar(written)), "Customers", (xml) =>
    xml
      .replace(/<tableColumn [^>]*name="Region"[^>]*?(?:\/>|>.*?<\/tableColumn>)/u, "")
      .replace(/count="2"/u, 'count="1"')
      .replaceAll(/ref="([A-Z]+)(\d+):[A-Z]+(\d+)"/gu, 'ref="$1$2:$1$3"'),
  );
  const store = SheetwriteStore.fromSnapshot(await fromXlsxWorkbook(file));
  const table = sheetAt(store.exportSnapshot()).tables?.[0]?.id ?? "";
  store.setMeasure({ id: "rows", name: "Rows", table, formula: "=COUNTROWS(Orders)" });
  const { warnings, onWarning: on_warning } = collectWarnings();
  const saved = await toXlsxWorkbook(store, { onWarning: on_warning });

  expect(unzipSync(saved)[MODEL_PART]).toBeDefined();
  expect(warnings.map((warning) => warning.lost)).toEqual([
    "Excel's data model loses the column Customers[Region], which no sheet has.",
  ]);
});
/** The pivot cache definition in the file. */
function cache_of(bytes: Uint8Array): string {
  const name = Object.keys(unzipSync(bytes)).find((part) =>
    /pivotCacheDefinition\d+\.xml$/u.test(part),
  );
  return partText(bytes, name ?? "");
}

it("writes a pivot over Excel's data model without touching the model, with the model's own names", async () => {
  const file = await sheetwriteWorkbookBackend.toXlsxWorkbook(
    authored({ relationships: [orders_to_customers] }, [
      { ...by_region, savedOutput: { rows: 2, cols: 2, cells: ["Region", "Sum", "East", 10] } },
    ]),
    {},
    {
      pivotOutputs: [
        {
          sheet: "data",
          items: [
            {
              id: "by-region",
              cells: [
                ["Region", "Sum"],
                ["East", 10],
              ],
              numberFormats: [],
              headerRows: 1,
              labelCols: 1,
              reportCols: 2,
            },
          ],
        },
      ],
    },
  );
  expect(cache_of(file)).toContain("[Customers].[Region]");

  const { saved, warnings } = await saved_after(file, (snapshot) => {
    const data = sheetAt(snapshot, 0);
    const customers = data.tables?.find((one) => one.name === "Customers");
    if (customers) customers.name = "Buyers";
    // Text among the amounts and the same key twice: Excel looks at cells at the next Refresh All.
    for (const cell of data.cells.flatMap((block) => block.cells)) {
      if (cell.value.kind !== "literal") continue;
      if (cell.value.value === 10) cell.value = { kind: "literal", value: "note" };
      else if (cell.value.value === 2) cell.value = { kind: "literal", value: 1 };
    }
  });
  expect(packageProblems(saved)).toEqual([]);
  expect(unzipSync(saved)[MODEL_PART]).toEqual(unzipSync(file)[MODEL_PART]);
  // Excel's model still calls the table Customers.
  expect(cache_of(saved)).toBe(cache_of(file));
  expect(warnings).toEqual([]);
  // Without a new result, it shows the numbers that Excel's model still has.
  const texts = cellTexts(saved, "xl/worksheets/sheet1.xml");
  expect(["A5", "B5", "A6"].map((at) => texts.get(at))).toEqual(["Region", "Sum", "East"]);

  // A pivot over a column that isn't in Excel's model needs a model written anew.
  const { saved: renamed } = await saved_after(file, (snapshot) => {
    const customers = sheetAt(snapshot, 0).tables?.find((one) => one.name === "Customers");
    const region = customers?.columns.find((column) => column.name === "Region");
    if (region) region.name = "Area";
  });
  expect(unzipSync(renamed)[MODEL_PART]).not.toEqual(unzipSync(file)[MODEL_PART]);
  expect(cache_of(renamed)).toContain("[Customers].[Area]");
});

it("writes a pivot over Excel's data model whose calculated column has no values here", async () => {
  const file = await sheetwriteWorkbookBackend.toXlsxWorkbook(
    authored(
      {
        relationships: [orders_to_customers],
        calculatedColumns: [
          { id: "double", table: "orders", name: "Double", formula: "=[Amount]*2" },
        ],
      },
      [by_region],
    ),
    {},
    { calculatedColumns: new Map([["double", [20, 10]]]) },
  );

  const { saved, warnings } = await saved_after(file, (snapshot) => {
    const [column] = sheetAt(snapshot, 0).columns;
    if (column) column.width = 240;
  });

  expect(packageProblems(saved)).toEqual([]);
  expect(unzipSync(saved)[MODEL_PART]).toEqual(unzipSync(file)[MODEL_PART]);
  expect(cache_of(saved)).toBe(cache_of(file));
  expect(warnings).toEqual([]);
});

it.each([
  ["stays when a table that it loaded is deleted, as in Excel", false],
  ["leaves no pivot or connection behind when the model goes", true],
] as const)("Excel's data model %s", async (_case, model_goes) => {
  const over_orders: PivotDefinition = {
    ...by_region,
    source: { model: { table: "orders", fields: [{ table: "orders", column: "amount" }] } },
    values: [{ field: 0, aggregation: "SUM" }],
  };
  const measure = { id: "total", name: "Total", table: "orders", formula: "=SUM(Orders[Amount])" };
  const written = await sheetwriteWorkbookBackend.toXlsxWorkbook(
    authored({ relationships: [], ...(model_goes ? { measures: [measure] } : {}) }, [over_orders]),
  );
  // A pivot with a tag is one that Sheetwrite can't show, so it's kept as a part.
  const pivot = "xl/pivotTables/pivotTable1.xml";
  const file = editParts(withoutSidecar(written), {
    [pivot]: (xml) => xml.replace("<pivotTableDefinition ", '<pivotTableDefinition tag="x" '),
  });

  const { saved, warnings } = await saved_after(file, (snapshot) => {
    const data = sheetAt(snapshot, 0);
    if (model_goes) delete snapshot.workbook.dataModel;
    else data.tables = data.tables?.filter((table) => table.name !== "Orders");
  });

  const parts = unzipSync(saved);
  if (model_goes) {
    expect(packageProblems(saved)).toEqual([]);
    // Excel refuses a file with a connection to a model that isn't there.
    for (const part of [MODEL_PART, pivot, "xl/connections.xml"])
      expect(parts[part]).toBeUndefined();
    expect(warnings.map(({ lost }) => lost)).toEqual(
      expect.arrayContaining(["Excel's data model", expect.stringContaining("PivotTable")]),
    );
    return;
  }
  expect(parts[MODEL_PART]).toEqual(unzipSync(file)[MODEL_PART]);
  expect(partText(saved, pivot)).toBe(partText(file, pivot));
  // Excel writes the bare name of a table that is gone.
  expect(partText(saved, "xl/workbook.xml")).toContain(
    '<definedName name="_xlcn.WorksheetConnection_Orders" hidden="1">Orders</definedName>',
  );
  expect(warnings.filter(({ lost }) => lost !== undefined)).toEqual([]);
});

it("writes a pivot over Excel's data model beside a connection to another source", async () => {
  const written = await sheetwriteWorkbookBackend.toXlsxWorkbook(
    authored({ relationships: [orders_to_customers] }, [by_region]),
  );
  const web =
    '<connection id="77" name="Web" type="4" refreshedVersion="8"><webPr url="https://example.com"/></connection>';
  const file = editParts(written, {
    "xl/connections.xml": (xml) => xml.replace("</connections>", `${web}</connections>`),
  });

  const { saved, warnings } = await saved_after(file, () => {});

  expect(packageProblems(saved)).toEqual([]);
  expect(cache_of(saved)).toBe(cache_of(file));
  expect(partText(saved, "xl/connections.xml")).toBe(partText(file, "xl/connections.xml"));
  expect(warnings).toEqual([]);
});

it.each([
  ["Größe", "Größe"],
  ["Doanh_thu_Hà_Nội", "Doanh thu Hà Nội"],
  ["កខគ", "ទំនិញ"],
  ["売上", "売上"],
] as const)(
  "writes a data model whose table is %s, with %s in the names of a column and a measure",
  async (name, word) => {
    const snapshot = authored(undefined, [], name);
    const customers = sheetAt(snapshot).tables?.find((table) => table.name === name);
    const [id, region] = customers?.columns ?? [];
    if (!id || !region) throw new Error("the fixture has no such columns");
    region.name = `${word}'s [2026]`;
    const header = sheetAt(snapshot)
      .cells.flatMap((block) => block.cells)
      .find(({ value }) => value.kind === "literal" && value.value === "Region");
    if (header) header.value = { kind: "literal", value: region.name };
    const measures = [
      { id: "m1", name: `${word}'s sum`, table: "customers", formula: `=COUNTROWS(${name})` },
      {
        id: "m2",
        name: "Both",
        table: "customers",
        formula: `=COUNTA('${name}'[${word}'s [2026]]])+[${word}'s sum]+COUNTROWS('${name}')`,
      },
    ];
    snapshot.workbook.dataModel = { relationships: [orders_to_customers], measures };
    const { warnings, onWarning: on_warning } = collectWarnings();
    const saved = await sheetwriteWorkbookBackend.toXlsxWorkbook(snapshot, {
      onWarning: on_warning,
    });

    expect(warnings).toEqual([]);
    expect(packageProblems(saved)).toEqual([]);
    // Excel's DAX wants quotes around such a table.
    expect(measures_in(unzipSync(saved)[MODEL_PART])).toEqual([
      { table: name, name: `${word}'s sum`, expression: `COUNTROWS('${name}')` },
      { table: name, name: "Both", expression: (measures[1]?.formula ?? "").slice(1) },
    ]);
  },
);

it("tells a change of the data model from a change of other tables, beside a pivot over the model", async () => {
  const input = authored({ relationships: [orders_to_customers] }, [by_region]);
  const notes = table("notes", "Notes", 3, [
    ["note", "Note"],
    ["day", "Day"],
  ]);
  notes.range = { sheet: "data", start: { row: 7, col: 3 }, end: { row: 8, col: 4 } };
  const data = sheetAt(input);
  data.tables?.push(notes);
  data.cells.push({
    startRow: 7,
    startCol: 3,
    rowCount: 1,
    colCount: 2,
    cells: ["Note", "Day"].map((value, col_offset) => ({
      rowOffset: 0,
      colOffset: col_offset,
      value: { kind: "literal", value },
    })),
  });
  const opened = await sheetwriteWorkbookBackend.fromXlsxWorkbook(
    await sheetwriteWorkbookBackend.toXlsxWorkbook(input),
  );
  const stays = (edit: (tables: WorkbookTable[]) => void) => {
    const snapshot = structuredClone(opened);
    edit(sheetAt(snapshot).tables ?? []);
    return keptDataModelFresh(snapshot);
  };
  const column_of = (tables: WorkbookTable[], name: string, index: number) => {
    const column = tables.find((one) => one.name === name)?.columns[index];
    if (!column) throw new Error(`no column ${index} in ${name}`);
    return column;
  };

  expect({
    untouched: stays(() => {}),
    "another table goes": stays((tables) => {
      tables.splice(
        tables.findIndex((one) => one.name === "Notes"),
        1,
      );
    }),
    "another table comes": stays((tables) => tables.push({ ...notes, id: "more", name: "More" })),
    "a column of another table": stays((tables) => {
      column_of(tables, "Notes", 0).name = "Text";
    }),
    "a column that the pivot shows": stays((tables) => {
      column_of(tables, "Customers", 1).name = "Area";
    }),
  }).toEqual({
    untouched: true,
    "another table goes": true,
    "another table comes": true,
    "a column of another table": true,
    "a column that the pivot shows": false,
  });
});

it.each([
  ["saved at once", false],
  ["saved after its document was stored and opened again", true],
] as const)("asks before Excel's data model is replaced or lost, %s", async (_when, stored) => {
  const file = by_excel(
    await sheetwriteWorkbookBackend.toXlsxWorkbook(
      authored({ relationships: [orders_to_customers] }, [by_region]),
    ),
  );
  const lost_after = async (patches: DocumentOp[], limit?: number) => {
    let store = SheetwriteStore.fromSnapshot(
      await fromXlsxWorkbook(file, limit ? { resourceLimits: { maxPreservedBytes: limit } } : {}),
    );
    if (patches.length > 0) expect(store.applyTransaction({ patches }).status).toBe("applied");
    if (stored) {
      const document: WorkbookSnapshot = JSON.parse(JSON.stringify(store.exportSnapshot()));
      store.dispose();
      store = SheetwriteStore.fromSnapshot(document);
    }
    const { warnings, onWarning: on_warning } = collectWarnings();
    await toXlsxWorkbook(store, { onWarning: on_warning });
    store.dispose();
    return warnings.flatMap(({ lost }) => lost ?? []);
  };

  const replaced = "What only Excel can put in its data model";
  const measure = { id: "rows", name: "Rows", table: "orders", formula: "=COUNTROWS(Orders)" };
  expect(await lost_after([])).toEqual([]);
  expect(await lost_after([{ op: "setMeasure", measure }])).toEqual([]);
  expect(await lost_after([], 1000)).toEqual([replaced]);
  expect(await lost_after([{ op: "setMeasure", measure }], 1000)).toEqual([replaced]);
  // Excel keeps the table in its model too, recorded with 16.0.20625.
  expect(await lost_after([{ op: "removeTable", sheet: "data", tableId: "customers" }])).toEqual(
    [],
  );
  expect(
    await lost_after([
      { op: "removeTable", sheet: "data", tableId: "customers" },
      { op: "setMeasure", measure },
    ]),
  ).toEqual([]);
});

it("keeps Excel's data model and its pivot when the sheet table is deleted", async () => {
  const file = by_excel(
    await sheetwriteWorkbookBackend.toXlsxWorkbook(
      authored({ relationships: [orders_to_customers] }, [by_region]),
    ),
  );
  const model_of = (saved: Uint8Array) => unzipSync(saved)["xl/model/item.data"];
  const store = SheetwriteStore.fromSnapshot(await fromXlsxWorkbook(file));
  store.applyTransaction({ patches: [{ op: "removeTable", sheet: "data", tableId: "customers" }] });
  const { warnings, onWarning: on_warning } = collectWarnings();
  const saved = await toXlsxWorkbook(store, { onWarning: on_warning });
  store.dispose();
  const reopened = await fromXlsxWorkbook(saved, { onWarning: on_warning });
  const again = await toXlsxWorkbook(reopened, { onWarning: on_warning });
  expect(warnings).toEqual([]);
  expect(reopened.workbook.dataModel?.relationships).toHaveLength(1);

  for (const one of [saved, again]) {
    expect(model_of(one)).toEqual(model_of(file)!);
    expect(partText(one, "xl/workbook.xml")).toMatch(
      /<definedName name="_xlcn\.WorksheetConnection_Customers"[^>]*>Customers<\/definedName>/u,
    );
    expect(partText(one, "xl/pivotCache/pivotCacheDefinition1.xml")).toContain(
      "[Customers].[Region]",
    );
  }

  // Only Excel's model has the rows now, and a model that is written anew gets them from there.
  const measure = { id: "rows", name: "Rows", table: "orders", formula: "=COUNTROWS(Customers)" };
  const with_measure: DocumentOp = { op: "setMeasure", measure };
  const removal: DocumentOp = { op: "removeTable", sheet: "data", tableId: "customers" };
  const opened = await fromXlsxWorkbook(file);
  const cases: [WorkbookSnapshot, ...DocumentOp[][]][] = [
    [reopened, [with_measure]],
    [opened, [removal, with_measure]],
    [opened, [with_measure], [removal]],
  ];
  for (const [snapshot, ...steps] of cases) {
    const changed = SheetwriteStore.fromSnapshot(snapshot);
    for (const patches of steps) {
      expect(changed.applyTransaction({ patches }).status).toBe("applied");
    }
    const written = await toXlsxWorkbook(changed, { onWarning: on_warning });
    changed.dispose();
    const anew = await fromXlsxWorkbook(withoutSidecar(written));
    const model = anew.workbook.dataModel;
    expect(warnings).toEqual([]);
    expect(model?.storedTables?.map(({ name, rows }) => [name, rows])).toEqual([
      ["Customers", reopened.workbook.dataModel?.storedTables?.[0]?.rows ?? 0],
    ]);
    expect(model?.relationships).toHaveLength(1);
    expect(model?.measures?.map(({ name }) => name)).toContain("Rows");
    expect(anew.sheets.flatMap((sheet) => sheet.pivots ?? [])).toHaveLength(1);
  }
});

it("gives a deleted table's rows a connection of their own when another table takes its name", async () => {
  const file = by_excel(
    await sheetwriteWorkbookBackend.toXlsxWorkbook(
      authored({ relationships: [orders_to_customers] }, [by_region]),
    ),
  );
  const store = SheetwriteStore.fromSnapshot(await fromXlsxWorkbook(file));
  const measure = { id: "rows", name: "Rows", table: "orders", formula: "=COUNTROWS(Customers)" };
  const steps: DocumentOp[] = [
    { op: "removeTable", sheet: "data", tableId: "customers" },
    { op: "updateTable", sheet: "data", tableId: "orders", patch: { name: "Customers" } },
    { op: "setMeasure", measure },
  ];
  for (const step of steps) {
    expect(store.applyTransaction({ patches: [step] }).status).toBe("applied");
  }
  const saved = await toXlsxWorkbook(store);
  store.dispose();

  const texts_in = (part: string, pattern: RegExp) =>
    [...partText(saved, part).matchAll(pattern)].map(([, text]) => text);
  const connections = ["WorksheetConnection_Customers", "WorksheetConnection_Customers_"];
  expect(texts_in("xl/workbook.xml", /<definedName name="_xlcn\.([^"]*)"/gu).sort()).toEqual(
    connections,
  );
  expect(texts_in("xl/connections.xml", /name="(Worksheet[^"]*)"/gu).sort()).toEqual(connections);
});

it("keeps Excel's data model when a new measure is taken back", async () => {
  const file = by_excel(
    await sheetwriteWorkbookBackend.toXlsxWorkbook(
      authored({ relationships: [orders_to_customers] }, [by_region]),
    ),
  );
  const store = SheetwriteStore.fromSnapshot(await fromXlsxWorkbook(file));
  const measure = { id: "rows", name: "Rows", table: "orders", formula: "=COUNTROWS(Orders)" };
  store.applyTransaction({ patches: [{ op: "setMeasure", measure }] });
  store.applyTransaction({ patches: [{ op: "removeMeasure", id: measure.id }] });
  const saved = await toXlsxWorkbook(store);
  store.dispose();
  expect(unzipSync(saved)[MODEL_PART]).toEqual(unzipSync(file)[MODEL_PART]!);
});

it("reads and writes a column of Excel's type Currency with its real values", async () => {
  // Excel made it. Its file has 1.2345 as the whole number 12345.
  const path = resolve(import.meta.dir, "fixtures/excel-model-currency.xlsx");
  const totals = async (bytes: Uint8Array) => {
    const opened = await fromXlsxWorkbook(bytes);
    const table = opened.workbook.dataModel!.storedTables![0]!;
    expect(table.columns.map(({ type }) => type)).toEqual(["text", "currency"]);
    const fields = table.columns.map(({ id }) => ({ table: table.id, column: id }));
    const prices: PivotDefinition = {
      ...by_region,
      anchor: { row: 0, col: 0 },
      source: { model: { table: table.id, fields } },
    };
    const store = SheetwriteStore.fromSnapshot({
      ...opened,
      sheets: opened.sheets.map((sheet, index) =>
        index === 0 ? { ...sheet, pivots: [prices] } : sheet,
      ),
    });
    const loaded = Promise.withResolvers<void>();
    const check = () => {
      if (store.getStoredTableStatus(table.id)?.status !== "loading") loaded.resolve();
    };
    const stop = store.on("change", check);
    check();
    await loaded.promise;
    stop();
    const cells = store.getPivotResult(sheetAt(opened).id, prices.id)?.cells;
    store.dispose();
    return cells?.slice(2, 8);
  };
  const shown = ["East", 1.2345, "North", 0, "West", 2.5];
  const file = new Uint8Array(await readFile(path));
  expect(await totals(file)).toEqual(shown);

  const store = SheetwriteStore.fromSnapshot(await fromXlsxWorkbook(file));
  const [table] = store.exportSnapshot().workbook.dataModel?.storedTables ?? [];
  const measure = { id: "rows", name: "Rows", table: table!.id, formula: "=COUNTROWS(Prices)" };
  store.applyTransaction({ patches: [{ op: "setMeasure", measure }] });
  const { warnings, onWarning: on_warning } = collectWarnings();
  const saved = await toXlsxWorkbook(store, { onWarning: on_warning });
  store.dispose();
  expect(warnings.flatMap(({ lost }) => lost ?? [])).toEqual([
    "Excel's data model loses formats of columns (1).",
  ]);
  expect(await totals(withoutSidecar(saved))).toEqual(shown);
});
it("names a key performance indicator that a changed data model loses", async () => {
  // Excel's Power Pivot window made it, and nothing here can read it.
  const path = resolve(import.meta.dir, "fixtures/excel-model-kpi.xlsx");
  const store = SheetwriteStore.fromSnapshot(
    await fromXlsxWorkbook(new Uint8Array(await readFile(path))),
  );
  const lost_now = async () => {
    const { warnings, onWarning: on_warning } = collectWarnings();
    await toXlsxWorkbook(store, { onWarning: on_warning });
    return warnings.flatMap(({ lost }) => lost ?? []);
  };
  expect(await lost_now()).toEqual([]);

  const [table] = store.exportSnapshot().sheets.flatMap((sheet) => sheet.tables ?? []);
  const measure = {
    id: "rows",
    name: "Rows",
    table: table!.id,
    formula: `=COUNTROWS('${table!.name}')`,
  };
  expect(store.applyTransaction({ patches: [{ op: "setMeasure", measure }] }).status).toBe(
    "applied",
  );
  expect(await lost_now()).toEqual(["Excel's data model loses key performance indicators (1)."]);

  // The hidden names of the old model's tables go with its connections.
  const saved = await toXlsxWorkbook(store);
  const names = partText(saved, "xl/workbook.xml").matchAll(/definedName name="(_xlcn[^"]*)"/gu);
  const sources = partText(saved, "xl/connections.xml").matchAll(/sourceName="([^"]*)"/gu);
  expect([...names].map(([, name]) => name)).toEqual([...sources].map(([, name]) => name));
  store.dispose();
});

it("keeps Excel's data model when a pivot over it changes, unless it needs more from the model", async () => {
  const file = by_excel(
    await sheetwriteWorkbookBackend.toXlsxWorkbook(
      authored(
        {
          relationships: [orders_to_customers],
          measures: [{ id: "rows", name: "Rows", table: "orders", formula: "=COUNTROWS(Orders)" }],
        },
        [{ ...by_region, values: [...by_region.values, { field: 1, aggregation: "MIN" }] }],
      ),
    ),
  );
  const after = async (change: (pivot: PivotDefinition) => DocumentOp) => {
    const store = SheetwriteStore.fromSnapshot(await fromXlsxWorkbook(file));
    const pivot = sheetAt(store.exportSnapshot()).pivots?.[0];
    if (!pivot) throw new Error("the pivot was not read");
    expect(store.applyTransaction({ patches: [change(pivot)] }).status).toBe("applied");
    const { warnings, onWarning: on_warning } = collectWarnings();
    const saved = unzipSync(await toXlsxWorkbook(store, { onWarning: on_warning }));
    store.dispose();
    return {
      model: Buffer.from(saved[MODEL_PART] ?? []).equals(
        Buffer.from(unzipSync(file)[MODEL_PART] ?? []),
      )
        ? "Excel's"
        : "ours",
      pivot: "xl/pivotTables/pivotTable1.xml" in saved,
      lost: warnings.flatMap(({ lost }) => lost ?? []),
    };
  };
  const changed = (patch: Partial<PivotDefinition>) => (pivot: PivotDefinition) =>
    ({ op: "setPivot", sheet: "data", pivot: { ...pivot, ...patch } }) as const;

  const stays = { model: "Excel's", pivot: true, lost: [] };
  for (const [edit, change] of Object.entries({
    "a row above it": () => ({ op: "addRows", sheet: "data", at: 4, count: 1 }) as const,
    "another place": changed({ anchor: { row: 7, col: 3 } }),
    "another name": changed({ name: "Regions" }),
    "another style": changed({ style: { name: "PivotStyleDark1" } }),
    "no grand totals": changed({ rowTotals: false, columnTotals: false }),
    "its fields on the other axis": changed({ rows: [], columns: [0] }),
    "one value less": changed({ values: by_region.values }),
    "a measure that the model has": changed({ values: [{ measure: "rows" }] }),
    "a filter": changed({ filters: [{ field: 0, only: ["East"] }] }),
  })) {
    expect({ edit, ...(await after(change)) }).toEqual({ edit, ...stays });
  }

  expect(await after(({ id }) => ({ op: "removePivot", sheet: "data", id }))).toEqual({
    ...stays,
    pivot: false,
  });

  // Sheetwrite can't write these into an Excel pivot over the model yet.
  const asks = { ...stays, pivot: false, lost: ["PivotTable By region over Excel's data model"] };
  for (const [edit, change] of Object.entries({
    sorted: changed({ sort: [{ axis: "rows", field: 0, descending: true }] }),
    collapsed: changed({
      rows: [0, 1],
      subtotals: false,
      collapsed: [{ field: 0, items: ["East"] }],
    }),
    "a number format of its own": changed({
      values: [{ field: 1, aggregation: "SUM", numberFormat: "0.00" }],
    }),
  })) {
    expect({ edit, ...(await after(change)) }).toEqual({ edit, ...asks });
  }

  expect(await after(changed({ values: [{ field: 1, aggregation: "MAX" }] }))).toEqual({
    model: "ours",
    pivot: true,
    lost: [],
  });
});

it("keeps a report filter at (All) over numbers that Excel's data model holds as text", async () => {
  const table_part = "xl/pivotTables/pivotTable1.xml";
  const written = await sheetwriteWorkbookBackend.toXlsxWorkbook(
    authored({ relationships: [orders_to_customers] }, [
      {
        ...by_region,
        source: {
          model: {
            table: "orders",
            fields: [
              { table: "orders", column: "customer" },
              { table: "orders", column: "amount" },
              { table: "customers", column: "region" },
            ],
          },
        },
        filters: [{ field: 2 }],
      },
    ]),
  );
  const file = editParts(withoutSidecar(written), {
    "xl/worksheets/sheet1.xml": (xml) =>
      xml.replace(/<c r="E([23])"[^>]*>.*?<\/c>/g, '<c r="E$1"><v>$1</v></c>'),
  });
  const { saved, warnings } = await saved_after(file, (snapshot) => {
    expect(sheetAt(snapshot).pivots?.[0]?.filters).toEqual([{ field: 1 }]);
  });

  expect(partText(file, table_part)).toContain("[Region].[All]");
  expect(partText(file, table_part)).not.toContain("<members");
  expect(partText(saved, table_part)).toBe(partText(file, table_part));
  expect(warnings.filter((warning) => warning.lost !== undefined)).toEqual([]);
});

it("writes numbers of a measure as DAX reads them, and no double minus, which starts a comment there", async () => {
  const saved_with = async (formula: string) => {
    const { warnings, onWarning: on_warning } = collectWarnings();
    const saved = await sheetwriteWorkbookBackend.toXlsxWorkbook(
      authored({ relationships: [], measures: [{ id: "m", name: "M", table: "orders", formula }] }),
      { onWarning: on_warning },
    );
    const part = unzipSync(saved)[MODEL_PART];
    return {
      dax: measures_in(part)?.map(({ expression }) => expression),
      told: warnings.some(({ message }) => message.includes("has a formula DAX cannot read")),
    };
  };

  expect(await saved_with("=SUM(Orders[Amount])*1.5E3-1")).toEqual({
    dax: ["SUM(Orders[Amount])*1.5E3-1"],
    told: false,
  });
  // A comment for both sides, so both show the sum.
  expect(await saved_with("=SUM(Orders[Amount])--1")).toEqual({
    dax: ["SUM(Orders[Amount])--1"],
    told: false,
  });
});

it("names a summary as Excel's data model does when two tables have a column of the same name", async () => {
  const over = (table_id: string, group: string, amount: string, row: number): PivotDefinition => ({
    id: `over-${table_id}`,
    name: `Over ${table_id}`,
    source: {
      model: {
        table: table_id,
        fields: [
          { table: table_id, column: group },
          { table: table_id, column: amount },
        ],
      },
    },
    anchor: { row, col: 0 },
    rows: [0],
    columns: [],
    values: [{ field: 1, aggregation: "SUM" }],
  });
  const input = authored({ relationships: [orders_to_customers] }, [
    over("orders", "customer", "amount", 4),
    over("customers", "id", "region", 12),
  ]);
  const data = sheetAt(input);
  data.rowCount = 20;
  const customers = data.tables?.find(({ id }) => id === "customers");
  if (customers?.columns[1]) customers.columns[1].name = "Amount";
  const amounts: Record<string, string | number> = { Region: "Amount", East: 100, West: 200 };
  for (const cell of data.cells.flatMap((block) => block.cells)) {
    if (cell.value.kind !== "literal" || typeof cell.value.value !== "string") continue;
    cell.value = { kind: "literal", value: amounts[cell.value.value] ?? cell.value.value };
  }
  const file = withoutSidecar(await sheetwriteWorkbookBackend.toXlsxWorkbook(input));

  /** The measure that each pivot shows, by the pivot's name. */
  const shown = (bytes: Uint8Array) =>
    Object.fromEntries(
      Object.keys(unzipSync(bytes)).flatMap((part) => {
        const number = /pivotTable(\d+)\.xml$/.exec(part)?.[1];
        if (number === undefined) return [];
        const cache = partText(bytes, `xl/pivotCache/pivotCacheDefinition${number}.xml`);
        return [
          [
            / name="(Over [^"]*)"/.exec(partText(bytes, part))?.[1],
            /<cacheField name="\[Measures\]\.\[([^\]]*)\]"/.exec(cache)?.[1],
          ],
        ];
      }),
    );
  const names = shown(file);
  expect(new Set(Object.values(names))).toEqual(new Set(["Sum of Amount", "Sum of Amount 2"]));

  for (const gone of Object.keys(names)) {
    const { saved, warnings } = await saved_after(file, (snapshot) => {
      const owner = sheetAt(snapshot);
      owner.pivots = owner.pivots?.filter(({ name }) => name !== gone);
    });
    const { [gone]: _gone, ...others } = names;
    expect(shown(saved)).toEqual(others);
    expect(warnings.flatMap(({ lost }) => lost ?? [])).toEqual([]);
  }
  // As when their sheets change places.
  const swapped = await saved_after(file, (snapshot) => {
    const [first, second] = sheetAt(snapshot).pivots ?? [];
    if (first && second) [first.id, second.id] = [second.id, first.id];
    sheetAt(snapshot).pivots?.reverse();
  });
  expect(shown(swapped.saved)).toEqual(names);
});

it("asks before a pivot over the data model stays in the file only as cells", async () => {
  const measured: PivotDefinition = { ...by_region, values: [{ measure: "total" }] };
  const file = await sheetwriteWorkbookBackend.toXlsxWorkbook(
    authored(
      {
        relationships: [orders_to_customers],
        measures: [
          { id: "total", name: "Total", table: "orders", formula: "=SUM(Orders[Amount])" },
        ],
      },
      [measured],
    ),
  );
  const { warnings } = await saved_after(file, ({ workbook }) => {
    if (workbook.dataModel) workbook.dataModel.measures = [];
  });
  expect(warnings.flatMap(({ lost }) => lost ?? [])).toEqual([
    "PivotTable By region over Excel's data model",
  ]);
});

it.each([
  ["an attribute that Sheetwrite doesn't know", "<pivotTableDefinition ", 'tag="x" '],
  ["Excel's setting for new items", "<pivotHierarchy ", 'includeNewItemsInFilter="1" '],
])(
  "keeps a pivot over Excel's data model with %s as it is when a number changes",
  async (_what, element, attribute) => {
    const written = await sheetwriteWorkbookBackend.toXlsxWorkbook(
      authored({ relationships: [orders_to_customers] }, [by_region]),
    );
    const name = "xl/pivotTables/pivotTable1.xml";
    const file = editParts(withoutSidecar(written), {
      [name]: (xml) => xml.replace(element, `${element}${attribute}`),
    });

    const { saved, warnings } = await saved_after(file, (snapshot) => {
      const cells = sheetAt(snapshot, 0).cells.flatMap((block) => block.cells);
      const cell = cells.find(
        ({ value }) => value.kind === "literal" && typeof value.value === "number",
      );
      if (cell) cell.value = { kind: "literal", value: 4711 };
    });
    expect(partText(saved, name)).toBe(partText(file, name));
    expect(warnings.filter((warning) => warning.lost !== undefined)).toEqual([]);
  },
);

it("writes back Excel's model of the tables queries load while the workbook is as opened, and reports a table only the model held once a change drops it", async () => {
  // A table a query loads only into the model ("Only Create Connection" and "Add to Data
  // Model") has no worksheet table, so Sheetwrite's model cannot hold it: Excel's own model
  // part is written back unchanged, and a save that has to write Sheetwrite's model reports
  // what it loses, for the host to confirm.
  const snapshot = authored({ relationships: [orders_to_customers] });
  const saved = await sheetwriteWorkbookBackend.toXlsxWorkbook(
    { ...snapshot, workbook: { ...snapshot.workbook, queries: [orders_query] } },
    { powerQuery: orders_codec },
  );
  const files = unzipSync(saved);
  // Without the query table the model fills, only the model has the Orders query's rows.
  const model_only = editParts(
    saved,
    Object.fromEntries(
      Object.keys(files)
        .filter((name) => name.startsWith("xl/queryTables/") || name.startsWith("xl/tables/_rels/"))
        .map((name) => [name, null]),
    ),
  );
  for (const bytes of [saved, model_only]) {
    const reopened = await sheetwriteWorkbookBackend.fromXlsxWorkbook(bytes, {
      powerQuery: orders_codec,
    });
    const { warnings, onWarning: on_warning } = collectWarnings();
    const again = await sheetwriteWorkbookBackend.toXlsxWorkbook(reopened, {
      onWarning: on_warning,
      powerQuery: orders_codec,
    });
    expect(unzipSync(again)["xl/model/item.data"]).toEqual(files["xl/model/item.data"]);
    expect(partText(again, "xl/workbook.xml")).toContain(
      '<x15:modelTable id="Orders" name="Orders" connection="Query - Orders"/>',
    );
    expect(warnings.filter((warning) => warning.lost !== undefined)).toEqual([]);
  }

  const reopened = await sheetwriteWorkbookBackend.fromXlsxWorkbook(model_only, {
    powerQuery: orders_codec,
  });
  const { warnings, onWarning: on_warning } = collectWarnings();
  const edited = await sheetwriteWorkbookBackend.toXlsxWorkbook(
    { ...reopened, workbook: { ...reopened.workbook, queries: [] } },
    { onWarning: on_warning, powerQuery: orders_codec },
  );
  expect(unzipSync(edited)["xl/model/item.data"]).not.toEqual(files["xl/model/item.data"]);
  expect(
    warnings.flatMap((warning) =>
      warning.lost === undefined ? [] : [[warning.code, warning.lost.includes("Orders")]],
    ),
  ).toContainEqual(["model-loss", true]);
});

it("reads a table only Excel's model holds as a read-only table that model pivots and measures calculate over, before and after a model edit", async () => {
  // Orders is loaded by its query into the model alone: no worksheet table holds its rows,
  // so they come from the column store of the kept model part, Customer and Amount for
  // customers 1 and 2. Excel's model relates it to the worksheet table Customers.
  const snapshot = authored({ relationships: [orders_to_customers] });
  const saved = await sheetwriteWorkbookBackend.toXlsxWorkbook(
    { ...snapshot, workbook: { ...snapshot.workbook, queries: [orders_query] } },
    { powerQuery: orders_codec },
  );
  const link = /Id="(\w+)"[^>]*Target="\/xl\/tables\/table2\.xml"/u.exec(
    partText(saved, "xl/worksheets/_rels/sheet1.xml.rels"),
  )?.[1];
  const model_only = withoutSidecar(
    editParts(saved, {
      "xl/tables/table2.xml": null,
      "xl/tables/_rels/table2.xml.rels": null,
      "xl/queryTables/queryTable2.xml": null,
      "[Content_Types].xml": (xml) =>
        xml.replace(
          /<Override PartName="\/xl\/(?:tables\/table2|queryTables\/queryTable2)\.xml"[^>]*\/>/gu,
          "",
        ),
      "xl/worksheets/sheet1.xml": (xml) =>
        xml
          .replace('<tableParts count="2">', '<tableParts count="1">')
          .replace(`<tablePart r:id="${link}"/>`, ""),
      "xl/worksheets/_rels/sheet1.xml.rels": (xml) =>
        xml.replace(new RegExp(`<Relationship Id="${link}"[^>]*/>`, "u"), ""),
    }),
  );
  const { warnings, onWarning: on_warning } = collectWarnings();
  const reopened = await sheetwriteWorkbookBackend.fromXlsxWorkbook(model_only, {
    onWarning: on_warning,
    powerQuery: orders_codec,
  });
  expect(warnings).toEqual([]);
  const model = reopened.workbook.dataModel;
  const orders = model?.storedTables?.[0];
  expect(model?.storedTables).toEqual([
    {
      id: expect.stringMatching(/^excel-model:/u),
      name: "Orders",
      rows: 2,
      columns: [
        { id: "Customer", name: "Customer", type: "whole" },
        { id: "Amount", name: "Amount", type: "whole" },
      ],
      source: { table: expect.any(String) },
    },
  ]);
  const customers = sheetAt(reopened).tables?.find((entry) => entry.name === "Customers");
  if (orders === undefined || customers === undefined) throw new Error("a table is missing");
  const [customer_id = "", region = ""] = customers.columns.map((column) => column.id);
  expect(model?.relationships).toEqual([
    {
      id: expect.any(String),
      from: { table: orders.id, column: "Customer" },
      to: { table: customers.id, column: customer_id },
    },
  ]);

  // A measure and a model pivot over the stored table change the model, which Excel's kept
  // part then no longer describes; the store still reads the rows from it.
  const edited: WorkbookSnapshot = {
    ...reopened,
    workbook: {
      ...reopened.workbook,
      dataModel: {
        ...model,
        relationships: model?.relationships ?? [],
        measures: [
          { id: "total", name: "Total", table: orders.id, formula: "=SUM(Orders[Amount])" },
        ],
        calculatedColumns: [
          { id: "double", name: "Double", table: orders.id, formula: "=[Amount]*2" },
        ],
      },
    },
    sheets: reopened.sheets.map((entry, index) =>
      index === 0
        ? {
            ...entry,
            pivots: [
              {
                id: "orders-by-region",
                name: "Orders by region",
                source: {
                  model: {
                    table: orders.id,
                    fields: [
                      { table: customers.id, column: region },
                      { table: orders.id, column: "Amount" },
                    ],
                  },
                },
                anchor: { row: 4, col: 0 },
                rows: [0],
                columns: [],
                values: [{ field: 1, aggregation: "SUM" }, { measure: "total" }],
              },
            ],
          }
        : entry,
    ),
  };
  const store = SheetwriteStore.fromSnapshot(edited);
  const loaded = Promise.withResolvers<void>();
  const stop = store.on("change", () => {
    if (store.getStoredTableStatus(orders.id)?.status !== "loading") loaded.resolve();
  });
  if (store.getStoredTableStatus(orders.id)?.status !== "loading") loaded.resolve();
  await loaded.promise;
  stop();
  expect(store.getStoredTableStatus(orders.id)).toEqual({ status: "ok" });
  const sheet_id = sheetAt(edited).id;
  expect(store.getPivotResult(sheet_id, "orders-by-region")?.cells).toEqual([
    "Row Labels",
    "Sum of Amount",
    "Total",
    "East",
    10,
    10,
    "West",
    5,
    5,
    "Grand Total",
    15,
    15,
  ]);

  // A save writes the stored table back as its query loads it, with the rows the model stored,
  // in their order, so it loses nothing.
  const export_warnings = collectWarnings();
  const written = await toXlsxWorkbook(store, { onWarning: export_warnings.onWarning });
  store.dispose();
  expect(export_warnings.warnings.filter((warning) => warning.lost !== undefined)).toEqual([]);
  expect(packageProblems(written)).toEqual([]);
  const connections = partText(written, "xl/connections.xml");
  expect(connections).toContain('name="Query - Orders"');
  // No worksheet table is filled from it.
  expect(connections).not.toContain("ModelConnection_Orders");
  // No two rows are equal in a column.
  const rows_of = async (bytes: Uint8Array, id: string) => {
    const part = unzipSync(bytes)["xl/model/item.data"];
    if (!part) throw new Error("no data model part");
    const opened = await OpenExcelModel.open(part);
    const names = opened.table(id).columns.map((column) => column.name);
    const columns = names.map((name) => [name, opened.distinctValues(id, name)]);
    opened.dispose();
    return columns;
  };
  expect(await rows_of(written, "Orders")).toEqual(await rows_of(model_only, orders.source.table));
  const again = await sheetwriteWorkbookBackend.fromXlsxWorkbook(written, {
    powerQuery: orders_codec,
  });
  expect(again.workbook.dataModel?.storedTables?.map((table) => [table.name, table.rows])).toEqual([
    ["Orders", 2],
  ]);
  expect(again.workbook.dataModel?.measures?.map((entry) => entry.name)).toEqual(["Total"]);
  // The calculated column comes back as one, not as a stored column.
  expect(
    again.workbook.dataModel?.calculatedColumns?.map((entry) => [entry.name, entry.formula]),
  ).toEqual([["Double", "=[Amount]*2"]]);

  // Excel's own ID of a table is not its name, but a saved model has only the name. The metadata
  // then keeps the first ID, which the pivot and the measure use.
  const excel_id = "excel-model:Orders_7f3c";
  const renamed = editParts(written, {
    "xl/sharedStrings.xml": (xml) => xml.replaceAll(orders.id, excel_id),
  });
  const with_excel_id = await sheetwriteWorkbookBackend.fromXlsxWorkbook(renamed, {
    powerQuery: orders_codec,
  });
  const reread = with_excel_id.workbook.dataModel;
  expect(reread?.storedTables?.map((table) => [table.id, table.source.table])).toEqual([
    [excel_id, "Orders"],
  ]);
  expect(reread?.measures?.map((entry) => entry.table)).toEqual([excel_id]);
  expect(sheetAt(with_excel_id).pivots?.map((pivot) => pivot.source)).toMatchObject([
    { model: { table: excel_id } },
  ]);
});

it("PROBE two model tables with one sheet name", async () => {
  const file = await sheetwriteWorkbookBackend.toXlsxWorkbook(
    authored({ relationships: [orders_to_customers] }),
  );
  const rename = (name: string): DocumentOp => ({
    op: "updateTable",
    sheet: "data",
    tableId: "orders",
    patch: { name },
  });
  const removal: DocumentOp = { op: "removeTable", sheet: "data", tableId: "customers" };
  const measure: DocumentOp = {
    op: "setMeasure",
    measure: { id: "rows", name: "Rows", table: "orders", formula: "=1" },
  };
  const cases: [string, DocumentOp[]][] = [
    ["a new measure", [measure]],
    ["deleted, a new measure", [removal, measure]],
    ["renamed to another name, a new measure", [rename("Buyers"), measure]],
    ["deleted, the other takes its name", [removal, rename("Customers"), measure]],
  ];
  for (const [what, patches] of cases) {
    const store = SheetwriteStore.fromSnapshot(await fromXlsxWorkbook(file));
    const { warnings, onWarning: on_warning } = collectWarnings();
    try {
      const applied = store.applyTransaction({ patches });
      const saved = await toXlsxWorkbook(store, { onWarning: on_warning });
      const names = [...partText(saved, "xl/workbook.xml").matchAll(/<definedName [^>]*>[^<]*/gu)];
      const connections = [
        ...partText(saved, "xl/connections.xml").matchAll(/<connection id="\d+"[^>]*? name="[^"]*"/gu),
      ];
      const sources = [
        ...partText(saved, "xl/connections.xml").matchAll(/<x15:connection id="[^"]*"><x15:rangePr[^>]*>/gu),
      ];
      console.log(
        `PROBE ${what} | applied ${JSON.stringify(applied).slice(0, 80)}\n  ${names.join("\n  ")}\n  ${connections.join("\n  ")}\n  ${sources.join("\n  ")}\n  problems ${JSON.stringify(packageProblems(saved))}\n  warnings ${JSON.stringify(warnings.map((warning) => warning.message))}`,
      );
    } catch (error) {
      console.log(`PROBE ${what} | THROWS ${String(error)}`);
    }
    store.dispose();
  }
});
