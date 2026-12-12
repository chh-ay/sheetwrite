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
/** The pivot's rows: its header, four regions and the grand total. */
const PIVOT_ROWS = 6;
/** The pivot's columns: the region and two measures. */
const PIVOT_COLUMNS = 3;

/** Sales by customer and quantity; `c9` matches no customer. */
const SALES = [
  ["c1", 2],
  ["c2", 1],
  ["c1", 3],
  ["c3", 4],
  ["c9", 5],
] as const;
/** Customers and their regions; `c4` (West) has no sales. */
const CUSTOMERS = [
  ["c1", "North"],
  ["c2", "South"],
  ["c3", "North"],
  ["c4", "West"],
] as const;

/** The data sheet's columns: Sales in A:B, a gap, then Customers in D:E. */
const DATA_COLUMNS = [
  ["Customer", "text"],
  ["Qty", "number"],
  [" ", "text"],
  ["ID", "text"],
  ["Region", "text"],
] as const;

const workbook: Workbook = {
  activeSheet: "data",
  sheets: [
    {
      id: "data",
      name: "Data",
      rowCount: CUSTOMERS.length + 2,
      columns: DATA_COLUMNS.map(([header, type], index) => ({
        key: `c${index}`,
        header,
        width: 90,
        type,
      })),
      tables: [
        {
          id: "sales",
          name: "Sales",
          range: { sheet: "data", start: { row: 0, col: 0 }, end: { row: SALES.length, col: 1 } },
          columns: [
            { id: "customer", name: "Customer" },
            { id: "qty", name: "Qty" },
          ],
          headerRow: true,
          totalsRow: false,
        },
        {
          id: "customers",
          name: "Customers",
          range: {
            sheet: "data",
            start: { row: 0, col: 3 },
            end: { row: CUSTOMERS.length, col: 4 },
          },
          columns: [
            { id: "id", name: "ID" },
            { id: "region", name: "Region" },
          ],
          headerRow: true,
          totalsRow: false,
        },
      ],
    },
    {
      id: "pivot",
      name: "Pivot",
      rowCount: 10,
      columns: ["A", "B", "C"].map((key) => ({
        key,
        header: key,
        width: 120,
        type: "text" as const,
      })),
      pivots: [
        {
          id: "by-region",
          name: "By region",
          source: { model: { table: "sales", fields: [{ table: "customers", column: "region" }] } },
          anchor: { row: 0, col: 0 },
          rows: [0],
          columns: [],
          values: [{ measure: "units" }, { measure: "clients" }],
        },
      ],
    },
  ],
  dataModel: {
    relationships: [
      {
        id: "sales-customers",
        from: { table: "sales", column: "customer" },
        to: { table: "customers", column: "id" },
      },
    ],
    measures: [
      { id: "units", name: "Units", table: "sales", formula: "=SUM(Sales[Qty])" },
      { id: "clients", name: "Clients", table: "sales", formula: "=COUNTROWS(Customers)" },
    ],
  },
};

/** The data sheet's values, column by column, headers in row 0. */
function data_columns(): ColumnarData {
  return {
    rowCount: CUSTOMERS.length + 2,
    columns: {
      c0: ["Customer", ...SALES.map(([customer]) => customer)],
      c1: ["Qty", ...SALES.map(([, qty]) => qty)],
      c3: ["ID", ...CUSTOMERS.map(([id]) => id)],
      c4: ["Region", ...CUSTOMERS.map(([, region]) => region)],
    },
  };
}

/**
 * A model pivot of two DAX measures by the region of a related table: West
 * shows for `Clients` though no sale reaches it, and the "(blank)" item of
 * the unmatched key shows for `Units`. The fixture lists the pivot's cells
 * once the DAX family has computed them.
 */
export function ModelAxisFixture() {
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
          if (!texts.some((text) => text.includes(LOADING_VALUE)) && texts[1] !== "||") {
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
      <output id="model-axis-status" data-status={status()}>
        {status()}
      </output>
      <pre id="model-axis-cells">{cells()}</pre>
      <section
        ref={(element) => {
          host = element;
        }}
        aria-label="Model pivot grid"
        style={GRID_STYLE}
      />
    </>
  );
}
