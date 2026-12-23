import type {
  CellScalar,
  CellValue,
  ColumnarData,
  SheetwriteAddon,
  Workbook,
} from "@sheetwrite/core";

import type { SheetCells } from "../lib/sheet-fence.js";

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
const LIVE_WORKBOOKS: Readonly<Record<string, () => LiveWorkbook>> = {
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
};

/** Empty columns beside the cells, so a reader can type there. */
const FREE_COLUMNS = 2;
const COLUMN_WIDTH = { least: 72, character: 9, padding: 24 } as const;

/** A cell as it was written: a formula, a number, or text. */
function cell_value(text: string): CellScalar | CellValue {
  if (text === "") return null;
  if (text.startsWith("=")) return { kind: "formula", src: text };
  const number = Number(text);
  return Number.isNaN(number) ? text : number;
}

/** The document of a sheet that a page writes as a table (lib/sheet-fence.ts). */
function workbook_of_cells(cells: SheetCells, rows: number): LiveWorkbook {
  const used = cells[0]?.length ?? 0;
  const columns = Array.from({ length: used + FREE_COLUMNS }, (_, column) => {
    // A formula is as wide as its result, which is short.
    const texts = cells.map((row) => row[column] ?? "").filter((text) => !text.startsWith("="));
    const longest = Math.max(0, ...texts.map((text) => text.length));
    const { least, character, padding } = COLUMN_WIDTH;
    return {
      key: `column${column}`,
      header: "",
      width: Math.max(least, longest * character + padding),
      type: "general" as const,
    };
  });
  return {
    workbook: {
      activeSheet: "sheet",
      sheets: [{ id: "sheet", name: "Sheet1", rowCount: rows, columns }],
    },
    data: {
      rowCount: cells.length,
      columns: Object.fromEntries(
        columns.map(({ key }, column) => [key, cells.map((row) => cell_value(row[column] ?? ""))]),
      ),
    },
  };
}

/** What a `<LiveGrid>` shows: a workbook of this file by name, or the cells its page wrote. */
export type LiveGridSource =
  | { readonly name: string }
  | { readonly cells: SheetCells; readonly rows: number };

export function liveWorkbook(source: LiveGridSource): LiveWorkbook {
  if ("cells" in source) return workbook_of_cells(source.cells, source.rows);
  const load = LIVE_WORKBOOKS[source.name];
  if (load === undefined) throw new Error(`No live workbook named "${source.name}"`);
  return load();
}
