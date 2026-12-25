/** @jsxImportSource react */
import type { Grid, Theme } from "@sheetwrite/core";
import { SheetwriteGrid } from "@sheetwrite/react";
import { useEffect, useState } from "react";

import { Futures } from "./Futures.js";
import { arriveIn, data, type Outcome, prepare, readOutcome, workbook } from "./plan.js";

export function CashPlan({ theme }: { theme?: Partial<Theme> }) {
  const [grid, setGrid] = useState<Grid | null>(null);
  const outcome = useOutcome(grid);

  // The picture writes one cell of the sheet: the month in which new money arrives.
  // While the flag moves, the store only tries each month; the drop is what undo takes back.
  function moveMoney(month: number, start?: number) {
    if (!grid) return;
    grid.store.applyTransaction(arriveIn(start ?? month));
    if (start !== undefined) grid.applyTransaction(arriveIn(month));
  }

  return (
    <>
      {outcome && <Futures onMove={moveMoney} outcome={outcome} theme={theme} />}
      <main>
        <SheetwriteGrid ref={setGrid} workbook={workbook} data={data} theme={theme} fill />
      </main>
    </>
  );
}

// The picture reads the sheet's results again after each change, whoever made it.
function useOutcome(grid: Grid | null) {
  const [outcome, setOutcome] = useState<Outcome | null>(null);
  useEffect(() => {
    if (!grid) return;
    prepare(grid);
    const read = () => setOutcome(readOutcome(grid.store));
    read();
    return grid.store.on("change", read);
  }, [grid]);
  return outcome;
}
