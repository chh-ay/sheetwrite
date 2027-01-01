import { describe, expect, it } from "bun:test";

import {
  FIELD_NAME_TAKEN,
  fieldNameProblem,
  fieldSettingsOf,
  pivotFieldName,
  pivotNameProblem,
  pivotPartRanges,
  valueNameProblem,
  withFieldSettings,
  withGrandTotals,
  withoutFilters,
  withReportLayout,
  withSource,
  withSubtotals,
  withValueSettings,
} from "../src/panels/pivot-dialog-model.js";
import { recommendPivots } from "../src/panels/pivot-recommend.js";
import { PIVOT_GROUP_FIELD_BASE } from "../src/pivot-calculations.js";
import type { PivotDefinition, PivotResultView } from "../src/types/pivot.js";

const HEADERS = ["Region", "Product", "Revenue", "Units"];

const pivot = (overrides: Partial<PivotDefinition> = {}): PivotDefinition => ({
  id: "p1",
  name: "PivotTable1",
  source: { range: { sheet: "s", start: { row: 0, col: 0 }, end: { row: 9, col: 3 } } },
  anchor: { row: 2, col: 6 },
  rows: [0],
  columns: [1],
  values: [
    { field: 2, aggregation: "SUM" },
    { field: 3, aggregation: "SUM", name: "Units sold" },
  ],
  ...overrides,
});

const no_measures = (id: string) => id;

describe("Value Field Settings › Custom Name", () => {
  it.each([
    ["a source field's name", "Revenue", FIELD_NAME_TAKEN],
    ["a source field's name in other case", "REGION", FIELD_NAME_TAKEN],
    ["another value field's custom name", "units SOLD", FIELD_NAME_TAKEN],
    ["another value field's default caption", "Sum of Units", null],
    ["a name with a trailing space, Excel's way around the rule", "Revenue ", null],
    ["a new name", "Total revenue", null],
  ])("for %s returns Excel's answer", (_, name, expected) => {
    expect(valueNameProblem(pivot(), 0, name, HEADERS, no_measures)).toBe(expected);
  });

  it("refuses the default caption another value field shows", () => {
    const two_sums = pivot({
      values: [
        { field: 2, aggregation: "SUM" },
        { field: 3, aggregation: "SUM" },
      ],
    });
    expect(valueNameProblem(two_sums, 0, "Sum of Units", HEADERS, no_measures)).toBe(
      FIELD_NAME_TAKEN,
    );
  });

  it("sets the name, function and format and drops a name or format the dialog cleared", () => {
    const next = withValueSettings(pivot(), 1, { aggregation: "AVERAGE", numberFormat: "0.0" });
    expect(next.values[1]).toEqual({ field: 3, aggregation: "AVERAGE", numberFormat: "0.0" });
    expect(next.values[0]).toEqual({ field: 2, aggregation: "SUM" });
  });
});

describe("PivotTable Name", () => {
  it.each([
    ["an empty name", "", false],
    ["blanks only", "  ", false],
    ["another pivot's name on the sheet, in other case", "SALES", false],
    ["its own name", "PivotTable1", true],
    ["a new name", "Revenue by region", true],
  ])("with %s is accepted: %p", (_, name, accepted) => {
    const sheet_pivots = [pivot(), pivot({ id: "p2", name: "Sales" })];
    expect(pivotNameProblem(sheet_pivots, "p1", name) === null).toBe(accepted);
  });
});

describe("Design › Grand Totals", () => {
  // Excel's totals "for rows" are the Grand Total column; "for columns" the Grand Total row.
  it.each([
    ["off", false, false],
    ["on", true, true],
    ["rows", false, true],
    ["columns", true, false],
  ] as const)("%s shows the total row %p and the total column %p", (choice, row, column) => {
    const next = withGrandTotals(pivot(), choice);
    expect([next.rowTotals, next.columnTotals]).toEqual([row, column]);
  });
});

