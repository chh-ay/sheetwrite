import { errorText } from "@docs/lib/errors.js";
import {
  createGrid,
  fromXlsxWorkbook,
  type Grid,
  initSheetwrite,
  type PowerQueryCodec,
  type SnapshotCell,
  toXlsxWorkbook,
  type WorkbookSnapshot,
  type WorkbookTable,
} from "@sheetwrite/core";
import { xlsxAddon } from "@sheetwrite/xlsx";
import { createSignal, onCleanup, onMount } from "solid-js";

import "@sheetwrite/core/styles.css";

import { downloadWorkbookXlsx } from "../../showcases/lib/xlsx-download.js";
import { siteGridTheme } from "../../showcases/site-grid-theme.js";

const GRID_STYLE = { width: "600px", height: "320px" } as const;

/** Data!A1:E3: Orders (A:B), filled by the Orders query, and Customers (D:E). */
const ROWS: readonly (readonly (string | number | null)[])[] = [
  ["Customer", "Amount", null, "ID", "Region"],
  [1, 10, null, 1, "East"],
  [2, 5, null, 2, "West"],
];

function table(id: string, name: string, col: number, names: readonly string[]): WorkbookTable {
  return {
    id,
    name,
    range: { sheet: "data", start: { row: 0, col }, end: { row: 2, col: col + 1 } },
    columns: names.map((column) => ({ id: `${id}-${column.toLowerCase()}`, name: column })),
    headerRow: true,
    totalsRow: false,
  };
}

const workbook: WorkbookSnapshot = {
  schemaVersion: 2,
  workbook: {
    activeSheet: "data",
    dataModel: {
      relationships: [
        {
          id: "orders-customers",
          from: { table: "orders", column: "orders-customer" },
          to: { table: "customers", column: "customers-id" },
        },
      ],
    },
    queries: [
      {
        id: "orders-query",
        name: "Orders",
        source: {
          kind: "host",
          sourceId: "orders",
          columns: [
            { id: "customer", name: "Customer", type: "number" },
            { id: "amount", name: "Amount", type: "number" },
          ],
        },
        steps: [],
        output: { table: "orders", tableName: "Orders", anchor: { sheet: "data", row: 0, col: 0 } },
      },
    ],
  },
  sheets: [
    {
      id: "data",
      name: "Data",
      order: 0,
      rowCount: 10,
      columns: Array.from({ length: 5 }, (_, index) => ({
        key: `c${index}`,
        header: `C${index}`,
        width: 80,
      })),
      cells: [
        {
          startRow: 0,
          startCol: 0,
          rowCount: ROWS.length,
          colCount: 5,
          cells: ROWS.flatMap((row, row_offset) =>
            row.flatMap((value, col_offset): SnapshotCell[] =>
              value === null
                ? []
                : [
                    {
                      rowOffset: row_offset,
                      colOffset: col_offset,
                      value: { kind: "literal", value },
                    },
                  ],
            ),
          ),
        },
      ],
      tables: [
        table("orders", "Orders", 0, ["Customer", "Amount"]),
        table("customers", "Customers", 3, ["ID", "Region"]),
      ],
    },
  ],
};

/** Writes the Orders query's section; reading one back is the workbook's own business here. */
const codec: PowerQueryCodec = {
  encode: (queries) => ({
    section: "section Section1;\n\nshared Orders = #table({}, {});\n",
    members: queries.map((query) => query.name),
    losses: [],
  }),
  decode: () => ({ queries: [], unsupported: [] }),
};

/**
 * The workbook as Excel would open it with Orders loaded only into its data
 * model: the file keeps Excel's model part, and Orders' rows are only there.
 */
async function opened_workbook(): Promise<WorkbookSnapshot> {
  const opened = await fromXlsxWorkbook(await toXlsxWorkbook(workbook, { powerQuery: codec }), {
    powerQuery: codec,
  });
  const source = opened.workbook.xlsxSource;
  if (!source?.graphs.some((graph) => graph.dataModel !== undefined)) {
    throw new Error("The opened workbook kept no Excel data model");
  }
  const graphs = source.graphs.map((graph) =>
    graph.dataModel === undefined
      ? graph
      : {
          ...graph,
          dataModel: {
            ...graph.dataModel,
            tables: graph.dataModel.tables.map((entry) =>
              entry.name === "Orders" ? { ...entry, modelOnly: true } : entry,
            ),
          },
        },
  );
  return { ...opened, workbook: { ...opened.workbook, xlsxSource: { ...source, graphs } } };
}

/**
 * A grid opened from a workbook whose Excel data model holds a table no
 * worksheet table has, with the docs' Download .xlsx path: after a change to
 * the data model, the export asks before it writes a file without that table.
 */
export function XlsxLossFixture() {
  let host: HTMLElement | undefined;
  let grid: Grid | undefined;
  const [status, set_status] = createSignal("running");
  const [result, set_result] = createSignal("");

  onMount(() => {
    const removal = new AbortController();
    onCleanup(() => {
      removal.abort();
      grid?.destroy();
    });
    void (async () => {
      try {
        await initSheetwrite({ addons: [xlsxAddon()] });
        const opened = await opened_workbook();
        if (removal.signal.aborted) return;
        if (host === undefined) throw new Error("The grid host is missing");
        grid = await createGrid(host, {
          snapshot: opened,
          theme: siteGridTheme(),
          signal: removal.signal,
        });
        set_status("ready");
      } catch (error) {
        if (!removal.signal.aborted) {
          set_status("error");
          set_result(errorText(error));
        }
      }
    })();
  });

  const edit = () => {
    grid?.applyTransaction({
      patches: [
        {
          op: "set",
          addr: { sheet: "data", row: 1, col: 4 },
          value: { kind: "literal", value: "North" },
        },
      ],
    });
    set_result("edited");
  };
  const change_model = () => {
    grid?.applyTransaction({ patches: [{ op: "removeRelationship", id: "orders-customers" }] });
    set_result("changed");
  };
  const download = () =>
    void (async () => {
      if (grid === undefined) return;
      const done = await downloadWorkbookXlsx(grid, "loss.xlsx", false);
      set_result(done === undefined ? "cancelled" : "downloaded");
    })().catch((error: unknown) => set_result(errorText(error)));

  return (
    <div>
      <button type="button" data-testid="edit" onClick={edit}>
        Edit a region
      </button>
      <button type="button" data-testid="change-model" onClick={change_model}>
        Remove the relationship
      </button>
      <button type="button" data-testid="download" onClick={download}>
        Download .xlsx
      </button>
      <pre id="result" data-status={status()}>
        {result()}
      </pre>
      <div
        ref={(element) => {
          host = element;
        }}
        style={GRID_STYLE}
      />
    </div>
  );
}
