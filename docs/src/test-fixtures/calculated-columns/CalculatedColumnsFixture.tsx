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

/** Orders: customer, quantity and price; customer c9 is in no row of Customers. */
const ORDERS = [
  ["c1", 2, 10],
  ["c2", 1, 20],
  ["c1", 3, 5],
  ["c3", 4, 7],
  ["c9", 5, 1],
] as const;
/** Customers and their regions. */
const CUSTOMERS = [
  ["c1", "North"],
  ["c2", "South"],
  ["c3", "North"],
  ["c4", "West"],
] as const;

/** The data sheet's columns: Orders in A:C, a gap, then Customers in E:F. */
const DATA_COLUMNS = ["Customer", "Qty", "Price", "", "ID", "Region"];
const TEXT_COLUMNS: Readonly<Record<number, true>> = { 0: true, 4: true, 5: true };

const workbook: Workbook = {
  activeSheet: "data",
  sheets: [
    {
      id: "data",
      name: "Data",
      rowCount: ORDERS.length + 1,
      columns: DATA_COLUMNS.map((header, index) => ({
        key: `c${index}`,
        header: header || " ",
        width: 90,
        type: TEXT_COLUMNS[index] ? ("text" as const) : ("number" as const),
      })),
      tables: [
        {
          id: "orders",
          name: "Orders",
          range: { sheet: "data", start: { row: 0, col: 0 }, end: { row: ORDERS.length, col: 2 } },
          columns: DATA_COLUMNS.slice(0, 3).map((name) => ({ id: name.toLowerCase(), name })),
          headerRow: true,
          totalsRow: false,
        },
        {
          id: "customers",
          name: "Customers",
          range: {
            sheet: "data",
            start: { row: 0, col: 4 },
            end: { row: CUSTOMERS.length, col: 5 },
          },
          columns: DATA_COLUMNS.slice(4).map((name) => ({ id: name.toLowerCase(), name })),
          headerRow: true,
          totalsRow: false,
        },
      ],
    },
    {
      id: "pivot",
      name: "Pivot",
      rowCount: 8,
      columns: ["A", "B", "C"].map((key) => ({
        key,
        header: key,
        width: 120,
        type: "text" as const,
      })),
      pivots: [
        {
          id: "by-size",
          name: "By size",
          source: { model: { table: "orders", fields: [{ table: "orders", column: "size" }] } },
          anchor: { row: 0, col: 0 },
          rows: [0],
          columns: [],
          values: [{ measure: "units" }, { measure: "takings" }],
        },
      ],
    },
  ],
  dataModel: {
    relationships: [
      {
        id: "orders-customers",
        from: { table: "orders", column: "customer" },
        to: { table: "customers", column: "id" },
      },
    ],
    measures: [
      { id: "units", name: "Units", table: "orders", formula: "=SUM(Orders[Qty])" },
      { id: "takings", name: "Takings", table: "orders", formula: "=SUM(Orders[Revenue])" },
    ],
    calculatedColumns: [
      { id: "revenue", name: "Revenue", table: "orders", formula: "=Orders[Qty] * [Price]" },
      { id: "size", name: "Size", table: "orders", formula: '=IF([Qty] > 2, "big", "small")' },
    ],
  },
};

/** The data sheet's values, column by column, headers in row 0. */
function data_columns(): ColumnarData {
  const column = (index: number, values: readonly (string | number)[]) => [
    DATA_COLUMNS[index] ?? "",
    ...values,
  ];
  return {
    rowCount: ORDERS.length + 1,
    columns: {
      c0: column(
        0,
        ORDERS.map((order) => order[0]),
      ),
      c1: column(
        1,
        ORDERS.map((order) => order[1]),
      ),
      c2: column(
        2,
        ORDERS.map((order) => order[2]),
      ),
      c4: column(
        4,
        CUSTOMERS.map((customer) => customer[0]),
      ),
      c5: column(
        5,
        CUSTOMERS.map((customer) => customer[1]),
      ),
    },
  };
}

/**
 * A model pivot grouped by a calculated column, `Size`, with a measure over
 * another, `Revenue`. The fixture lists the pivot's cells once the DAX
 * family has computed them.
 */
export function CalculatedColumnsFixture() {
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
        // The ribbon opens PivotTable Fields, which lists the calculated columns.
        const mounted = createGrid(element, {
          workbook,
          data: data_columns(),
          // The site's theme, light or dark, as the showcases mount a grid.
          theme: siteGridTheme(),
          config: { ribbon: true },
        });
        grid = mounted;
        const report_cells = () => {
          const texts = [0, 1, 2, 3].map((row) =>
            [0, 1, 2]
              .map((col) =>
                String(mounted.store.getCell({ sheet: "pivot", row, col }).resolved ?? ""),
              )
              .join("|"),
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
      <output id="calculated-columns-status" data-status={status()}>
        {status()}
      </output>
      <pre id="calculated-columns-cells">{cells()}</pre>
      <section
        ref={(element) => {
          host = element;
        }}
        aria-label="Calculated columns grid"
        style={GRID_STYLE}
      />
    </>
  );
}
