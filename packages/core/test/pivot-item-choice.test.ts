import { describe, expect, it } from "bun:test";

import type { PivotDefinition, PivotFilter, PivotItemChoice } from "../src/index.js";
import {
  chosenItems,
  LISTED_ITEMS_MAX,
  TOO_MANY_ITEMS,
  withTickedItems,
} from "../src/pivot-item-choice.js";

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

  // The source has no North now, and writes East in capitals.
  it.each<[string, PivotItemChoice, string[], PivotItemChoice]>([
    [
      "adds West",
      { only: ["East", "North"] },
      ["EAST", "West"],
      { only: ["EAST", "West", "North"] },
    ],
    ["leaves East out", { allBut: ["North"] }, ["South", "West"], { allBut: ["North", "EAST"] }],
  ])("keeps an item that the source doesn't have now: %s", (_name, before, kept, after) => {
    const pivot = filtered({ field: FIELD, ...before });
    expect(withTickedItems(pivot, FIELD, ["EAST", "South", "West"], kept)).toMatchObject({
      filters: [{ field: FIELD, ...after }, { field: 1 }],
    });
  });

  it("changes nothing when nothing was ticked or unticked", () => {
    const pivot = filtered({ field: FIELD, only: ["East"] });
    expect(withTickedItems(pivot, FIELD, ["East"], ["East"])).toEqual(pivot);
  });

  it("finds a chosen item that the source writes in another case", () => {
    expect(chosenItems({ only: ["East"] }, ["EAST", "West"])).toEqual(["EAST"]);
    expect(chosenItems({ allBut: ["East"] }, ["EAST", "West"])).toEqual(["West"]);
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
    // Neither may the others come in unseen.
    const at_all_but = filtered({ field: FIELD, allBut: [] });
    expect(withTickedItems(at_all_but, FIELD, seen, [1])).toBe(TOO_MANY_ITEMS);
    // The others are out already.
    const few = filtered({ field: FIELD, only: [1, 2] });
    expect(withTickedItems(few, FIELD, seen, [1])).toMatchObject({
      filters: [{ field: FIELD, only: [1] }, { field: 1 }],
    });
  });
});
