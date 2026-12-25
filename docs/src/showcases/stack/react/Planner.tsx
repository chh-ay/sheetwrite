/** @jsxImportSource react */
import type { Grid, Theme } from "@sheetwrite/core";
import { SheetwriteGrid } from "@sheetwrite/react";
import { useEffect, useState } from "react";

import { Chart, Message } from "./Chart.js";
import { cellsOf, data, NOTHING, OPEN, people, readEvening, workbook } from "./friday.js";

export function Planner({ theme }: { theme?: Partial<Theme> }) {
  const [grid, setGrid] = useState<Grid | null>(null);
  const evening = useEvening(grid);

  // Who has no shift yet can take Marta's.
  const free = people.filter((person) => person.from === person.to);
  const isTaken = free.some((person) => evening.shifts[people.indexOf(person)]?.[OPEN.from]);

  // React to sheet: a shift is a row of cells with a 1 in them.
  function giveShift(person: number) {
    const range = cellsOf(person, OPEN.from, OPEN.to);
    const cells = Array.from({ length: OPEN.to - OPEN.from }, (_, colOffset) => ({
      rowOffset: 0,
      colOffset,
      value: { kind: "literal" as const, value: 1 },
    }));
    grid?.applyTransaction({ patches: [{ op: "setRange", range, cells }] });
    grid?.setSelection({ kind: "range", range });
  }

  return (
    <>
      <Chart evening={evening} grid={grid}>
        {grid && !isTaken && (
          <Message from={OPEN.name} text="I’m ill, I can’t come tonight. Who can?">
            {free.map(({ name, wage }) => (
              <button
                key={name}
                onClick={() => giveShift(people.findIndex((person) => person.name === name))}
              >
                {name} <small>${Math.round((wage * (OPEN.to - OPEN.from)) / 2)}</small>
              </button>
            ))}
          </Message>
        )}
      </Chart>
      <main>
        <SheetwriteGrid
          ref={setGrid}
          workbook={workbook}
          data={data}
          theme={theme}
          presentation="data-grid"
          config={{ toolbar: false, tabs: false, freezeBars: false }}
          fill
        />
      </main>
    </>
  );
}

// Sheet to React: reads the evening again after each change, whoever made it.
function useEvening(grid: Grid | null) {
  const [evening, setEvening] = useState(NOTHING);
  useEffect(() => {
    if (!grid) return;
    const read = () => setEvening(readEvening(grid.store));
    read();
    return grid.on("change", read);
  }, [grid]);
  return evening;
}
