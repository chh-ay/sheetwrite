// Stored tables: the read-only tables only Excel's data model holds. A store
// reads their rows from the workbook's kept model part through the XLSX
// add-on's model store reader each time it opens the workbook.
import { afterAll, beforeAll, expect, it } from "bun:test";

import {
  type DecodedStoredTable,
  initSheetwrite,
  SheetwriteStore,
  type StoredTable,
  type WorkbookSnapshot,
  type XlsxModelStoreReader,
} from "../src/index.js";
import { setXlsxModelStoreReader } from "../src/xlsx-slots.js";

const SALES: StoredTable = {
  id: "excel-model:Sales_1",
  name: "Sales",
  rows: 3,
  columns: [
    { id: "Region", name: "Region", type: "text" },
    { id: "Amount", name: "Amount", type: "whole" },
  ],
  source: { table: "Sales_1" },
};

/** Sales' rows as Excel stores them: Region by a text dictionary, Amount by value encoding. */
const SALES_ROWS: DecodedStoredTable = {
  id: SALES.id,
  rows: 3,
  columns: [
    {
      id: "Region",
      ids: Int32Array.of(3, 4, 3),
      values: { encoding: "text", text: "EastWest", ends: Uint32Array.of(4, 8) },
    },
    {
      id: "Amount",
      ids: Int32Array.of(13, 8, 5),
      values: { encoding: "arithmetic", base: -3, magnitude: 1 },
    },
  ],
};

const MODEL_PART = "xl/model/item.data";

/** A host's reader: it hands back Sales' rows for the kept model part. */
const reader: XlsxModelStoreReader = {
  decodeStoredTables: async (part, tables) => {
    expect(part.name).toBe(MODEL_PART);
    return tables.map(() => SALES_ROWS);
  },
};

beforeAll(async () => {
  await initSheetwrite({
    addons: [
      { name: "test-model-store", setup: (context) => context.xlsx({ modelStore: reader }) },
    ],
  });
});
afterAll(() => setXlsxModelStoreReader(null));

/** A workbook whose model holds Sales, with a model pivot over it by region; `kept` keeps the model part. */
function snapshot(kept: boolean): WorkbookSnapshot {
  return {
    schemaVersion: 2,
    workbook: {
      activeSheet: "report",
      dataModel: { relationships: [], storedTables: [SALES] },
      ...(kept
        ? {
            xlsxSource: {
              parts: [
                {
                  name: MODEL_PART,
                  contentType: "application/vnd.openxmlformats-officedocument.model+data",
                  method: 0,
                  crc32: 0,
                  uncompressedSize: 0,
                  data: "",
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
                        id: "Sales_1",
                        name: "Sales",
                        connection: "Query - Sales",
                        modelOnly: true,
                      },
                    ],
                    relationships: [],
                    names: [],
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
            id: "by-region",
            name: "By region",
            source: {
              model: {
                table: SALES.id,
                fields: [
                  { table: SALES.id, column: "Region" },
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

/** Resolves once Sales' rows are no longer loading. */
async function settled(store: SheetwriteStore): Promise<void> {
  const done = Promise.withResolvers<void>();
  const check = () => {
    if (store.getStoredTableStatus(SALES.id)?.status !== "loading") done.resolve();
  };
  const stop = store.on("change", check);
  check();
  await done.promise;
  stop();
}

it("reads a stored table's rows through the XLSX add-on's reader, and a model pivot sums them", async () => {
  const store = SheetwriteStore.fromSnapshot(snapshot(true));
  await settled(store);
  expect(store.getStoredTableStatus(SALES.id)).toEqual({ status: "ok" });
  expect(store.getPivotResult("report", "by-region")?.cells).toEqual([
    "Row Labels",
    "Sum of Amount",
    "East",
    12,
    "West",
    5,
    "Grand Total",
    17,
  ]);
  store.dispose();
});

it("reports a stored table unavailable, with the reason, when the workbook no longer keeps Excel's model part", async () => {
  const store = SheetwriteStore.fromSnapshot(snapshot(false));
  await settled(store);
  expect(store.getStoredTableStatus(SALES.id)).toMatchObject({ status: "unavailable" });
  store.dispose();
});
