import type { ColumnarData, Workbook } from "@sheetwrite/core";

/** The empty rows under the five orders, where their pivot is written. */
const EMPTY_ROWS: readonly null[] = Array.from({ length: 6 }, () => null);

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
  /**
   * Pivot tables: five orders and, under them, their pivot of revenue by
   * region, so a phone shows both without scrolling sideways.
   */
  "pivot-orders": () => ({
    workbook: {
      activeSheet: "orders",
      sheets: [
        {
          id: "orders",
          name: "Orders",
          rowCount: 12,
          columns: [
            { key: "month", header: "Month", width: 80, type: "text" },
            { key: "region", header: "Region", width: 96, type: "text" },
            { key: "revenue", header: "Revenue", width: 120, type: "number" },
          ],
          pivots: [
            {
              id: "by-region",
              name: "Revenue by region",
              source: {
                range: { sheet: "orders", start: { row: 0, col: 0 }, end: { row: 5, col: 2 } },
              },
              anchor: { row: 7, col: 1 },
              rows: [1],
              columns: [],
              values: [{ field: 2, aggregation: "SUM" }],
            },
          ],
        },
      ],
    },
    data: {
      rowCount: 12,
      columns: {
        month: ["Month", "2026-01", "2026-01", "2026-02", "2026-02", "2026-03", ...EMPTY_ROWS],
        region: ["Region", "Americas", "EMEA", "Americas", "EMEA", "APAC", ...EMPTY_ROWS],
        revenue: ["Revenue", 120, 80, 140, 60, 95, ...EMPTY_ROWS],
      },
    },
  }),
};
