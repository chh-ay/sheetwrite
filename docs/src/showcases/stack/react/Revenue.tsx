/** @jsxImportSource react */
import type { Grid, Theme } from "@sheetwrite/core";
import { Sheetwrite } from "@sheetwrite/react";
import { useEffect, useState } from "react";

import { fitSheet, focusSheet } from "../fit-sheet.js";
import { cities, columns, customers } from "./customers.js";

const [CITY, PLAN, REVENUE] = [1, 2, 3];
const config = { toolbar: false, tabs: false, freezeBars: false };

export function Revenue({ theme }: { theme?: Partial<Theme> }) {
  const [grid, setGrid] = useState<Grid | null>(null);
  const [city, setCity] = useState<string | null>(null);
  const [revenue, setRevenue] = useState<number[]>(cities.map(() => 0));

  // The bars show what the sheet says, after each number, filter and undo.
  useEffect(() => {
    if (!grid) return;
    fitSheet(grid, [PLAN]);
    const read = () => {
      setRevenue(revenueByCity(grid));
      const filter = grid.getColumnFilters().get(CITY);
      setCity(filter?.kind === "values" ? String(filter.values[0]) : null);
    };
    read();
    return grid.on("change", read);
  }, [grid]);

  /** Filters the sheet by a city; the same city again shows them all. */
  function choose(name: string) {
    grid?.setColumnFilter(CITY, name === city ? null : { kind: "values", values: [name] });
    focusSheet();
  }

  return (
    <>
      <div className="bars">
        {cities.map((name, i) => (
          <button
            key={name}
            aria-pressed={name === city}
            onClick={() => choose(name)}
            style={{ "--part": (revenue[i] ?? 0) / Math.max(...revenue, 1) } as object}
          >
            {name} <strong>${revenue[i]?.toLocaleString("en-US")}</strong>
          </button>
        ))}
      </div>
      <main>
        <Sheetwrite
          ref={setGrid}
          columns={columns}
          defaultRows={customers}
          theme={theme}
          config={config}
          fill
        />
      </main>
    </>
  );
}

function revenueByCity({ store }: Grid): number[] {
  const { id: sheet, rowCount } = store.getWorkbook().sheets[0]!;
  const sums = cities.map(() => 0);
  for (let row = 0; row < rowCount; row++) {
    const city = store.getCell({ sheet, row, col: CITY }).resolved;
    const revenue = store.getCell({ sheet, row, col: REVENUE }).resolved;
    const at = cities.findIndex((name) => name === city);
    if (at >= 0 && typeof revenue === "number") sums[at]! += revenue;
  }
  return sums;
}
