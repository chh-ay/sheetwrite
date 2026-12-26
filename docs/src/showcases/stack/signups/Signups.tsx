/** @jsxImportSource react */
import { siteColorScheme } from "@docs/showcases/site-grid-theme.js";
import { type Grid, initSheetwrite, type SavedQuery, type Theme } from "@sheetwrite/core";
import { queriesAddon, querySessionOf } from "@sheetwrite/queries";
import { SheetwriteGrid } from "@sheetwrite/react";
import { useEffect, useMemo, useRef, useState } from "react";

import { fitSheet, focusSheet } from "../fit-sheet.js";
import { FormFile } from "./FormFile.js";
import * as trip from "./trip.js";

// The app brings the files: a query only says which one it reads.
const encoder = new TextEncoder();
const fetchSource = async ({ sourceId }: { sourceId: string }) => {
  return { kind: "bytes" as const, bytes: encoder.encode(trip.files[sourceId]) };
};
await initSheetwrite({ addons: [queriesAddon({ fetchSource })] });

/** The saved query, with one step for each switch that is on. */
function queryWith(on: ReadonlySet<trip.Step>): SavedQuery {
  const meal = on.has("meals") ? "food" : "meal";
  const columns = ["name", "class", meal];
  const isTest = ["test", "Test"].map(
    (text) => ({ kind: "contains", column: "name", text }) as const,
  );
  const steps: readonly (SavedQuery["steps"][number] | false)[] = [
    on.has("tests") && {
      kind: "filter",
      predicate: { kind: "not", predicate: { kind: "or", predicates: isTest } },
    },
    on.has("cancelled") && {
      kind: "filter",
      predicate: { kind: "compare", column: "status", op: "neq", value: "cancelled" },
    },
    on.has("meals") && { kind: "join", input: "meals", keys: [["meal", "code"]], join: "left" },
    { kind: "select", columns },
    on.has("once") && { kind: "group", keys: columns, aggregates: [] },
    {
      kind: "rename",
      columns: [
        ["name", "Name"],
        ["class", "Class"],
        [meal, "Meal"],
      ],
    },
  ];
  return { ...trip.signups, steps: steps.filter((step) => step !== false) };
}

const workbook = trip.workbookWith(queryWith(trip.allSteps));
const config = { toolbar: false, tabs: false, freezeBars: false };

export function Signups({ theme }: { theme?: Partial<Theme> }) {
  const [grid, setGrid] = useState<Grid | null>(null);
  const [on, setOn] = useState(trip.allSteps);
  const [count, setCount] = useState<number>();
  const refreshed = useRef(Promise.resolve());
  const look = useMemo(() => trip.look(theme), [theme]);

  // The switches show the steps that the workbook has, also after an undo.
  useEffect(() => {
    if (!grid) return;
    fitSheet(grid, trip.leaving);
    refreshed.current = refresh(grid);
    return grid.on("change", (change) => {
      trip.undoTogether(grid, change);
      setOn(trip.stepsIn(grid));
      setCount(trip.childrenIn(grid));
    });
  }, [grid]);

  useEffect(() => {
    const patches = trip.colors(siteColorScheme() === "dark");
    grid?.store.applyTransaction({ patches });
  }, [grid, theme]);

  /** Switches one step on or off, once the table shows the switch before. */
  function toggle(step: trip.Step) {
    if (!grid) return;
    refreshed.current = refreshed.current.then(() => {
      const next = new Set(trip.stepsIn(grid));
      if (!next.delete(step)) next.add(step);
      return refresh(grid, queryWith(next));
    });
    focusSheet();
  }

  return (
    <>
      <FormFile on={on} count={count} onToggle={toggle} />
      <main>
        <SheetwriteGrid
          ref={setGrid}
          workbook={workbook}
          data={trip.data}
          presentation="data-grid"
          theme={look}
          config={config}
          fill
        />
      </main>
    </>
  );
}

/** Runs the query again, and writes what it brings into the sheet. */
async function refresh(grid: Grid, query?: SavedQuery) {
  const session = await querySessionOf(grid);
  if (query) session.define(query);
  const { status } = await session.refreshAll();
  if (status === "applied") return;
  // Something that a person wrote under the list stays: the list keeps its size.
  if (query) grid.undo();
  grid.notify({ kind: "warning", message: "The list needs the cells under it. Clear them first." });
}
