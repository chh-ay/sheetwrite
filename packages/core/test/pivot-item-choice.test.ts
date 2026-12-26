import { describe, expect, it } from "bun:test";

import type { PivotDefinition, PivotFilter } from "../src/index.js";
import { LISTED_ITEMS_MAX, TOO_MANY_ITEMS, withTickedItems } from "../src/pivot-item-choice.js";

const FIELD = 0;

function filtered(filter: PivotFilter | undefined, rows: number[] = []): PivotDefinition {
  return {
    id: "p",
    name: "P",
    source: { table: "t" },
    anchor: { row: 0, col: 0 },
    rows,
    columns: [],
    values: [],
    ...(filter && { filters: [filter, { field: 1 }] }),
  };
}

describe("ticking the items of a pivot's filter", () => {
  const items = ["East", "North", "West"];

  // Recorded in Excel 16.0.20625: a filter only takes new items when it says so.
  it.each([
    ["one unticked", { field: FIELD }, ["East", "West"], { field: FIELD, only: ["East", "West"] }],
    ["all ticked again", { field: FIELD, only: ["East"] }, items, { field: FIELD }],
    [
      "one unticked, with new items",
      { field: FIELD, allBut: [] },
      ["East", "West"],
      { field: FIELD, allBut: ["North"] },
    ],
    [
      "all ticked again, with new items",
      { field: FIELD, allBut: ["North"] },
      items,
      { field: FIELD, allBut: [] },
    ],
  ] as const)("%s", (_name, before, kept, after) => {
    const next = withTickedItems(filtered(before as PivotFilter), FIELD, items, kept);
    // It stays in its place among the report filters.
    expect(next).toMatchObject({ filters: [after, { field: 1 }] });
  });

  it("takes the filter off a row field when everything is ticked", () => {
    const before = filtered({ field: FIELD, only: ["East"] }, [FIELD]);
    expect(withTickedItems(before, FIELD, items, items)).toMatchObject({ filters: [{ field: 1 }] });
  });

  it("doesn't drop the items that no list shows", () => {
    const seen = Array.from({ length: LISTED_ITEMS_MAX + 1 }, (_, index) => index);
    const untick_one = seen.slice(1);
    const at_all = filtered({ field: FIELD });
    expect(withTickedItems(at_all, FIELD, seen, untick_one)).toBe(TOO_MANY_ITEMS);
    expect(withTickedItems(at_all, FIELD, seen, seen)).toEqual(at_all);
    // The others are out already.
    const few = filtered({ field: FIELD, only: [1, 2] });
    expect(withTickedItems(few, FIELD, seen, [1])).toMatchObject({
      filters: [{ field: FIELD, only: [1] }, { field: 1 }],
    });
  });
});
