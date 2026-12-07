import { expect, it } from "bun:test";

import { encodePivotPayload } from "../../packages/core/src/pivot.js";
import { measurePivotFixturePayload, pivotFixturePayload } from "../src/formula-fixtures.js";

const SOURCE_HANDLE = 3;
const SOURCE_ROWS = 100;
const LAST_FIELD = 5;

// The pivot fixtures pack their definition by hand, so the harness depends on
// no core module; core's encoder is the wire format `setPivots` reads.
it("packs the pivot fixture as core packs the same pivot for setPivots", () => {
  const { numbers, strings } = encodePivotPayload(
    [
      {
        id: "pivot",
        name: "Pivot",
        source: {
          range: {
            sheet: "source",
            start: { row: 0, col: 0 },
            end: { row: SOURCE_ROWS, col: LAST_FIELD },
          },
        },
        anchor: { row: 0, col: 0 },
        rows: [0, 1, 2],
        columns: [3],
        values: [
          { field: 4, aggregation: "SUM" },
          { field: 5, aggregation: "AVERAGE" },
        ],
      },
    ],
    () => SOURCE_HANDLE,
    true,
  );

  expect(strings).toEqual(["pivot"]);
  expect([
    ...pivotFixturePayload(SOURCE_HANDLE, SOURCE_ROWS, {
      rowFields: [0, 1, 2],
      colFields: [3],
      values: [
        [4, 0],
        [5, 2],
      ],
    }),
  ]).toEqual([...numbers]);
});

it("packs the measure pivot fixture as core packs the same model pivot", () => {
  const columns = ["region", "quarter", "amount", "qty"];
  const expected = encodePivotPayload(
    [
      {
        id: "pivot",
        name: "Pivot",
        source: {
          model: {
            table: "orders",
            fields: columns.map((column) => ({ table: "orders", column })),
          },
        },
        anchor: { row: 0, col: 0 },
        rows: [0],
        columns: [1],
        values: [{ measure: "m0" }, { measure: "m1" }],
        rowTotals: false,
        columnTotals: false,
        subtotals: false,
      },
    ],
    () => undefined,
    true,
  );
  const actual = measurePivotFixturePayload();

  expect(actual.strings).toEqual(expected.strings);
  expect([...actual.numbers]).toEqual([...expected.numbers]);
});
