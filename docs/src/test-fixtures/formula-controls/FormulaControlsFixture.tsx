import { createGrid, type Workbook } from "@sheetwrite/core";
import { createFormulaBar, createNameBox } from "@sheetwrite/core/shell";
import { createSignal, onCleanup, onMount } from "solid-js";

// The name box and formula bar mounted the way a host mounts them on its own:
// in a plain flex row, with core's stylesheets and no .sheetwrite-shell.

const WIDTH = "min(600px, 100%)";
const ROW_STYLE = { display: "flex", "align-items": "center", gap: "8px", width: WIDTH };
const GRID_HOST_STYLE = { height: "200px", width: WIDTH };

function cell_range(sheet: string, row: number, col: number) {
  return { sheet, start: { row, col }, end: { row, col } };
}

/** `?names=300` adds `name_0000` to `name_0299`, for a list far longer than it shows. */
function extra_names() {
  const count = Number(new URLSearchParams(location.search).get("names") ?? 0);
  return Array.from({ length: count }, (_, index) => ({
    name: `name_${String(index).padStart(4, "0")}`,
    range: cell_range("sheet2", index % 4, 0),
  }));
}

function stock_workbook(): Workbook {
  return {
    activeSheet: "sheet1",
    sheets: [
      {
        id: "sheet1",
        name: "Sheet1",
        rowCount: 2,
        columns: [{ key: "item", header: "Item", width: 140 }],
      },
      {
        id: "sheet2",
        name: "Sheet2",
        rowCount: 4,
        columns: [
          { key: "item", header: "Item", width: 140 },
          { key: "stock", header: "Stock", width: 140 },
        ],
        tables: [
          {
            id: "orders",
            name: "Orders",
            range: {
              sheet: "sheet2",
              start: { row: 0, col: 0 },
              end: { row: 2, col: 1 },
            },
            headerRow: true,
            totalsRow: false,
            columns: [
              { id: "item", name: "Item" },
              { id: "stock", name: "Stock" },
            ],
          },
        ],
      },
    ],
    namedRanges: [
      { name: "Total", range: cell_range("sheet2", 3, 1) },
      { name: "first", range: cell_range("sheet1", 0, 0) },
      { name: "Rate", formula: "=0.07" },
      { name: "hers", scope: "sheet2", range: cell_range("sheet2", 1, 1) },
      ...extra_names(),
    ],
  };
}

export function FormulaControlsFixture() {
  let row: HTMLDivElement | undefined;
  let grid_host: HTMLDivElement | undefined;
  const [mounted, set_mounted] = createSignal(false);

  onMount(() => {
    const controls_row = row;
    if (controls_row === undefined || grid_host === undefined) {
      throw new Error("the fixture did not mount");
    }
    const removal = new AbortController();
    let dispose: (() => void) | undefined;
    onCleanup(() => {
      removal.abort();
      dispose?.();
    });

    void createGrid(grid_host, {
      workbook: stock_workbook(),
      data: { rowCount: 2, columns: { item: ["Widget", "Gadget"] } },
      signal: removal.signal,
    }).then(
      (grid) => {
        const pieces = [createNameBox(controls_row, grid), createFormulaBar(controls_row, grid)];
        dispose = () => {
          for (const piece of pieces) piece.destroy();
          grid.destroy();
        };
        set_mounted(true);
      },
      (error: unknown) => {
        if (!removal.signal.aborted) throw error;
      },
    );
  });

  return (
    <div data-mounted={mounted() ? "true" : undefined}>
      <div
        ref={(element) => {
          row = element;
        }}
        style={ROW_STYLE}
      />
      <div
        ref={(element) => {
          grid_host = element;
        }}
        style={GRID_HOST_STYLE}
      />
    </div>
  );
}
