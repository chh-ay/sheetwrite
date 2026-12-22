// What a user sees before a file replaces a workbook that holds something:
// that it can't be undone, and a button to export the workbook first.

import { loadEngineFamilies } from "./engine.js";
import { loadDialogHost } from "./grid-dialogs.js";
import type { Scope } from "./scope.js";
import { storeEngine } from "./store/engine-registry.js";
import type { Grid } from "./types/grid.js";
import { hasXlsxWorkbookBackend } from "./xlsx-bridge.js";

export const REPLACE_WARNING = "The file replaces this workbook, and you can't undo that.";

const EXPORT = "export";

/** Whether the workbook has a value in a cell, or a change the user can still undo. */
export async function holdsContent(grid: Grid): Promise<boolean> {
  if (!grid.getCommandState("undo").disabled) return true;

  const engine = storeEngine(grid.store);
  if (engine === null) return true;

  await loadEngineFamilies(["csv"]);
  return grid.store
    .getWorkbook()
    .sheets.some(
      ({ id, columns }) =>
        engine.csvUsedSize(id, Uint32Array.from(columns.keys()), undefined).rows > 0,
    );
}

/** The dialog button that saves the current workbook; the dialog stays open. */
export function exportFirstButton(grid: Grid) {
  const is_xlsx = hasXlsxWorkbookBackend();
  return {
    button: {
      // A CSV file holds one sheet.
      label: is_xlsx ? "Export Current Workbook" : "Export Current Sheet",
      value: EXPORT,
      start: true,
    },

    /** Give it to the dialog as `accept`, or call it from there. */
    accept: (value: string): boolean => {
      if (value !== EXPORT) return true;

      void (is_xlsx ? grid.actions.exportXlsx() : grid.actions.downloadCsv());
      return false;
    },
  };
}

/** Asks before a file replaces the workbook of `grid`; `true` when it may. */
export async function confirmReplacement(grid: Grid, title: string, run: Scope): Promise<boolean> {
  if (!(await holdsContent(grid))) return true;

  const host = await loadDialogHost(grid);
  if (host === undefined) return true;

  run.signal.throwIfAborted();
  const { button, accept } = exportFirstButton(grid);
  const dialog = host.code.openDialog(host, {
    title,
    role: "alertdialog",
    body: REPLACE_WARNING,
    buttons: [
      button,
      { label: "Replace", value: "replace", default: true },
      { label: "Cancel", value: "cancel" },
    ],
    cancel: "cancel",
    accept,
  });

  run.add(() => dialog.close());
  return (await dialog.result) === "replace";
}
