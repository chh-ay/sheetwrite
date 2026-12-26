import { errorText } from "@docs/lib/errors.js";
import { siteGridTheme } from "@docs/showcases/site-grid-theme.js";
import {
  createGrid,
  fromXlsxWorkbook,
  type Grid,
  initSheetwrite,
  type SheetwriteStore,
  type WorkbookSnapshot,
} from "@sheetwrite/core";
import { pivotsAddon } from "@sheetwrite/core/pivots";
import { xlsxAddon } from "@sheetwrite/xlsx";
import { createSignal, onCleanup, onMount } from "solid-js";

import "@sheetwrite/core/styles.css";

// Made by Sheetwrite's own writer: Sales is a query loaded only into the
// data model, so its rows are only in the model part; the worksheet table
// Customers, which Sales relates to, is on Data.
import workbook_url from "./stored-tables.xlsx?url";

const GRID_STYLE = { width: "100%", height: "640px" } as const;
/** A model cell shows this while the DAX family loads. */
const LOADING_VALUE = "#GETTING_DATA";
/** The pivot's rows: a header, one per region, then the grand total. */
const PIVOT_ROWS = 6;

declare global {
  interface Window {
    /** The fixture's grid, for the browser test that changes its pivot. */
    __sheetwriteStoredTablesGrid?: Grid;
  }
}

/**
 * The opened workbook with a Report sheet first: a model pivot over the
 * stored table Sales by Customers[Region], with the measure Total.
 */
function with_report(opened: WorkbookSnapshot): WorkbookSnapshot {
  const model = opened.workbook.dataModel;
  const sales = model?.storedTables?.find((table) => table.name === "Sales");
  const customers = opened.sheets
    .flatMap((sheet) => sheet.tables ?? [])
    .find((table) => table.name === "Customers");
  const region = customers?.columns.find((column) => column.name === "Region");
  if (!model || !sales || !customers || !region) throw new Error("The workbook lacks Sales");
  return {
    ...opened,
    workbook: {
      ...opened.workbook,
      activeSheet: "report",
      dataModel: {
        ...model,
        measures: [{ id: "total", name: "Total", table: sales.id, formula: "=SUM(Sales[Amount])" }],
      },
    },
    sheets: [
      {
        id: "report",
        name: "Report",
        order: 0,
        rowCount: 20,
        columns: ["A", "B", "C", "D"].map((key) => ({
          key,
          header: key,
          width: 120,
        })),
        cells: [],
        pivots: [
          {
            id: "by-region",
            name: "Sales by region",
            // Sales' columns, as Insert › PivotTable lists them, then the related region.
            source: {
              model: {
                table: sales.id,
                fields: [
                  ...sales.columns.map((column) => ({ table: sales.id, column: column.id })),
                  { table: customers.id, column: region.id },
                ],
              },
            },
            anchor: { row: 0, col: 0 },
            rows: [sales.columns.length],
            columns: [],
            values: [{ measure: "total" }],
          },
        ],
      },
      ...opened.sheets.map((sheet) => ({ ...sheet, order: sheet.order + 1 })),
    ],
  };
}

/**
 * A workbook whose Sales table only Excel's data model holds, opened from
 * its XLSX file: the rows load from the kept model part, and the model
 * pivot on Report sums them by region. The ribbon opens the Data Model
 * panel and PivotTable Fields, which list Sales read-only with its rows.
 */
export function StoredTablesFixture() {
  let host: HTMLElement | undefined;
  const [status, set_status] = createSignal("loading");
  const [cells, set_cells] = createSignal("");

  onMount(() => {
    const removal = new AbortController();
    let grid: Grid | undefined;
    let stop_changes: (() => void) | undefined;
    onCleanup(() => {
      removal.abort();
      stop_changes?.();
      grid?.destroy();
      delete window.__sheetwriteStoredTablesGrid;
    });

    void (async () => {
      try {
        await initSheetwrite({ addons: [xlsxAddon()] });
        const response = await fetch(workbook_url);
        const opened = await fromXlsxWorkbook(new Uint8Array(await response.arrayBuffer()));
        if (removal.signal.aborted) return;
        if (host === undefined) throw new Error("The grid host is missing");
        const snapshot = with_report(opened);
        const mounted = await createGrid(host, {
          snapshot,
          theme: siteGridTheme(),
          config: { ribbon: true },
          engine: { addons: [pivotsAddon()] },
          signal: removal.signal,
        });
        grid = mounted;
        window.__sheetwriteStoredTablesGrid = mounted;
        const sales = snapshot.workbook.dataModel?.storedTables?.[0]?.id ?? "";
        const report_cells = () => {
          const texts = Array.from({ length: PIVOT_ROWS }, (_, row) =>
            [0, 1]
              .map((col) =>
                String(mounted.store.getCell({ sheet: "report", row, col }).resolved ?? ""),
              )
              .join("|"),
          );
          set_cells(texts.join("\n"));
          const loaded =
            (mounted.store as SheetwriteStore).getStoredTableStatus(sales)?.status === "ok";
          if (loaded && !texts.some((text) => text.includes(LOADING_VALUE)) && texts[1] !== "|") {
            set_status("ready");
          }
        };
        stop_changes = mounted.on("change", report_cells);
        report_cells();
      } catch (error) {
        if (!removal.signal.aborted) set_status(errorText(error));
      }
    })();
  });

  return (
    <>
      <output id="stored-tables-status" data-status={status()}>
        {status()}
      </output>
      <pre id="stored-tables-cells">{cells()}</pre>
      <section
        ref={(element) => {
          host = element;
        }}
        aria-label="Stored tables grid"
        style={GRID_STYLE}
      />
    </>
  );
}
