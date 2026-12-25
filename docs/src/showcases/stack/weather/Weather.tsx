/** @jsxImportSource react */
import type { Grid, Theme } from "@sheetwrite/core";
import { SheetwriteGrid } from "@sheetwrite/react";
import { useEffect, useRef, useState } from "react";

import { fitSheet } from "../fit-sheet.js";
import * as minutes from "./minutes.js";
import { Years } from "./Years.js";

const { MINUTES, SHEET, TEMPERATURE, dateText, weatherAt } = minutes;
const config = { toolbar: false, tabs: false, freezeBars: false };

export function Weather({ theme }: { theme?: Partial<Theme> }) {
  const [grid, setGrid] = useState<Grid | null>(null);
  const [minute, setMinute] = useState(0);
  const selected = useRef(0);
  const sheet = useRef<HTMLElement>(null);

  // The number and the picture follow the selected minute, or the sheet that is scrolled away from it.
  useEffect(() => {
    if (!grid) return;
    fitSheet(grid, minutes.leaving, minutes.longest);
    const stops = [
      grid.on("selection", ({ sheetFocus }) => {
        selected.current = sheetFocus?.row ?? 0;
        setMinute(selected.current);
      }),
      grid.on("scroll", ({ firstRow, lastRow }) => {
        const isInView = firstRow <= selected.current && selected.current <= lastRow;
        setMinute(isInView ? selected.current : Math.round((firstRow + lastRow) / 2));
      }),
    ];
    return () => stops.forEach((stop) => stop());
  }, [grid]);

  // A press in the picture selects its minute, in the middle of the sheet.
  function show(row: number) {
    if (!grid || !sheet.current) return;
    const { rowHeight, headerHeight } = grid.getTheme();
    const half = Math.floor((sheet.current.clientHeight - headerHeight) / rowHeight / 2) - 1;
    grid.setSelection({ kind: "cell", addr: { sheet: SHEET, row, col: TEMPERATURE } });
    for (const edge of [row - half, row + half]) {
      const inside = Math.max(0, Math.min(MINUTES - 1, edge));
      grid.scrollToCell({ sheet: SHEET, row: inside, col: 0 });
    }
  }

  return (
    <>
      <div className="weather">
        <strong>{weatherAt(minute).temperature.toFixed(1)}°</strong>
        <p>
          <b>{dateText(minute)}</b>
          <span>
            Row {(minute + 1).toLocaleString("en-US")} of {MINUTES.toLocaleString("en-US")}
          </span>
        </p>
        <Years minute={minute} onChoose={show} />
      </div>
      <main ref={sheet}>
        <SheetwriteGrid
          ref={setGrid}
          workbook={minutes.workbook}
          datasource={minutes.source}
          presentation="data-grid"
          theme={theme}
          config={config}
          fill
        />
      </main>
    </>
  );
}
