import type { ColumnarData, Workbook } from "@sheetwrite/core";

/** The document a `<LiveGrid name>` mounts: a workbook and its first sheet's values. */
export interface LiveWorkbook {
  workbook: Workbook;
  data: ColumnarData;
}

/**
 * The workbooks of the live grids on docs pages, by name. Each loads only
 * when its grid scrolls into view.
 */
export const LIVE_WORKBOOKS: Readonly<Record<string, () => LiveWorkbook>> = {
  /** The Sales sheet of "Your first grid", with its total. */
  "first-grid": () => ({
    workbook: {
      activeSheet: "sales",
      sheets: [
        {
          id: "sales",
          name: "Sales",
          rowCount: 4,
          columns: [
            { key: "product", header: "Product", width: 180, type: "text" },
            { key: "amount", header: "Amount", width: 100, type: "number" },
          ],
        },
      ],
    },
    data: {
      rowCount: 4,
      columns: {
        product: ["Notebook", "Pen", "Folder", null],
        amount: [12, 4, 9, null],
      },
    },
  }),
  /** Pivot tables: five orders and, beside them, their pivot of revenue by region. */
  "pivot-orders": () => ({
    workbook: {
      activeSheet: "orders",
      sheets: [
        {
          id: "orders",
          name: "Orders",
          rowCount: 7,
          columns: [
            { key: "month", header: "Month", width: 88, type: "text" },
            { key: "region", header: "Region", width: 96, type: "text" },
            { key: "revenue", header: "Revenue", width: 88, type: "number" },
            { key: "gap", header: "", width: 24, type: "text" },
            { key: "labels", header: "", width: 112, type: "text" },
            { key: "sum", header: "", width: 128, type: "number" },
          ],
          pivots: [
            {
              id: "by-region",
              name: "Revenue by region",
              source: {
                range: { sheet: "orders", start: { row: 0, col: 0 }, end: { row: 5, col: 2 } },
              },
              anchor: { row: 0, col: 4 },
              rows: [1],
              columns: [],
              values: [{ field: 2, aggregation: "SUM" }],
            },
          ],
        },
      ],
    },
    data: {
      rowCount: 7,
      columns: {
        month: ["Month", "2026-01", "2026-01", "2026-02", "2026-02", "2026-03", null],
        region: ["Region", "Americas", "EMEA", "Americas", "EMEA", "APAC", null],
        revenue: ["Revenue", 120, 80, 140, 60, 95, null],
      },
    },
  }),
};
