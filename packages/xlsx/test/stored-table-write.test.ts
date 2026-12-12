import { expect, it } from "bun:test";

import type { DecodedStoredColumn, DecodedStoredTable, StoredTable } from "@sheetwrite/core";

import { readBackupFile } from "../src/model/backup-read.js";
import { writeItemData } from "../src/model/item-data.js";
import { decodeStoredTables, readStoredTables } from "../src/model/stored-table-read.js";
import { storedModelColumns } from "../src/model/stored-table-write.js";

/** Excel cuts a table's columns into segments of this many rows. */
const SEGMENT_ROWS = 1_048_576;
const MAX_BYTES = 1 << 28;

/** The value of row `row` of `column`, as its encoding gives it; `null` for a blank. */
function value(column: DecodedStoredColumn | undefined, row: number): string | number | null {
  const id = column?.ids[row] ?? 2;
  const values = column?.values;
  if (values === undefined || id < 3) return null;
  if (values.encoding === "arithmetic") return (id + values.base) / values.magnitude;
  if (values.encoding === "numbers") return values.numbers[id - 3] ?? null;
  return values.text.slice(values.ends[id - 4] ?? 0, values.ends[id - 3]);
}

it("writes a stored table of more than 1,048,576 rows in segments as Excel cuts them, every row as it was stored", () => {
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
  const decoded: DecodedStoredTable = {
    id: table.id,
    rows,
    columns: [
      { id: "Amount", ids: cents, values: { encoding: "arithmetic", base: -3, magnitude: 100 } },
      {
        id: "Region",
        ids: region,
        values: { encoding: "text", text: "EastWestNorth", ends: Uint32Array.of(4, 8, 13) },
      },
      { id: "Empty", ids: empty, values: { encoding: "numbers", numbers: new Float64Array() } },
    ],
  };
  const part = writeItemData({
    databaseId: "5e3e0000-0000-4000-8000-000000000001",
    tables: [
      {
        name: "Sales",
        columns: storedModelColumns(table, decoded),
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
    readBackupFile(part, (path) => path.endsWith("\\Sales.0.tbl.xml"), MAX_BYTES),
  );
  // Each column data file, the row number's too, holds two segments: 1,048,576 rows, then 5.
  const segment_counts = [...store.matchAll(/<SegmentCount xsi:type="xsd:int">(\d+)</gu)];
  expect(segment_counts.map((match) => match[1])).toEqual(["2", "2", "2", "2"]);
  expect(store).toContain(
    `<RecordsPerSegment xsi:type="xsd:long">${SEGMENT_ROWS}</RecordsPerSegment>`,
  );

  const [read] = readStoredTables(part, [{ id: "Sales", name: "Sales" }], MAX_BYTES);
  if (!read) throw new Error("the table store cannot be read");
  expect(read.rows).toBe(rows);
  const [again] = decodeStoredTables(part, [read], MAX_BYTES);
  for (const [index, column] of decoded.columns.entries()) {
    const written = again?.columns[index];
    for (const row of [0, 1, 4, 5, SEGMENT_ROWS - 1, SEGMENT_ROWS, rows - 1]) {
      expect([column.id, row, value(written, row)]).toEqual([column.id, row, value(column, row)]);
    }
  }
});
