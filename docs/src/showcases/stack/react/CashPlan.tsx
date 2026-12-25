/** @jsxImportSource react */
import type { Grid, Theme } from "@sheetwrite/core";
import { SheetwriteGrid } from "@sheetwrite/react";
import { useEffect, useState } from "react";

import { Futures } from "./Futures.js";
import { arriveIn, data, type Outcome, prepare, readOutcome, workbook } from "./plan.js";

export function CashPlan({ theme }: { theme?: Partial<Theme> }) {
  const [grid, setGrid] = useState<Grid | null>(null);
  const outcome = useOutcome(grid);

  // The flag writes one cell of the sheet: the month in which the new money arrives.
  // The store takes each month the flag passes; the grid takes the move, as one step to undo.
  const pass = (month: number) => grid?.store.applyTransaction(arriveIn(month));
  function move(from: number, to: number) {
    pass(from);
    grid?.applyTransaction(arriveIn(to));
  }

  return (
    <>
      {outcome && (
        <Futures
          onMove={move}
          onPass={pass}
          onUndo={() => grid?.undo()}
          outcome={outcome}
          theme={theme}
        />
      )}
      {outcome === null && (
        <p role="status">The plan has an error. Undo the last change to see the runs again.</p>
      )}
      <main>
        <SheetwriteGrid ref={setGrid} workbook={workbook} data={data} theme={theme} fill />
      </main>
    </>
  );
}

// The picture reads the sheet's results again after each change, whoever made it.
function useOutcome(grid: Grid | null) {
  const [outcome, setOutcome] = useState<Outcome | null>();
  useEffect(() => {
    if (!grid) return;
    prepare(grid);
    const read = () => setOutcome(readOutcome(grid.store));
    read();
    return grid.store.on("change", read);
  }, [grid]);
  return outcome;
}
