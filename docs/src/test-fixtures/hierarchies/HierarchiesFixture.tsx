import { errorText } from "@docs/lib/errors.js";
import { siteGridTheme } from "@docs/showcases/site-grid-theme.js";
import {
  type ColumnarData,
  createGrid,
  type Grid,
  initSheetwrite,
  type Workbook,
} from "@sheetwrite/core";
import { pivotsAddon } from "@sheetwrite/core/pivots";
import { createSignal, onCleanup, onMount } from "solid-js";

import "@sheetwrite/core/styles.css";

const GRID_STYLE = { width: "100%", height: "720px" } as const;
/** A model cell shows this while the DAX family loads. */
const LOADING_VALUE = "#GETTING_DATA";

/** Sales by year, quarter and month: the rows of the Excel check's workbook. */
const SALES = [
  [2023, "Q1", "Jan", 10],
  [2023, "Q1", "Feb", 20],
  [2023, "Q2", "Apr", 5],
  [2024, "Q1", "Jan", 7],
  [2024, "Q3", "Jul", 3],
  [2024, "Q3", "Aug", 4],
] as const;
const HEADERS = ["Year", "Quarter", "Month", "Amount"];
/** The pivot's rows: one per member of each level, then the grand total. */
const PIVOT_ROWS = 15;

// `data` fills the active sheet, so the Data sheet opens first.
const workbook: Workbook = {
  activeSheet: "data",
  sheets: [
    {
      id: "data",
      name: "Data",
      rowCount: SALES.length + 1,
      columns: HEADERS.map((header, index) => ({
        key: `c${index}`,
        header,
        width: 90,
        type: index === 1 || index === 2 ? ("text" as const) : ("number" as const),
      })),
      tables: [
        {
          id: "sales",
          name: "Sales",
          range: { sheet: "data", start: { row: 0, col: 0 }, end: { row: SALES.length, col: 3 } },
          columns: HEADERS.map((name) => ({ id: name.toLowerCase(), name })),
          headerRow: true,
          totalsRow: false,
        },
      ],
    },
    {
      id: "pivot",
      name: "Pivot",
      rowCount: PIVOT_ROWS + 2,
      columns: ["A", "B"].map((key) => ({ key, header: key, width: 120, type: "text" as const })),
      pivots: [
        {
          id: "by-period",
          name: "By period",
          source: {
            model: {
              table: "sales",
              fields: ["year", "quarter", "month"].map((column) => ({ table: "sales", column })),
            },
          },
          anchor: { row: 0, col: 0 },
          rows: [0, 1, 2],
          columns: [],
          values: [{ measure: "total" }],
        },
      ],
    },
  ],
  dataModel: {
    relationships: [],
    measures: [{ id: "total", name: "Total", table: "sales", formula: "=SUM(Sales[Amount])" }],
    hierarchies: [
      { id: "period", name: "Period", table: "sales", levels: ["year", "quarter", "month"] },
    ],
  },
};

/** The data sheet's values, column by column, headers in row 0. */
function data_columns(): ColumnarData {
  return {
    rowCount: SALES.length + 1,
    columns: Object.fromEntries(
      HEADERS.map((header, index) => [
        `c${index}`,
        [header, ...SALES.map((row) => row[index] ?? null)],
      ]),
    ),
  };
}

/**
 * A model pivot over the levels of the hierarchy `Sales[Period]`, Year,
 * Quarter and Month, with a measure. The fixture lists the pivot's cells
 * once the DAX family has computed them; the ribbon opens PivotTable
 * Fields, which lists the hierarchy.
 */
export function HierarchiesFixture() {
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

    void initSheetwrite({ addons: [pivotsAddon()] }).then(
      () => {
        if (is_disposed) return;
        const mounted = createGrid(element, {
          workbook,
          data: data_columns(),
          theme: siteGridTheme(),
          config: { ribbon: true },
        });
        grid = mounted;
        const report_cells = () => {
          const texts = Array.from({ length: PIVOT_ROWS }, (_, row) =>
            [0, 1]
              .map((col) =>
                String(mounted.store.getCell({ sheet: "pivot", row, col }).resolved ?? ""),
              )
              .join("|"),
          );
          set_cells(texts.join("\n"));
          if (!texts.some((text) => text.includes(LOADING_VALUE)) && texts[1] !== "|") {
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
      <output id="hierarchies-status" data-status={status()}>
        {status()}
      </output>
      <pre id="hierarchies-cells">{cells()}</pre>
      <section
        ref={(element) => {
          host = element;
        }}
        aria-label="Hierarchies grid"
        style={GRID_STYLE}
      />
    </>
  );
}