describe("Change Data Source", () => {
  it("keeps each field by name in the new source and drops the fields it lacks", () => {
    const before = pivot({
      rows: [0],
      columns: [1],
      filters: [{ field: 1, only: ["Pens"] }],
      sort: [{ axis: "rows", field: 0, descending: true }],
    });
    const source = { table: "t-orders" };
    const next = withSource(before, source, HEADERS, ["Units", "region", "Revenue"]);
    const { filters: _product_filter, ...unfiltered } = before;
    expect(next).toEqual({
      ...unfiltered,
      source,
      rows: [1],
      columns: [],
      values: [
        { field: 2, aggregation: "SUM" },
        { field: 0, aggregation: "SUM", name: "Units sold" },
      ],
      sort: [{ axis: "rows", field: 1, descending: true }],
    });
  });
});

describe("Clear Filters", () => {
  it("drops the row and column fields' filters and shows every item of a Filters-area field", () => {
    const filtered = pivot({
      filters: [
        { field: 0, only: ["East"] },
        { field: 3, only: [1] },
        { field: 4, allBut: [2] },
      ],
    });
    // The last one keeps Excel's "Include new items in manual filter".
    expect(withoutFilters(filtered).filters).toEqual([{ field: 3 }, { field: 4, allBut: [] }]);
  });
});

describe("Analyze › Select", () => {
  const result: PivotResultView = {
    status: "ok",
    anchor: { sheet: "s", row: 2, col: 6 },
    rows: 5,
    cols: 4,
    headerRows: 2,
    labelCols: 1,
    pageRows: 0,
    reportCols: 4,
    cells: [],
  };
  const box = (r0: number, c0: number, r1: number, c1: number) => ({
    sheet: "s",
    start: { row: r0, col: c0 },
    end: { row: r1, col: c1 },
  });

  it.each([
    ["entire", [box(2, 6, 6, 9)]],
    ["values", [box(4, 7, 6, 9)]],
    ["labels", [box(2, 7, 3, 9), box(4, 6, 6, 6)]],
  ] as const)("%s selects its part of the output", (part, ranges) => {
    expect(pivotPartRanges(result, "s", part)).toEqual([...ranges]);
  });

  it.each([
    ["entire", [box(2, 6, 9, 9)]],
    ["labelsAndValues", [box(5, 6, 9, 9)]],
    ["values", [box(7, 7, 9, 9)]],
    ["labels", [box(5, 7, 6, 9), box(7, 6, 9, 6)]],
  ] as const)("%s leaves the report filter rows to Entire PivotTable", (part, ranges) => {
    const filtered = { ...result, rows: 8, headerRows: 5, pageRows: 3 };
    expect(pivotPartRanges(filtered, "s", part)).toEqual([...ranges]);
  });
});

describe("Design › Layout", () => {
  it("sets subtotals, form and labels for every field, replacing the per-field settings of the same kind", () => {
    const set = pivot({
      fields: [
        { field: 0, name: "Area", subtotals: "none", subtotalsAtTop: false, layout: "tabular" },
        { field: 1, subtotalsAtTop: true },
      ],
    });
    expect(withSubtotals(set, "bottom")).toMatchObject({
      subtotals: "bottom",
      fields: [{ field: 0, name: "Area", layout: "tabular" }],
    });
    expect(withReportLayout(set, "outline").fields).toEqual([
      { field: 0, name: "Area", subtotals: "none", subtotalsAtTop: false },
      { field: 1, subtotalsAtTop: true },
    ]);
    const one = pivot({ fields: [{ field: 1, subtotals: "none" }] });
    expect(withSubtotals(one, false)).not.toHaveProperty("fields");
  });
});

