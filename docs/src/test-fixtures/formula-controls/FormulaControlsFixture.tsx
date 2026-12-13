import { createGrid, initSheetwrite } from "@sheetwrite/core";
import { createFormulaBar, createNameBox } from "@sheetwrite/core/shell";
import { createSignal, onCleanup, onMount } from "solid-js";

// The name box and formula bar mounted the way a host mounts them on its own:
// in a plain flex row, with core's stylesheets and no .sheetwrite-shell.

const ROW_STYLE = { display: "flex", "align-items": "center", gap: "8px", width: "600px" };
const GRID_HOST_STYLE = { height: "200px", width: "600px" };

export function FormulaControlsFixture() {
  let row: HTMLDivElement | undefined;
  let grid_host: HTMLDivElement | undefined;
  const [mounted, set_mounted] = createSignal(false);
  let dispose = (): void => {};

  onMount(async () => {
    await initSheetwrite();
    if (row === undefined || grid_host === undefined) throw new Error("the fixture did not mount");
    const grid = createGrid(grid_host, {
      workbook: {
        activeSheet: "sheet1",
        sheets: [
          {
            id: "sheet1",
            name: "Sheet1",
            rowCount: 2,
            columns: [{ key: "item", header: "Item", type: "text", width: 140 }],
          },
        ],
      },
      data: { rowCount: 2, columns: { item: ["Widget", "Gadget"] } },
    });
    const pieces = [createNameBox(row, grid), createFormulaBar(row, grid)];
    dispose = () => {
      for (const piece of pieces) piece.destroy();
      grid.destroy();
    };
    set_mounted(true);
  });
  onCleanup(() => dispose());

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
