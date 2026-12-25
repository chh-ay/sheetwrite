import { expect, it } from "bun:test";

import type { StoredTable } from "@sheetwrite/core";
import { type ExcelModelColumn, OpenExcelModel } from "@sheetwrite/core/codec";

import { writeItemData } from "../src/model/item-data.js";
import { storedModelColumns } from "../src/model/stored-table-write.js";
import { modelFile } from "./model-rules.js";

/** Excel cuts a table's columns into segments of this many rows. */
const SEGMENT_ROWS = 1_048_576;

/** The value of row `row` of `column`, as its encoding gives it; `null` for a blank. */
function value(column: ExcelModelColumn | undefined, row: number): string | number | null {
  const id = column?.ids[row] ?? 2;
  const values = column?.values;
  if (values === undefined || id < 3) return null;
  if (values.encoding === "scaled") return (id + values.base) / values.magnitude;
  return (values.encoding === "numbers" ? values.numbers : values.texts)[id - 3] ?? null;
}

it("writes a stored table of more than 1,048,576 rows in segments as Excel cuts them, every row as it was stored", async () => {
  const rows = SEGMENT_ROWS + 5;
  // A value-encoded column (cents), a text column with blanks, and a column of blanks only.
  const cents = new Int32Array(rows);
  const region = new Int32Array(rows);
  const empty = new Int32Array(rows).fill(2);
  for (let row = 0; row < rows; row += 1) {
    cents[row] = 3 + (row % 1000) * 7;
    region[row] = row % 5 === 0 ? 2 : 3 + (row % 3);
  }
  const table: StoredTable = {
    id: "excel-model:Sales_1",
    name: "Sales",
    rows,
    columns: [
      { id: "Amount", name: "Amount", type: "decimal" },
      { id: "Region", name: "Region", type: "text" },
      { id: "Empty", name: "Empty", type: "text" },
    ],
    source: { table: "Sales_1" },
  };
  const stored: ExcelModelColumn[] = [
    { ids: cents, values: { encoding: "scaled", base: -3, magnitude: 100 } },
    { ids: region, values: { encoding: "texts", texts: ["East", "West", "North"] } },
    { ids: empty, values: { encoding: "numbers", numbers: new Float64Array() } },
  ];
  const part = writeItemData({
    databaseId: "5e3e0000-0000-4000-8000-000000000001",
    tables: [
      {
        name: "Sales",
        columns: storedModelColumns(table, stored),
        query: {
          name: "Sales",
          connection: "Query - Sales",
          dataSourceId: "5e3e0000-0000-4000-8000-000000000002",
        },
      },
    ],
    relationships: [],
    measures: [],
  });

  const store = new TextDecoder().decode(
    modelFile(part, (path) => path.endsWith("\\Sales.0.tbl.xml")),
  );
  // Each column data file, the row number's too, holds two segments: 1,048,576 rows, then 5.
  const segment_counts = [...store.matchAll(/<SegmentCount xsi:type="xsd:int">(\d+)</gu)];
  expect(segment_counts.map((match) => match[1])).toEqual(["2", "2", "2", "2"]);
  expect(store).toContain(
    `<RecordsPerSegment xsi:type="xsd:long">${SEGMENT_ROWS}</RecordsPerSegment>`,
  );

  const opened = await OpenExcelModel.open(part);
  const names = table.columns.map((column) => column.name);
  const written = opened.columns("Sales", names);
  expect(opened.table("Sales").rows).toBe(rows);
  opened.dispose();
  for (const [index, column] of stored.entries()) {
    for (const row of [0, 1, 4, 5, SEGMENT_ROWS - 1, SEGMENT_ROWS, rows - 1]) {
      expect([names[index], row, value(written[index], row)]).toEqual([
        names[index],
        row,
        value(column, row),
      ]);
    }
  }
});