describe("Field Settings", () => {
  it("shows a field's own settings over the pivot-wide ones", () => {
    const set = pivot({
      layout: "tabular",
      subtotals: "bottom",
      blankRows: true,
      fields: [{ field: 0, name: "Area", repeatLabels: true }],
    });
    expect(fieldSettingsOf(set, 0)).toEqual({
      name: "Area",
      subtotals: "automatic",
      layout: "tabular",
      subtotalsAtTop: false,
      repeatLabels: true,
      blankRowAfter: true,
      pageBreakAfter: false,
    });
    expect(fieldSettingsOf(pivot({ subtotals: false }), 1)).toMatchObject({
      subtotals: "none",
      layout: "compact",
      subtotalsAtTop: true,
    });
  });

  it("replaces the field's settings and keeps the other fields'", () => {
    const set = pivot({
      fields: [
        { field: 0, name: "Area" },
        { field: 1, layout: "outline" },
      ],
    });
    expect(withFieldSettings(set, { field: 0, subtotals: "none" }).fields).toEqual([
      { field: 1, layout: "outline" },
      { field: 0, subtotals: "none" },
    ]);
  });

  it.each([
    ["another source field's name", "product", FIELD_NAME_TAKEN],
    ["a value field's default caption", "Sum of Revenue", FIELD_NAME_TAKEN],
    ["a value field's custom name", "UNITS SOLD", FIELD_NAME_TAKEN],
    ["another field's custom name", "Item", FIELD_NAME_TAKEN],
    ["its own source name in other case", "REGION", null],
    ["a new name", "Area", null],
  ])("refuses a custom name that is %s as Excel does", (_, name, expected) => {
    const set = pivot({ fields: [{ field: 1, name: "Item" }] });
    expect(fieldNameProblem(set, 0, name, HEADERS, no_measures)).toBe(expected);
  });

  it("names a grouped field as Excel's field list does", () => {
    const grouped = pivot({
      groups: [
        { field: 0, dates: { by: "months" } },
        { field: 1, name: "Line", numbers: { by: 5 } },
      ],
    });
    expect(pivotFieldName(grouped, HEADERS, PIVOT_GROUP_FIELD_BASE)).toBe("Months (Region)");
    expect(pivotFieldName(grouped, HEADERS, PIVOT_GROUP_FIELD_BASE + 1)).toBe("Line");
  });
});

describe("Value Field Settings › Show Values As", () => {
  it("sets a calculation, keeps it when absent and drops it for No Calculation", () => {
    const percent = { calculation: "percentOf", baseField: 0, baseItem: "previous" } as const;
    const shown = withValueSettings(pivot(), 0, { showValuesAs: percent });
    expect(shown.values[0]).toEqual({ field: 2, aggregation: "SUM", showValuesAs: percent });
    expect(withValueSettings(shown, 0, { aggregation: "AVERAGE" }).values[0]).toMatchObject({
      showValuesAs: percent,
    });
    expect(withValueSettings(shown, 0, { showValuesAs: null }).values[0]).toEqual({
      field: 2,
      aggregation: "SUM",
    });
  });
});

describe("Recommended PivotTables", () => {
  it("sums each number by each few-item category, and never treats dates or IDs as numbers to sum", () => {
    const rows = 500;
    const titles = recommendPivots(
      [
        { index: 0, header: "Order", kind: "text", distinct: rows },
        { index: 1, header: "Date", kind: "date", distinct: 300 },
        { index: 2, header: "Region", kind: "text", distinct: 4 },
        { index: 3, header: "Product", kind: "text", distinct: 12 },
        { index: 4, header: "Revenue", kind: "number", distinct: 480 },
        { index: 5, header: "Ship month", kind: "date", distinct: 12 },
      ],
      rows,
    ).map((recommendation) => recommendation.title);
    expect(titles).toEqual([
      "Sum of Revenue by Region",
      "Sum of Revenue by Product",
      "Sum of Revenue by Ship month",
      "Sum of Revenue by Region and Product",
      "Count of Region by Region",
      "Count of Product by Product",
    ]);
  });
});
