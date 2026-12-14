import type { ColumnarData, SheetwriteAddon, Workbook } from "@sheetwrite/core";

/** The empty rows under the five orders, where their pivot is written. */
const EMPTY_ROWS: readonly null[] = Array.from({ length: 6 }, () => null);

/** The chart sheet's rows: the header and three months, then the rows under the chart. */
const CHART_SHEET_ROWS = 14;
const CHART_ROWS: readonly null[] = Array.from({ length: CHART_SHEET_ROWS - 4 }, () => null);

/** The document a `<LiveGrid name>` mounts: a workbook and its first sheet's values. */
export interface LiveWorkbook {
  workbook: Workbook;
  data: ColumnarData;
  /**
   * The add-ons its grid needs, loaded with it, such as the charts add-on
   * that draws a chart. Add-ons are page-wide: once installed, they stay for
   * the live grids of the pages visited after it.
   */
  addons?: () => Promise<readonly SheetwriteAddon[]>;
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
  /**
   * Charts: the line chart of "Draw a line chart" over its three months, the
   * chart under the cells so a phone shows both without scrolling sideways.
   */
  "chart-revenue": () => ({
    workbook: {
      activeSheet: "revenue",
      sheets: [
        {
          id: "revenue",
          name: "Revenue",
          rowCount: CHART_SHEET_ROWS,
          columns: [
            { key: "month", header: "Month", width: 96, type: "text" },
            { key: "revenue", header: "Revenue", width: 120, type: "number" },
          ],
          charts: [
            {
              id: "revenue-line",
              kind: "line",
              title: "Revenue",
              anchor: { row: 5, col: 0, offsetX: 0, offsetY: 0, width: 288, height: 192 },
              series: [
                {
                  nameRange: {
                    sheet: "revenue",
                    start: { row: 0, col: 1 },
                    end: { row: 0, col: 1 },
                  },
                  values: { sheet: "revenue", start: { row: 1, col: 1 }, end: { row: 3, col: 1 } },
                  categories: {
                    sheet: "revenue",
                    start: { row: 1, col: 0 },
                    end: { row: 3, col: 0 },
                  },
                },
              ],
            },
          ],
        },
      ],
    },
    data: {
      rowCount: CHART_SHEET_ROWS,
      columns: {
        month: ["Month", "Jan", "Feb", "Mar", ...CHART_ROWS],
        revenue: ["Revenue", 120, 95, 140, ...CHART_ROWS],
      },
    },
    addons: async () => {
      // Lazy, as the grid is: the chart code loads only when this grid scrolls near.
      const { chartsAddon: charts_addon } = await import("@sheetwrite/charts");
      return [charts_addon()];
    },
  }),
  /**
   * Formulas: three order lines, each total a formula over its units and
   * price, and a sum of the totals under them.
   */
  "formulas-order": () => ({
    workbook: {
      activeSheet: "order",
      sheets: [
        {
          id: "order",
          name: "Order",
          rowCount: 6,
          columns: [
            { key: "item", header: "Item", width: 84, type: "text" },
            { key: "units", header: "Units", width: 56, type: "number" },
            { key: "price", header: "Price", width: 64, type: "number" },
            { key: "total", header: "Total", width: 72, type: "number" },
          ],
        },
      ],
    },
    data: {
      rowCount: 6,
      columns: {
        item: ["Item", "Notebook", "Pen", "Folder", null, "Order total"],
        units: ["Units", 3, 10, 4, null, null],
        price: ["Price", 12, 1.5, 4.25, null, null],
        total: [
          "Total",
          { kind: "formula", src: "=B2*C2" },
          { kind: "formula", src: "=B3*C3" },
          { kind: "formula", src: "=B4*C4" },
          null,
          { kind: "formula", src: "=SUM(D2:D4)" },
        ],
      },
    },
  }),
};
