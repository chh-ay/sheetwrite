import { errorText } from "@docs/lib/errors.js";
import {
  type ColumnarData,
  createGrid,
  type Grid,
  initSheetwrite,
  type Workbook,
} from "@sheetwrite/core";
import { createSignal, onCleanup, onMount } from "solid-js";

import "@sheetwrite/core/styles.css";

const GRID_STYLE = { width: "600px", height: "320px" } as const;
/** A measure cell shows this while the DAX family loads. */
const LOADING_VALUE = "#GETTING_DATA";
const MILLISECONDS_PER_DAY = 86_400_000;
/** Day 0 of the worksheet date system. */
const SERIAL_ORIGIN = Date.UTC(1899, 11, 30);
const FIRST_YEAR = 2025;
const LAST_YEAR = 2026;
/** The pivot's rows: its header, the two years and the grand total. */
const PIVOT_ROWS = 4;
/** The pivot's columns: the year and four measures. */
const PIVOT_COLUMNS = 5;

const serial = (year: number, month: number, day: number) =>
  Math.round((Date.UTC(year, month - 1, day) - SERIAL_ORIGIN) / MILLISECONDS_PER_DAY);

/** Sales by year, month, day and amount. */
const SALES = [
  [2025, 1, 5, 10],
  [2025, 1, 20, 5],
  [2025, 2, 3, 7],
  [2025, 3, 31, 2],
  [2025, 4, 1, 9],
  [2025, 7, 15, 4],
  [2025, 12, 31, 1],
  [2026, 1, 5, 20],
  [2026, 2, 10, 3],
  [2026, 3, 1, 6],
  [2026, 7, 1, 8],
] as const;

/** Every day of the two years, with its year. */
const DATES = Array.from(
  { length: serial(LAST_YEAR, 12, 31) - serial(FIRST_YEAR, 1, 1) + 1 },
  (_, index) => {
    const day = serial(FIRST_YEAR, 1, 1) + index;
    return [day, new Date(SERIAL_ORIGIN + day * MILLISECONDS_PER_DAY).getUTCFullYear()] as const;
  },
);

/** The data sheet's columns: Dates in A:B, a gap, then Sales in D:E. */
const DATA_COLUMNS = [
  ["Date", "date"],
  ["Year", "number"],
  [" ", "number"],
  ["Date", "date"],
  ["Amount", "number"],
] as const;

const workbook: Workbook = {
  activeSheet: "data",
  sheets: [
    {
      id: "data",
      name: "Data",
      rowCount: DATES.length + 1,
      columns: DATA_COLUMNS.map(([header, type], index) => ({
        key: `c${index}`,
        header,
        width: 90,
        type,
      })),
      tables: [
        {
          id: "dates",
          name: "Dates",
          range: { sheet: "data", start: { row: 0, col: 0 }, end: { row: DATES.length, col: 1 } },
          columns: [
            { id: "date", name: "Date" },
            { id: "year", name: "Year" },
          ],
          headerRow: true,
          totalsRow: false,
        },
        {
          id: "sales",
          name: "Sales",
          range: { sheet: "data", start: { row: 0, col: 3 }, end: { row: SALES.length, col: 4 } },
          columns: [
            { id: "date", name: "Date" },
            { id: "amount", name: "Amount" },
          ],
          headerRow: true,
          totalsRow: false,
        },
      ],
    },
    {
      id: "pivot",
      name: "Pivot",
      rowCount: 8,
      columns: ["A", "B", "C", "D", "E"].map((key) => ({
        key,
        header: key,
        width: 120,
        type: "text" as const,
      })),
      pivots: [
        {
          id: "by-year",
          name: "By year",
          source: { model: { table: "sales", fields: [{ table: "dates", column: "year" }] } },
          anchor: { row: 0, col: 0 },
          rows: [0],
          columns: [],
          values: [
            { measure: "ytd" },
            { measure: "last-year" },
            { measure: "fiscal-ytd" },
            { measure: "january-5" },
          ],
        },
      ],
    },
  ],
  dataModel: {
    relationships: [
      {
        id: "sales-dates",
        from: { table: "sales", column: "date" },
        to: { table: "dates", column: "date" },
      },
    ],
    measures: [
      { id: "sales", name: "Sales", table: "sales", formula: "=SUM(Sales[Amount])" },
      { id: "ytd", name: "YTD", table: "sales", formula: "=TOTALYTD([Sales], Dates[Date])" },
      {
        id: "last-year",
        name: "LY",
        table: "sales",
        formula: "=CALCULATE([Sales], SAMEPERIODLASTYEAR(Dates[Date]))",
      },
      {
        id: "fiscal-ytd",
        name: "Fiscal YTD",
        table: "sales",
        formula: '=TOTALYTD([Sales], Dates[Date], "6/30")',
      },
      {
        id: "january-5",
        name: "January 5",
        table: "sales",
        formula: "=CALCULATE([Sales], Dates[Date] = DATE(2025, 1, 5))",
      },
    ],
  },
};

/** The data sheet's values, column by column, headers in row 0. */
function data_columns(): ColumnarData {
  return {
    rowCount: DATES.length + 1,
    columns: {
      c0: ["Date", ...DATES.map(([day]) => day)],
      c1: ["Year", ...DATES.map(([, year]) => year)],
      c3: ["Date", ...SALES.map(([year, month, day]) => serial(year, month, day))],
      c4: ["Amount", ...SALES.map(([, , , amount]) => amount)],
    },
  };
}

/**
 * A model pivot of four time-intelligence measures by year, over a table of
 * every day of 2025 and 2026 and sales related to it by date, which makes it
 * a date table: a filter on its dates replaces the year's. The fixture lists
 * the pivot's cells once the DAX family has computed them.
 */
export function TimeIntelligenceFixture() {
  let host: HTMLElement | undefined;
  const [status, set_status] = createSignal("loading");
  const [cells, set_cells] = createSignal("");

  onMount(() => {
    const element = host;
    if (!element) return;
    let is_disposed = false;
    let grid: Grid | undefined;
    let stop_changes: (() => void) | undefined;
    onCleanup(() => {
      is_disposed = true;
      stop_changes?.();
      grid?.destroy();
    });

    void initSheetwrite().then(
      () => {
        if (is_disposed) return;
        const mounted = createGrid(element, { workbook, data: data_columns() });
        grid = mounted;
        const report_cells = () => {
          const texts = Array.from({ length: PIVOT_ROWS }, (_, row) =>
            Array.from({ length: PIVOT_COLUMNS }, (_, col) =>
              String(mounted.store.getCell({ sheet: "pivot", row, col }).resolved ?? ""),
            ).join("|"),
          );
          set_cells(texts.join("\n"));
          const empty_row = "|".repeat(PIVOT_COLUMNS - 1);
          if (!texts.some((text) => text.includes(LOADING_VALUE)) && texts[1] !== empty_row) {
            set_status("ready");
          }
        };
        stop_changes = mounted.on("change", report_cells);
        report_cells();
      },
      (error: unknown) => {
        if (!is_disposed) set_status(errorText(error));
      },
    );
  });

  return (
    <>
      <output id="time-intelligence-status" data-status={status()}>
        {status()}
      </output>
      <pre id="time-intelligence-cells">{cells()}</pre>
      <section
        ref={(element) => {
          host = element;
        }}
        aria-label="Time intelligence grid"
        style={GRID_STYLE}
      />
    </>
  );
}
