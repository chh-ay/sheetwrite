/** @jsxImportSource react */
import type { Grid, Theme } from "@sheetwrite/core";
import { SheetwriteGrid } from "@sheetwrite/react";
import { useEffect, useMemo, useState } from "react";

import { fitSheet } from "../fit-sheet.js";
import {
  bridge,
  changed,
  data,
  idAt,
  leaving,
  rowOf,
  SHEET,
  STEP,
  today,
  workbook,
} from "./orders.js";
import { Steps } from "./Steps.js";

const config = { toolbar: false, tabs: false, freezeBars: false };

export function Bakery({ theme }: { theme?: Partial<Theme> }) {
  const [grid, setGrid] = useState<Grid | null>(null);
  // The orders belong to the app. The sheet shows them, and says what a person changed.
  const [orders, setOrders] = useState(today);
  const [selected, setSelected] = useState<string>();
  const airy = useMemo(() => ({ ...theme, rowHeight: 32 }), [theme]);

  useEffect(() => {
    if (!grid) return;
    fitSheet(grid, leaving);
    return grid.on("selection", ({ sheetFocus }) => {
      setSelected(sheetFocus === null ? undefined : idAt(sheetFocus.row));
    });
  }, [grid]);

  /** Selects a cell of the order, so that the next key goes to it. */
  function select(id: string) {
    const row = rowOf(id);
    grid?.setSelection({ kind: "cell", addr: { sheet: SHEET, row, col: STEP } });
    grid?.scrollToCell({ sheet: SHEET, row, col: 0 });
    document.querySelector<HTMLElement>("main .sheetwrite")?.focus({ preventScroll: true });
  }

  // A cake that is pulled to another step changes its cell, as typing does, so it can be undone.
  function move(id: string, step: string) {
    const addr = { sheet: SHEET, row: rowOf(id), col: STEP };
    const value = { kind: "literal", value: step } as const;
    grid?.applyTransaction({ patches: [{ op: "set", addr, value }] });
    select(id);
  }

  return (
    <>
      <Steps orders={orders} selected={selected} onSelect={select} onMove={move} />
      <main>
        <SheetwriteGrid
          ref={setGrid}
          workbook={workbook}
          data={data}
          rowBridge={bridge}
          onRowDelta={(change) => setOrders((before) => changed(before, change))}
          presentation="data-grid"
          theme={airy}
          config={config}
          fill
        />
      </main>
    </>
  );
}
