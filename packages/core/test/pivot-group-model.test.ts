import { describe, expect, it } from "bun:test";

import {
  fieldSortOf,
  formulaFieldName,
  withCalculatedField,
  withDateGroups,
  withFieldSort,
  withGroupSelection,
  withNumberGroups,
  withoutCalculatedField,
  withoutGroup,
} from "../src/panels/pivot-group-model.js";
import { PIVOT_CALCULATED_FIELD_BASE, PIVOT_GROUP_FIELD_BASE } from "../src/pivot-calculations.js";
import type { PivotDefinition } from "../src/types/pivot.js";

const HEADERS = ["Date", "Region", "Amount", "Cost"];
const DATE = 0;
const REGION = 1;
const AMOUNT = 2;
const G = PIVOT_GROUP_FIELD_BASE;
const C = PIVOT_CALCULATED_FIELD_BASE;

const pivot = (overrides: Partial<PivotDefinition> = {}): PivotDefinition => ({
  id: "p1",
  name: "Sales",
  source: { range: { sheet: "s", start: { row: 0, col: 0 }, end: { row: 9, col: 3 } } },
  anchor: { row: 0, col: 6 },
  rows: [REGION, DATE],
  columns: [],
  values: [{ field: AMOUNT, aggregation: "SUM" }],
  ...overrides,
});

describe("Grouping dialog › dates", () => {
  it("puts one grouped field per checked part in the field's place, largest first, the smallest keeping its name", () => {
    const next = withDateGroups(
      pivot({ sort: [{ axis: "rows", field: DATE, descending: true }] }),
      DATE,
      { parts: ["months", "years"], start: 45292 },
      HEADERS,
    );
    expect(next.groups).toEqual([
      { field: DATE, name: "Years", dates: { by: "years", start: 45292 } },
      { field: DATE, name: "Date", dates: { by: "months", start: 45292 } },
    ]);
    expect(next.rows).toEqual([REGION, G, G + 1]);
    expect(next.sort).toEqual([{ axis: "rows", field: G + 1, descending: true }]);
  });

  it("keeps a number of days only when Days is the one part, and regrouping replaces the old grouping", () => {
    const by_days = withDateGroups(pivot(), DATE, { parts: ["days"], days: 7 }, HEADERS);
    expect(by_days.groups).toEqual([{ field: DATE, name: "Date", dates: { by: "days", days: 7 } }]);
    expect(by_days.rows).toEqual([REGION, G]);

    const regrouped = withDateGroups(by_days, G, { parts: ["quarters", "days"], days: 7 }, HEADERS);
    expect(regrouped.groups).toEqual([
      { field: DATE, name: "Quarters", dates: { by: "quarters" } },
      { field: DATE, name: "Date", dates: { by: "days" } },
    ]);
    expect(regrouped.rows).toEqual([REGION, G, G + 1]);
  });
});

describe("Grouping dialog › numbers and Ungroup", () => {
  it("groups numbers in the field's place and Ungroup gives the field back there", () => {
    const by_amount = pivot({ rows: [AMOUNT, REGION], values: [{ field: 3, aggregation: "SUM" }] });
    const grouped = withNumberGroups(by_amount, AMOUNT, { by: 100, start: 0 });
    expect(grouped.groups).toEqual([{ field: AMOUNT, numbers: { by: 100, start: 0 } }]);
    expect(grouped.rows).toEqual([G, REGION]);
    expect(withoutGroup(grouped, G)).toEqual(by_amount);
  });

  it("renumbers the groups after the one Ungroup removes", () => {
    const two = withGroupSelection(
      withNumberGroups(pivot({ rows: [AMOUNT, REGION] }), AMOUNT, { by: 10 }),
      REGION,
      ["East"],
      HEADERS,
    );
    expect(two.rows).toEqual([G, G + 1, REGION]);
    const back = withoutGroup(two, G);
    expect(back.rows).toEqual([AMOUNT, G, REGION]);
    expect(back.groups).toEqual([
      { field: REGION, name: "Region2", items: [{ name: "Group1", items: ["East"] }] },
    ]);
  });
});

