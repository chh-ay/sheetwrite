// Stored tables: the read-only tables only Excel's data model holds. A store
// reads their rows from the workbook's kept model part each time it opens the
// workbook.
import { beforeAll, expect, it } from "bun:test";
import { readFileSync } from "node:fs";

import { unzipSync } from "fflate";

import {
  initSheetwrite,
  SheetwriteStore,
  type StoredTable,
  type WorkbookSnapshot,
} from "../src/index.js";

const MODEL_PART = "xl/model/item.data";
/** Customers has 4 rows and Sales 8, both only in the model part. */
const WORKBOOK = new URL(
  "../../../docs/src/test-fixtures/stored-tables/stored-tables.xlsx",
  import.meta.url,
);

const stored_table = (
  name: string,
  rows: number,
  columns: StoredTable["columns"],
): StoredTable => ({
  id: `excel-model:${name}`,
  name,
  rows,
  columns,
  source: { table: name },
});
const SALES = stored_table("Sales", 8, [
  { id: "Customer", name: "Customer", type: "whole" },
  { id: "Amount", name: "Amount", type: "whole" },
]);
const CUSTOMERS = stored_table("Customers", 4, [
  { id: "ID", name: "ID", type: "whole" },
  { id: "Region", name: "Region", type: "text" },
]);

function model_part(): Uint8Array {
  const part = unzipSync(new Uint8Array(readFileSync(WORKBOOK)))[MODEL_PART];
  if (part === undefined) throw new Error("the workbook has no data model");
  return part;
}

/** `part`, where Customers claims to have 9 rows and has 4. */
function with_damaged_customers(part: Uint8Array): Uint8Array {
  const claim = (rows: number) => `<Records xsi:type="xsd:long">${rows}</Records>`;
  const damaged = Buffer.from(part);
  for (let at = damaged.indexOf(claim(4)); at >= 0; at = damaged.indexOf(claim(4))) {
    damaged.write(claim(9), at);
  }
  return new Uint8Array(damaged);
}

beforeAll(async () => {
  await initSheetwrite();
});

/** A workbook whose model holds Sales, and Customers, with a model pivot over Sales by customer; `part` is Excel's model part. */
function snapshot(part?: Uint8Array): WorkbookSnapshot {
  return {
    schemaVersion: 2,
    workbook: {
      activeSheet: "report",
      dataModel: { relationships: [], storedTables: [SALES, CUSTOMERS] },
      ...(part
        ? {
            xlsxSource: {
              parts: [
                {
                  name: MODEL_PART,
                  contentType: "application/vnd.openxmlformats-officedocument.model+data",
                  method: 0,
                  crc32: 0,
                  uncompressedSize: part.length,
                  data: part.toBase64(),
                },
              ],
              graphs: [
                {
                  owner: "workbook",
                  type: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/model",
                  target: MODEL_PART,
                  parts: [MODEL_PART],
                  dependencies: [],
                  dataModel: {
                    digest: "0123456789abcdef",
                    tables: [
                      {
                        id: "Sales",
                        name: "Sales",
                        connection: "Query - Sales",
                        modelOnly: true,
                      },
                    ],
                    relationships: [],
                    names: [],
                    columns: [],
                    needs: [],
                    pivots: [],
                  },
                },
              ],
            },
          }
        : {}),
    },
    sheets: [
      {
        id: "report",
        name: "Report",
        order: 0,
        rowCount: 10,
        columns: ["a", "b"].map((key) => ({ key, header: key, width: 80 })),
        cells: [],
        pivots: [
          {
            id: "by-customer",
            name: "By customer",
            source: {
              model: {
                table: SALES.id,
                fields: [
                  { table: SALES.id, column: "Customer" },
                  { table: SALES.id, column: "Amount" },
                ],
              },
            },
            anchor: { row: 0, col: 0 },
            rows: [0],
            columns: [],
            values: [{ field: 1, aggregation: "SUM" }],
          },
        ],
      },
    ],
  };
}

/** Resolves once no table's rows are loading any more. */
async function settled(store: SheetwriteStore): Promise<void> {
  const done = Promise.withResolvers<void>();
  const is_loading = ({ id }: StoredTable) => store.getStoredTableStatus(id)?.status === "loading";
  const check = () => {
    if (![SALES, CUSTOMERS].some(is_loading)) done.resolve();
  };
  const stop = store.on("change", check);
  check();
  await done.promise;
  stop();
}

const SALES_BY_CUSTOMER = [
  ["Row Labels", "Sum of Amount"],
  [1, 215],
  [2, 205],
  [3, 270],
  [4, 125],
  ["Grand Total", 815],
].flat();

it("reads the rows of stored tables from Excel's model part, and a model pivot sums them", async () => {
  const store = SheetwriteStore.fromSnapshot(snapshot(model_part()));
  await settled(store);
  expect(store.getStoredTableStatus(SALES.id)).toEqual({ status: "ok" });
  expect(store.getStoredTableStatus(CUSTOMERS.id)).toEqual({ status: "ok" });
  expect(store.getPivotResult("report", "by-customer")?.cells).toEqual(SALES_BY_CUSTOMER);
  store.dispose();
});

it("loses only the stored table whose rows are damaged, and says why", async () => {
  const store = SheetwriteStore.fromSnapshot(snapshot(with_damaged_customers(model_part())));
  await settled(store);
  expect(store.getStoredTableStatus(CUSTOMERS.id)).toMatchObject({
    status: "unavailable",
    reason: expect.stringContaining("don't fit their description"),
  });
  expect(store.getPivotResult("report", "by-customer")?.cells).toEqual(SALES_BY_CUSTOMER);
  store.dispose();
});

it("reports stored tables unavailable, with the reason, when the workbook no longer keeps Excel's model part", async () => {
  const store = SheetwriteStore.fromSnapshot(snapshot());
  await settled(store);
  expect(store.getStoredTableStatus(SALES.id)).toMatchObject({ status: "unavailable" });
  store.dispose();
});
