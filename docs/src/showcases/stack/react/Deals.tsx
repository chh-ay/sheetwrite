/** @jsxImportSource react */
import type { ChangeEvent, Grid, Theme } from "@sheetwrite/core";
import { Sheetwrite } from "@sheetwrite/react";
import { useRef, useState } from "react";

import { columns, deals, money, regions, stages, withEdits } from "./deals.js";

export function Deals({ theme }: { theme?: Partial<Theme> }) {
  const grid = useRef<Grid>(null);
  const [rows, setRows] = useState(deals);
  const [region, setRegion] = useState("All");
  const [picked, setPicked] = useState(0);

  const deal = rows[picked];
  const shown = rows.filter((row) => region === "All" || row.region === region);
  const total = shown.reduce((sum, row) => sum + row.amount, 0);

  // React to grid: the state decides which rows it shows.
  function showRegion(next: string) {
    setRegion(next);
    grid.current?.setColumnFilter(2, next === "All" ? null : { kind: "values", values: [next] });
  }

  // Grid to React: the row you select becomes the card.
  function pickRow() {
    const cell = grid.current?.getActiveCellInput();
    if (cell) setPicked(cell.address.row);
  }

  // Grid to React: each edit reaches the state, and the total follows.
  function takeEdits({ changes }: ChangeEvent) {
    setRows((before) => withEdits(before, changes));
  }

  // React to grid: a button writes a cell, and Ctrl+Z takes it back.
  function setStage(stage: string) {
    const addr = { sheet: "sheet1", row: picked, col: 3 };
    grid.current?.applyTransaction({
      patches: [{ op: "set", addr, value: { kind: "literal", value: stage } }],
    });
  }

  return (
    <>
      <header>
        <nav aria-label="Region">
          {regions.map((name) => (
            <button key={name} aria-pressed={name === region} onClick={() => showRegion(name)}>
              {name}
            </button>
          ))}
        </nav>
        <output>
          {shown.length} deals <strong>{money(total)}</strong>
        </output>
      </header>
      <main>
        <Sheetwrite
          ref={grid}
          columns={columns}
          defaultRows={deals}
          sheetName="Deals"
          fill
          theme={theme}
          onSelectionChange={pickRow}
          onGridChange={takeEdits}
        />
      </main>
      {deal && (
        <footer>
          <h2>{deal.account}</h2>
          <p>
            {money(deal.amount)} in {deal.region}
          </p>
          <div role="group" aria-label="Stage">
            {stages.map((name) => (
              <button key={name} aria-pressed={name === deal.stage} onClick={() => setStage(name)}>
                {name}
              </button>
            ))}
          </div>
        </footer>
      )}
    </>
  );
}
