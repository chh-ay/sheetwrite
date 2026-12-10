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

/** Orders by order day, ship day and amount; day 9 is in no row of Days. */
const ORDERS = [
  [1, 2, 10],
  [1, 3, 20],
  [2, 2, 5],
  [3, 5, 7],
  [4, 4, 1],
  [5, 9, 100],
] as const;
/** Days and their weeks. */
const DAYS = [
  [1, 1],
  [2, 1],
  [3, 1],
  [4, 2],
  [5, 2],
  [6, 2],
] as const;

/** The data sheet's columns: Orders in A:C, a gap, then Days in E:F. */
const DATA_COLUMNS = ["OrderDay", "ShipDay", "Amount", "", "Day", "Week"];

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
        type: "number" as const,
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
          id: "days",
          name: "Days",
          range: { sheet: "data", start: { row: 0, col: 4 }, end: { row: DAYS.length, col: 5 } },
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
          id: "by-week",
          name: "By week",
          source: { model: { table: "orders", fields: [{ table: "days", column: "week" }] } },
          anchor: { row: 0, col: 0 },
          rows: [0],
          columns: [],
          values: [{ measure: "ordered" }, { measure: "shipped" }],
        },
      ],
    },
  ],
  dataModel: {
    relationships: [
      {
        id: "order-day",
        from: { table: "orders", column: "orderday" },
        to: { table: "days", column: "day" },
      },
      {
        id: "ship-day",
        from: { table: "orders", column: "shipday" },
        to: { table: "days", column: "day" },
        active: false,
      },
    ],
    measures: [
      { id: "ordered", name: "Ordered", table: "orders", formula: "=SUM(Orders[Amount])" },
      {
        id: "shipped",
        name: "Shipped",
        table: "orders",
        formula: "=CALCULATE(SUM(Orders[Amount]), USERELATIONSHIP(Orders[ShipDay], Days[Day]))",
      },
    ],
  },
};

/** The data sheet's values, column by column, headers in row 0. */
function data_columns(): ColumnarData {
  const column = (header: string, values: readonly number[]) => [header, ...values];
  return {
    rowCount: ORDERS.length + 1,
    columns: {
      c0: column(
        "OrderDay",
        ORDERS.map((order) => order[0]),
      ),
      c1: column(
        "ShipDay",
        ORDERS.map((order) => order[1]),
      ),
      c2: column(
        "Amount",
        ORDERS.map((order) => order[2]),
      ),
      c4: column(
        "Day",
        DAYS.map((day) => day[0]),
      ),
      c5: column(
        "Week",
        DAYS.map((day) => day[1]),
      ),
    },
  };
}

/**
 * A model pivot of two DAX measures by week: orders relate to days by order
 * day, and by ship day through an inactive relationship that `Shipped` turns
 * on with `USERELATIONSHIP`. The fixture lists the pivot's cells once the DAX
 * family has computed them.
 */
export function DataModelFixture() {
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
          const texts = [0, 1, 2, 3, 4].map((row) =>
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
      <output id="data-model-status" data-status={status()}>
        {status()}
      </output>
      <pre id="data-model-cells">{cells()}</pre>
      <section
        ref={(element) => {
          host = element;
        }}
        aria-label="Data model grid"
        style={GRID_STYLE}
      />
    </>
  );
}
