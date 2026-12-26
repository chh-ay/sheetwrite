/** @jsxImportSource react */
import { siteColorScheme } from "@docs/showcases/site-grid-theme.js";
import type { Grid, Theme } from "@sheetwrite/core";
import { SheetwriteGrid } from "@sheetwrite/react";
import { useEffect, useMemo, useState } from "react";
import { flushSync } from "react-dom";

import { fitSheet, focusSheet } from "../fit-sheet.js";
import { ShopWindow } from "./ShopWindow.js";
import * as shop from "./week.js";

const { NOW, PRICES } = shop;
const config = { toolbar: false, tabs: false, freezeBars: false };

export function Flowers({ theme }: { theme?: Partial<Theme> }) {
  const [grid, setGrid] = useState<Grid | null>(null);
  // The past has a sheet of its own, so that looking at it changes nothing.
  const [past, setPast] = useState<Grid | null>(null);
  const [week, setWeek] = useState<shop.Week>();
  const [now, setNow] = useState<shop.Shop>();
  const [at, setAt] = useState(NOW);
  const look = useMemo(() => shop.look(theme), [theme]);

  useEffect(() => {
    if (!grid || !past) return;
    fitSheet(grid, shop.leaving);
    fitSheet(past, shop.leaving);
    void shop.openWeek(grid).then(setWeek);
    const read = () => setNow(shop.shopNow(grid));
    read();
    return grid.on("change", read);
  }, [grid, past]);

  useEffect(() => {
    const patches = shop.colors(siteColorScheme() === "dark");
    for (const sheet of [grid, past]) sheet?.store.applyTransaction({ patches });
  }, [grid, past, theme]);

  function show(index: number) {
    const day = week?.days[index];
    if (day) {
      const changed = shop.changes(day, week.days[index - 1]).map(({ cell }) => cell);
      past?.applyRemoteOperations(shop.numbersOf(day));
      past?.highlightCells(changed, "#ffd23f3d");
    }
    flushSync(() => setAt(index));
    focusSheet();
  }

  // Only the prices come back, as one step to undo. What else changed since then stays.
  async function bringBack({ version }: shop.Day) {
    if (!grid || !week) return;
    show(NOW);
    await week.archive.restoreVersion(grid, version, { kind: "range", range: PRICES });
    grid.setSelection({ kind: "cell", addr: shop.firstPrice });
  }

  return (
    <>
      <ShopWindow days={week?.days} now={now} at={at} onShow={show} onBringBack={bringBack} />
      <main>
        <SheetwriteGrid
          ref={setGrid}
          inert={at !== NOW}
          workbook={shop.workbook}
          data={shop.data}
          presentation="data-grid"
          theme={look}
          config={config}
          fill
        />
        <SheetwriteGrid
          ref={setPast}
          inert={at === NOW}
          readOnly
          workbook={shop.pastWorkbook}
          data={shop.data}
          presentation="data-grid"
          theme={look}
          config={config}
          fill
        />
      </main>
    </>
  );
}
