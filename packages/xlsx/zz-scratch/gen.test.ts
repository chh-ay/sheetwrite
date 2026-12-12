import { writeFileSync } from "node:fs";
import { initSheetwrite, type PowerQueryCodec, type SavedQuery, type WorkbookTable } from "@sheetwrite/core";
import { expect, it } from "bun:test";
import { sheetwriteWorkbookBackend, xlsxAddon } from "../src/index.js";
import { book, editParts, range, sheet, withoutSidecar } from "../test/workbook-fixtures.js";

const ORDERS: [number, number][] = [[1, 120], [2, 75], [3, 210], [4, 40], [1, 95], [3, 60], [2, 130], [4, 85]];
const table = (id: string, name: string, col: number, rows: number, columns: [string, string][]): WorkbookTable => ({
  id, name, range: range("data", 0, col, rows, col + 1),
  columns: columns.map(([i, n]) => ({ id: i, name: n })), headerRow: true, totalsRow: false,
});
const query: SavedQuery = {
  id: "sales-query", name: "Sales",
  source: { kind: "host", sourceId: "sales", columns: [
    { id: "customer", name: "Customer", type: "number" }, { id: "amount", name: "Amount", type: "number" }] },
  steps: [],
  output: { table: "sales", tableName: "Sales", anchor: { sheet: "data", row: 0, col: 0 } },
};
const codec: PowerQueryCodec = {
  encode: (queries) => ({ section: "section Section1;\n\nshared Sales = #table({}, {});\n", members: queries.map((q) => q.name), losses: [] }),
  decode: () => ({ queries: [], unsupported: [] }),
};

it("gen", async () => {
  await initSheetwrite({ addons: [xlsxAddon()] });
  const regions = ["East", "West", "North", "South"];
  const rows = [["Customer", "Amount", null, "ID", "Region"],
    ...ORDERS.map(([c, a], i) => [c, a, null, i < 4 ? i + 1 : null, i < 4 ? regions[i]! : null])];
  const snapshot = book([sheet("data", "Data", rows, { rowCount: 20, tables: [
    table("sales", "Sales", 0, ORDERS.length, [["customer", "Customer"], ["amount", "Amount"]]),
    table("customers", "Customers", 3, 4, [["id", "ID"], ["region", "Region"]]),
  ] })], { dataModel: { relationships: [{ id: "sales-customers", from: { table: "sales", column: "customer" }, to: { table: "customers", column: "id" } }] }, queries: [query] });
  const saved = await sheetwriteWorkbookBackend.toXlsxWorkbook(snapshot, { powerQuery: codec });
  const model_only = withoutSidecar(editParts(saved, {
    "xl/tables/table2.xml": null,
    "xl/tables/_rels/table2.xml.rels": null,
    "xl/queryTables/queryTable2.xml": null,
    "[Content_Types].xml": (xml) => xml.replace(/<Override PartName="\/xl\/(?:tables\/table2|queryTables\/queryTable2)\.xml"[^>]*\/>/gu, ""),
    "xl/worksheets/sheet1.xml": (xml) => xml.replace('<tableParts count="2"><tablePart r:id="rId3"/><tablePart r:id="rId4"/></tableParts>', '<tableParts count="1"><tablePart r:id="rId3"/></tableParts>'),
    "xl/worksheets/_rels/sheet1.xml.rels": (xml) => xml.replace(/<Relationship Id="rId4"[^>]*\/>/u, ""),
  }));
  const reopened = await sheetwriteWorkbookBackend.fromXlsxWorkbook(model_only, { powerQuery: codec });
  console.log(JSON.stringify(reopened.workbook.dataModel), reopened.sheets[0]?.tables?.map((t) => t.name));
  expect(reopened.workbook.dataModel?.storedTables?.[0]?.rows).toBe(8);
  writeFileSync(process.env.OUT!, model_only);
});
