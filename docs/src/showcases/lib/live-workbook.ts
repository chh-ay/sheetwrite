import type { Grid } from "@sheetwrite/core";

/*
 * The page's live workbook, for a control outside the island that made it:
 * the Download .xlsx section (ui/ExcelDownload.tsx) exports it with the
 * reader's edits. A showcase grid shares itself when it mounts
 * (scenarios/showcase-shell.ts, formatting/boot.ts) and withdraws when it is
 * destroyed. The module is plain TypeScript so framework-neutral scenarios
 * can share their grid; both islands get the same module instance.
 */

type LiveWorkbookListener = (grid: Grid | null) => void;

let live_grid: Grid | null = null;
const listeners = new Set<LiveWorkbookListener>();

function publish(grid: Grid | null): void {
  live_grid = grid;
  for (const listener of listeners) listener(grid);
}

/** Makes `grid` the page's live workbook; the returned function withdraws it. */
export function shareLiveWorkbook(grid: Grid): () => void {
  publish(grid);
  return () => {
    if (live_grid === grid) publish(null);
  };
}

/** Calls `listener` with the live workbook now and on each change; returns the unsubscribe. */
export function followLiveWorkbook(listener: LiveWorkbookListener): () => void {
  listeners.add(listener);
  listener(live_grid);
  return () => {
    listeners.delete(listener);
  };
}
