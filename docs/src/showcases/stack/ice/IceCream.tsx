/** @jsxImportSource react */
import { chartsAddon } from "@sheetwrite/charts";
import { type Grid, initSheetwrite, type Theme } from "@sheetwrite/core";
import { pivotsAddon } from "@sheetwrite/core/pivots";
import { SheetwriteGrid } from "@sheetwrite/react";
import { use, useEffect, useMemo, useState } from "react";

import { fitSheet, focusSheet } from "../fit-sheet.js";
import { Cones } from "./Cones.js";
import * as summer from "./summer.js";

// Pivot tables and charts are add-ons: a page loads them once, before its first grid.
const ready = initSheetwrite({ addons: [pivotsAddon(), chartsAddon()] });
const config = { toolbar: false, freezeBars: false };

export function IceCream({ theme }: { theme?: Partial<Theme> }) {
  use(ready);
  const [grid, setGrid] = useState<Grid | null>(null);
  const [scoops, setScoops] = useState<ReadonlyMap<string, number>>(new Map());
  const [weathers, setWeathers] = useState<readonly summer.Weather[]>(summer.WEATHERS);
  const compact = useMemo(() => summer.compact(theme), [theme]);

  // The cones show what the pivot table shows, after each filter, each new number and each undo.
  useEffect(() => {
    if (!grid) return;
    grid.setActiveSheet(summer.SUMMER_SHEET);
    fitSheet(grid, summer.leaving, undefined, summer.SALES_SHEET);
    fitSheet(grid, [], summer.longest, summer.SUMMER_SHEET);
    const read = () => {
      setScoops(summer.scoopsOf(grid));
      setWeathers(summer.weathersOf(grid));
    };
    read();
    const stops = [grid.on("change", read), summer.fitChart(grid)];
    return () => stops.forEach((stop) => stop());
  }, [grid]);

  /** Filters the pivot table by one weather; the same one again shows them all. */
  function choose(weather: summer.Weather) {
    if (!grid) return;
    const is_chosen = weathers.length === 1 && weathers[0] === weather;
    summer.filterWeather(grid, is_chosen ? summer.WEATHERS : [weather]);
    focusSheet();
  }

  return (
    <>
      <Cones scoops={scoops} weathers={weathers} onWeather={choose} />
      <main>
        <SheetwriteGrid
          ref={setGrid}
          workbook={summer.workbook}
          data={summer.data}
          theme={compact}
          config={config}
          fill
        />
      </main>
    </>
  );
}
