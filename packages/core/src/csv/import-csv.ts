import type { DialogHost } from "../dialog-host.js";
import { h } from "../dom.js";
import { isSheetwriteError } from "../errors.js";
import { gridAlert, loadDialogHost } from "../grid-dialogs.js";
import { holdsContent } from "../replace-warning.js";
import type { Scope } from "../scope.js";
import type { CsvPreview } from "../types/csv.js";
import type { Grid } from "../types/grid.js";
import type { Problem } from "../types/problem.js";
import {
  type CsvImportChoice,
  csvFailureText,
  csvFirstOptions,
  csvImportDialog,
  problemLine,
} from "./csv-import-dialog.js";
import { type CsvOpenOptions, openCsv, previewCsv } from "./read-csv.js";

const TITLE = "Import CSV";

/** Lets the user check how `file` is read, then shows it in place of the workbook of `grid`. */
export async function importCsvFile(grid: Grid, file: File, run: Scope): Promise<void> {
  const host = await loadDialogHost(grid);
  if (host === undefined) return;

  const choice = await ask_how_to_read(host, grid, file, run);
  if (choice === null) return;

  const problems = await open_file(host, grid, file, choice, run);
  if (problems !== null) show_problems(host, grid, file, problems, choice.preview);
}

async function ask_how_to_read(
  host: DialogHost,
  grid: Grid,
  file: File,
  run: Scope,
): Promise<CsvImportChoice | null> {
  const { signal } = run;
  try {
    const [first, replaces] = await Promise.all([
      previewCsv(file, { ...csvFirstOptions(), signal }),
      holdsContent(grid),
    ]);

    return await csvImportDialog(host, grid, file, first, replaces, run);
  } catch (error) {
    if (!isSheetwriteError(error) || error.code !== "resource-limit") throw error;

    gridAlert(grid, TITLE, csvFailureText(error));
    return null;
  }
}

/** The rows that a file past a limit can still have, or `undefined` for another failure. */
function rows_that_fit(error: unknown, column_count: number): number | undefined {
  if (!isSheetwriteError(error) || error.code !== "resource-limit") return undefined;

  const { resource, limit } = error.context ?? {};
  if (typeof limit !== "number") return undefined;
  if (resource === "maxRows") return limit;
  if (resource === "maxCells") return Math.max(1, Math.floor(limit / Math.max(1, column_count)));

  return undefined;
}

/** What the file had that may surprise, or `null` when the user decided against a part of it. */
async function open_file(
  host: DialogHost,
  grid: Grid,
  file: File,
  { options, preview }: CsvImportChoice,
  run: Scope,
): Promise<readonly Problem[] | null> {
  let problems: readonly Problem[] = [];
  const load = (more: CsvOpenOptions): Promise<void> =>
    grid.importWorkbook(
      async (signal) => {
        const opened = await openCsv(file, { ...options, ...more, signal });
        problems = opened.problems;
        return opened.workbook;
      },
      { signal: run.signal },
    );

  try {
    await load({});
  } catch (error) {
    const rows = rows_that_fit(error, preview.columns.length);
    if (rows === undefined) throw error;

    const wants_part = await host.code.confirmDialog(host, {
      title: TITLE,
      message: `This file has more rows than fit. Load the first ${rows.toLocaleString("en-US")}?`,
      ok: "Load",
    }).result;
    if (!wants_part) return null;

    await load({ limits: { maxRows: rows }, rowsPastLimit: "leaveOut" });
  }

  return problems;
}

/** Tells the user about values that may have changed, and what the preview's rows didn't show. */
function show_problems(
  host: DialogHost,
  grid: Grid,
  file: File,
  problems: readonly Problem[],
  preview: CsvPreview,
): void {
  const seen = new Set(preview.problems.map(({ code }) => code));
  const to_check = problems.filter(({ code, severity }) => severity !== "info" || !seen.has(code));
  if (to_check.length === 0) return;

  const things = to_check.length === 1 ? "one thing" : `${to_check.length} things`;
  grid.notify({
    message: `Imported ${file.name} with ${things} to check.`,
    kind: "warning",
    action: {
      label: "Show",
      run: () => {
        host.code.openDialog(host, {
          title: file.name,
          body: h(
            "ul",
            { class: "sheetwrite-dialog-list", tabIndex: 0 },
            ...to_check.map((problem) => h("li", null, problemLine(problem))),
          ),
          buttons: [{ label: "OK", value: "ok", default: true }],
          cancel: "ok",
        });
      },
    },
  });
}