describe("Group Selection", () => {
  it("makes Group1 of a new Region2 field outside the field, then Group2 in the same field", () => {
    const first = withGroupSelection(pivot(), REGION, ["East", "West"], HEADERS);
    expect(first.groups).toEqual([
      { field: REGION, name: "Region2", items: [{ name: "Group1", items: ["East", "West"] }] },
    ]);
    expect(first.rows).toEqual([G, REGION, DATE]);

    const second = withGroupSelection(first, REGION, ["West", "North"], HEADERS);
    expect(second.groups?.[0]).toEqual({
      field: REGION,
      name: "Region2",
      items: [
        { name: "Group1", items: ["East"] },
        { name: "Group2", items: ["West", "North"] },
      ],
    });
    expect(second.rows).toEqual(first.rows);
  });

  it("Ungroup on a group name removes that group, and on its last one the grouped field", () => {
    const grouped = withGroupSelection(
      withGroupSelection(pivot(), REGION, ["East"], HEADERS),
      REGION,
      ["West"],
      HEADERS,
    );
    const one_left = withoutGroup(grouped, G, "Group1");
    expect(one_left.groups?.[0]).toMatchObject({ items: [{ name: "Group2", items: ["West"] }] });
    expect(withoutGroup(one_left, G, "Group2")).toEqual(pivot());
  });
});

describe("Insert Calculated Field", () => {
  it("adds a calculated field with its Sum value, modifies it by name and deletes it with its value", () => {
    const added = withCalculatedField(pivot(), "Margin", "= Amount - Cost");
    expect(added.calculatedFields).toEqual([{ name: "Margin", formula: "= Amount - Cost" }]);
    expect(added.values).toEqual([
      { field: AMOUNT, aggregation: "SUM" },
      { field: C, aggregation: "SUM" },
    ]);

    const modified = withCalculatedField(added, "margin", "= Amount * 2");
    expect(modified.calculatedFields).toEqual([{ name: "Margin", formula: "= Amount * 2" }]);
    expect(modified.values).toEqual(added.values);

    expect(withoutCalculatedField(modified, "Margin")).toEqual(pivot());
  });

  it("renumbers later calculated fields and value sorts when one is deleted", () => {
    const two = withCalculatedField(withCalculatedField(pivot(), "A", "= 1"), "B", "= 2");
    const sorted = withFieldSort(two, "rows", REGION, { order: "descending", by: 2 });
    const left = withoutCalculatedField(sorted, "A");
    expect(left.values).toEqual([
      { field: AMOUNT, aggregation: "SUM" },
      { field: C, aggregation: "SUM" },
    ]);
    expect(left.sort).toEqual([
      { axis: "rows", field: REGION, descending: true, byValue: { value: 1 } },
    ]);
  });

  it("quotes a field name of more than one word, as the Fields list inserts it", () => {
    expect(formulaFieldName("Amount")).toBe("Amount");
    expect(formulaFieldName("Unit Price")).toBe("'Unit Price'");
  });
});

describe("Sort", () => {
  it("sorts a field by a value field in a column, by its labels, or leaves it in manual order", () => {
    const by_value = withFieldSort(pivot(), "rows", REGION, { order: "ascending", by: 0 }, ["Q1"]);
    expect(by_value.sort).toEqual([
      { axis: "rows", field: REGION, descending: false, byValue: { value: 0, column: ["Q1"] } },
    ]);
    expect(fieldSortOf(by_value, "rows", REGION)).toEqual({ order: "ascending", by: 0 });

    const by_label = withFieldSort(by_value, "rows", REGION, { order: "descending", by: "labels" });
    expect(by_label.sort).toEqual([{ axis: "rows", field: REGION, descending: true }]);
    expect(withFieldSort(by_label, "rows", REGION, { order: "manual" }).sort).toBeUndefined();
  });
});
