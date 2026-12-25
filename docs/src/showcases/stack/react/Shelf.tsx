/** @jsxImportSource react */
import type { Grid, Theme } from "@sheetwrite/core";
import { SheetwriteGrid } from "@sheetwrite/react";
import { useCallback, useState, useSyncExternalStore } from "react";

import { Drawing } from "./Drawing.js";
import { data, SALE, sizes, workbook } from "./prices.js";

export function Shelf({ theme }: { theme?: Partial<Theme> }) {
  const [grid, setGrid] = useState<Grid | null>(null);

  // The numbers of this component are cells of the sheet.
  const width = useCell(grid, 0);
  const height = useCell(grid, 1);
  const boards = useCell(grid, 2);
  const price = useCell(grid, 7);

  // React to sheet: pulling the corner writes two cells.
  function resize(nextWidth: number, nextHeight: number) {
    write(grid, [0, nextWidth], [1, nextHeight]);
  }

  // React can write a formula too.
  function startSale() {
    write(grid, [6, SALE]);
  }

  return (
    <>
      <header>
        <nav aria-label="Size">
          {sizes.map(([name, w, h]) => (
            <button
              key={name}
              aria-pressed={w === width && h === height}
              onClick={() => resize(w, h)}
            >
              {name}
            </button>
          ))}
        </nav>
        <button onClick={startSale}>Start the sale</button>
        {grid && (
          <output>
            {width} × {height} cm <strong>${price}</strong>
          </output>
        )}
      </header>
      <Drawing width={width} height={height} boards={boards} onResize={resize} />
      <main>
        <SheetwriteGrid ref={setGrid} workbook={workbook} data={data} theme={theme} fill />
      </main>
    </>
  );
}

// Sheet to React: reads one cell, and renders again when its value changes.
function useCell(grid: Grid | null, row: number): number {
  const subscribe = useCallback(
    (onChange: () => void) => grid?.on("change", onChange) ?? (() => {}),
    [grid],
  );
  return useSyncExternalStore(subscribe, () =>
    Number(grid?.store.getCell({ sheet: "shelf", row, col: 1 }).resolved ?? 0),
  );
}

function write(grid: Grid | null, ...cells: [row: number, content: number | string][]) {
  grid?.applyTransaction({
    patches: cells.map(([row, content]) => ({
      op: "set",
      addr: { sheet: "shelf", row, col: 1 },
      value:
        typeof content === "number"
          ? { kind: "literal", value: content }
          : { kind: "formula", src: content },
    })),
  });
}
