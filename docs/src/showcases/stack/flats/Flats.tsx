/** @jsxImportSource react */
import type { Grid, Theme } from "@sheetwrite/core";
import { SheetwriteGrid } from "@sheetwrite/react";
import { useEffect, useState } from "react";

import { fitSheet, focusSheet } from "../fit-sheet.js";
import * as rows from "./rentals.js";
import { Town } from "./Town.js";

const { ADDRESS, DISTRICT, NUMBER, RENT, SHEET } = rows;
const config = { toolbar: false, tabs: false, freezeBars: false };

export function Flats({ theme }: { theme?: Partial<Theme> }) {
  const [grid, setGrid] = useState<Grid | null>(null);
  const [rents, setRents] = useState<ReadonlyMap<number, number>>(new Map());
  const [district, setDistrict] = useState<string>();
  const [selected, setSelected] = useState<number>();

  // The map shows the flats that the sheet shows, after each filter and each new rent.
  useEffect(() => {
    if (!grid) return;
    grid.store.applyTransaction({
      patches: [{ op: "setRangeStyle", range: rows.headings, style: { font: { bold: true } } }],
    });
    fitSheet(grid, rows.leaving, rows.longest);
    const read = () => {
      setRents(rentsInView(grid));
      const filter = grid.getColumnFilters().get(DISTRICT);
      const only = filter?.kind === "values" && filter.values.length === 1 && filter.values[0];
      setDistrict(only ? String(only) : undefined);
    };
    read();
    const stops = [
      grid.on("change", read),
      grid.on("selection", ({ sheetFocus: at }) => {
        const flat = at && grid.store.getCell({ ...at, col: NUMBER }).resolved;
        setSelected(typeof flat === "number" ? flat : undefined);
      }),
    ];
    return () => stops.forEach((stop) => stop());
  }, [grid]);

  /** Filters the sheet as its own menu does; the same district again shows them all. */
  function choose(name: string) {
    grid?.setColumnFilter(DISTRICT, name === district ? null : { kind: "values", values: [name] });
    focusSheet();
  }

  function select(flat: number) {
    const row = [...rents.keys()].indexOf(flat) + 1;
    grid?.setSelection({ kind: "cell", addr: { sheet: SHEET, row, col: ADDRESS } });
    grid?.scrollToCell({ sheet: SHEET, row, col: ADDRESS });
    focusSheet();
  }

  return (
    <>
      <Town
        rents={rents}
        district={district}
        selected={selected}
        onChoose={choose}
        onSelect={select}
      />
      <main>
        <SheetwriteGrid
          ref={setGrid}
          workbook={rows.workbook}
          data={rows.data}
          theme={theme}
          config={config}
          fill
        />
      </main>
    </>
  );
}

/** The rent of each flat that the filters leave, by the flat's number. */
function rentsInView({ store }: Grid): ReadonlyMap<number, number> {
  const view = { start: 1, end: store.viewRowCount(SHEET) };
  const { values } = store.getVisibleWindow(SHEET, view, [NUMBER, RENT]);
  const rents = new Map<number, number>();
  for (let i = 0; i < values.length; i += 2) rents.set(Number(values[i]), Number(values[i + 1]));
  return rents;
}
