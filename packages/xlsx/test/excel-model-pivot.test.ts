import { beforeAll, expect, it } from "bun:test";

import {
  fromXlsxWorkbook,
  initSheetwrite,
  type PivotDefinition,
  toXlsxWorkbook,
  type WorkbookSnapshot,
} from "@sheetwrite/core";

import { xlsxAddon } from "../src/index.js";
import { packageProblems } from "./raw-opc.js";
import {
  book,
  collectWarnings,
  editParts,
  partText,
  range,
  sheet,
  sheetAt,
  withoutSidecar,
} from "./workbook-fixtures.js";

beforeAll(async () => {
  await initSheetwrite({ addons: [xlsxAddon()] });
});

const PIVOT_PART = "xl/pivotTables/pivotTable1.xml";

/**
 * Orders (Customer, Product, Amount) related to Customers (ID, Region), a
 * Total measure, and `pivot` on a Report sheet.
 */
function workbook(pivot: PivotDefinition): WorkbookSnapshot {
  return book(
    [
      sheet(
        "data",
        "Data",
        [
          ["Customer", "Product", "Amount", null, "ID", "Region"],
          [1, "Pen", 10, null, 1, "East"],
          [2, "Ink", 5, null, 2, "West"],
          [3, "Pad", 2, null, 3, "North"],
          [1, "Ink", 4, null, null, null],
        ],
        {
          tables: [
            {
              id: "orders",
              name: "Orders",
              range: range("data", 0, 0, 4, 2),
              columns: [
                { id: "customer", name: "Customer" },
                { id: "product", name: "Product" },
                { id: "amount", name: "Amount" },
              ],
              headerRow: true,
              totalsRow: false,
            },
            {
              id: "customers",
              name: "Customers",
              range: range("data", 0, 4, 3, 5),
              columns: [
                { id: "id", name: "ID" },
                { id: "region", name: "Region" },
              ],
              headerRow: true,
              totalsRow: false,
            },
          ],
        },
      ),
      sheet("report", "Report", [], { rowCount: 20, pivots: [pivot] }),
    ],
    {
      dataModel: {
        relationships: [
          {
            id: "orders-customers",
            from: { table: "orders", column: "customer" },
            to: { table: "customers", column: "id" },
          },
        ],
        measures: [
          { id: "total", name: "Total", table: "orders", formula: "=SUM(Orders[Amount])" },
        ],
      },
    },
  );
}

/** A pivot as names: its fields as `Table[Column]` and its measures by name, IDs aside. */
function named(snapshot: WorkbookSnapshot, pivot: PivotDefinition | undefined) {
  if (pivot === undefined || !("model" in pivot.source)) return pivot;
  const { model } = pivot.source;
  const tables = snapshot.sheets.flatMap((entry) => entry.tables ?? []);
  const field_names = model.fields.map(({ table, column }) => {
    const found = tables.find((candidate) => candidate.id === table);
    return `${found?.name}[${found?.columns.find((entry) => entry.id === column)?.name}]`;
  });
  const measures = snapshot.workbook.dataModel?.measures ?? [];
  return {
    name: pivot.name,
    base: tables.find((candidate) => candidate.id === model.table)?.name,
    rows: pivot.rows.map((field) => field_names[field]),
    columns: pivot.columns.map((field) => field_names[field]),
    values: pivot.values.map((value) =>
      "measure" in value
        ? measures.find((measure) => measure.id === value.measure)?.name
        : `${value.aggregation} ${field_names[value.field]}`,
    ),
    filters: (pivot.filters ?? []).map((filter) => [field_names[filter.field], filter.values]),
    valuesOnRows: pivot.valuesOnRows === true,
  };
}

const by_region: PivotDefinition = {
  id: "by-region",
  name: "By region",
  source: {
    model: {
      table: "orders",
      fields: [
        { table: "customers", column: "region" },
        { table: "orders", column: "product" },
        { table: "orders", column: "amount" },
      ],
    },
  },
  anchor: { row: 0, col: 0 },
  rows: [0],
  columns: [],
  values: [{ measure: "total" }, { field: 2, aggregation: "MAX" }],
  // A manual filter of the row field, and a report filter that shows two items.
  filters: [
    { field: 0, values: ["East", "West"] },
    { field: 1, values: ["Ink", "Pen"] },
  ],
};

it("reads Excel's own pivot over the data model as a model pivot, and writes it again", async () => {
  const saved = await toXlsxWorkbook(workbook(by_region));
  expect(packageProblems(saved)).toEqual([]);
  // Excel's file has no Sheetwrite metadata: the pivot comes from its OLAP parts.
  const from_excel = await fromXlsxWorkbook(withoutSidecar(saved));
  const expected = {
    name: "By region",
    base: "Orders",
    rows: ["Customers[Region]"],
    columns: [],
    values: ["Total", "MAX Orders[Amount]"],
    filters: [
      ["Customers[Region]", ["East", "West"]],
      ["Orders[Product]", ["Ink", "Pen"]],
    ],
    valuesOnRows: false,
  };
  expect(named(from_excel, sheetAt(from_excel, 1).pivots?.[0])).toEqual(expected);

  const { warnings, onWarning: on_warning } = collectWarnings();
  const again = await toXlsxWorkbook(from_excel, { onWarning: on_warning });
  expect(warnings).toEqual([]);
  const reopened = await fromXlsxWorkbook(withoutSidecar(again));
  expect(named(reopened, sheetAt(reopened, 1).pivots?.[0])).toEqual(expected);
});

it("reads a report filter at (All) as keeping every item of its column", async () => {
  const all_products: PivotDefinition = {
    ...by_region,
    filters: [{ field: 1, values: ["Ink", "Pad", "Pen"] }],
  };
  const from_excel = await fromXlsxWorkbook(
    withoutSidecar(await toXlsxWorkbook(workbook(all_products))),
  );
  expect(partText(await toXlsxWorkbook(from_excel), PIVOT_PART)).toContain(
    'name="[Orders].[Product].[All]"',
  );
  const pivot = sheetAt(from_excel, 1).pivots?.[0];
  expect(pivot?.filters?.map((filter) => [...filter.values].sort())).toEqual([
    ["Ink", "Pad", "Pen"],
  ]);
});

it("keeps Excel's model pivot opaque when it uses what the model pivot writer cannot write", async () => {
  const saved = withoutSidecar(await toXlsxWorkbook(workbook(by_region)));
  // Conditional formats on the pivot, which the model pivot writer would drop.
  const formatted = editParts(saved, {
    [PIVOT_PART]: (xml) =>
      xml.replace("<pivotTableStyleInfo", '<conditionalFormats count="0"/><pivotTableStyleInfo'),
  });
  const { warnings, onWarning: on_warning } = collectWarnings();
  const from_excel = await fromXlsxWorkbook(formatted, { onWarning: on_warning });
  expect(sheetAt(from_excel, 1).pivots).toBeUndefined();
  expect(warnings.some((warning) => warning.part === PIVOT_PART)).toBe(true);
  expect(partText(await toXlsxWorkbook(from_excel), PIVOT_PART)).toContain("<conditionalFormats");
});
