import { downloadBytesIn } from "./download.js";
import { requestEngineFamily } from "./engine.js";
import { type FileKind, pickFile } from "./file-picker.js";
import type { RibbonButtonSpec } from "./ribbon/command-spec.js";
import { Scope } from "./scope.js";
import type { WorkbookSnapshot } from "./types/document.js";
import type { Grid, WorkbookSource } from "./types/grid.js";
import type { Store } from "./types/store.js";
import { hasXlsxWorkbookBackend, openXlsxWorkbookFile, toXlsxTable } from "./xlsx-bridge.js";

/** The registry loads this module before activation, so opening the native picker needs no network turn. */
export const xlsxImportCommand: RibbonButtonSpec = {
  kind: "button",
  id: "importXlsx",
  label: "Import XLSX",
  icon: "importXlsx",
  availability: "importXlsx",
  available: hasXlsxWorkbookBackend,
  run: (grid) => grid.actions.importXlsx(),
};

/** Always there: core reads CSV itself. Hidden where a file can't replace the workbook. */
export const csvImportCommand: RibbonButtonSpec = {
  kind: "button",
  id: "importCsv",
  label: "Import CSV",
  icon: "importCsv",
  description: "Import a CSV, TSV or text file",
  availability: "importCsv",
  available: (grid) => !grid.getCommandState("importCsv").disabled,
  run: (grid) => grid.actions.importCsv(),
};

const XLSX_FILES: FileKind = {
  label: "Import XLSX",
  accept: ".xlsx,application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
};

const CSV_FILES: FileKind = {
  label: "Import CSV",
  accept: ".csv,.tsv,.tab,.txt,text/csv,text/tab-separated-values,text/plain",
};

/**
 * The workbook `source` gives. An abort rejects at once with `signal.reason`,
 * even when the loader ignores the signal, so a loader that never settles
 * does not hold the caller's operation. `free` gets a workbook that arrives
 * after the abort.
 */
export async function loadWorkbook(
  source: WorkbookSource,
  signal: AbortSignal,
  free: (late: WorkbookSnapshot | Store) => void,
): Promise<WorkbookSnapshot | Store> {
  if (typeof source !== "function") return source;

  signal.throwIfAborted();
  const stopped = Promise.withResolvers<never>();
  const loading = source(signal);
  const abort = (): void => {
    stopped.reject(signal.reason);
    // The race below already reports a loader that fails.
    loading.then(free, () => undefined);
  };
  signal.addEventListener("abort", abort, { once: true });

  try {
    return await Promise.race([loading, stopped.promise]);
  } finally {
    signal.removeEventListener("abort", abort);
  }
}

/** Runs `open` with the file the user picks, then gives the grid its focus back. */
async function open_picked_file(
  host: HTMLElement,
  lifetime: Scope,
  kind: FileKind,
  open: (file: File, run: Scope) => Promise<void>,
): Promise<void> {
  lifetime.signal.throwIfAborted();
  const run = lifetime.child();
  try {
    const file = await pickFile(host, kind, run);
    if (file !== null) await open(file, run);
  } finally {
    run.close();
    if (!lifetime.closed) host.focus();
  }
}

/** File › Import XLSX. */
export function pickXlsxWorkbook(grid: Grid, host: HTMLElement, lifetime: Scope): Promise<void> {
  // It loads while the user looks for the file, so a small workbook opens without that wait.
  requestEngineFamily("xlsxImport");
  return open_picked_file(host, lifetime, XLSX_FILES, async (file, run) => {
    const { confirmReplacement: confirm_replacement } = await import("./replace-warning.js");
    if (!(await confirm_replacement(grid, XLSX_FILES.label, run))) return;

    await grid.importWorkbook((signal) => openXlsxWorkbookFile(file, { signal }), {
      signal: run.signal,
    });
  });
}

/** File › Import CSV. */
export function pickCsvFile(grid: Grid, host: HTMLElement, lifetime: Scope): Promise<void> {
  return open_picked_file(host, lifetime, CSV_FILES, async (file, run) => {
    const { importCsvFile: import_csv_file } = await import("./csv/import-csv.js");
    await import_csv_file(grid, file, run);
  });
}

/**
 * Write the grid's workbook, with its active sheet, through `toXlsxTable`
 * and download the file. Export is rare document work: the grid loads this
 * module on first use and runs it in `run`, which replacing the document or
 * destroying the grid cancels. The grid checks that the active sheet is
 * complete before it loads this module.
 */
export async function exportWorkbookFile(
  grid: Pick<Grid, "store" | "getActiveSheet" | "progress">,
  filename: string,
  run: Scope,
  lifetime: Scope,
): Promise<void> {
  run.signal.throwIfAborted();

  const store = grid.store;
  const stored_workbook = store.getWorkbook();
  const active_sheet = grid.getActiveSheet();
  const workbook =
    stored_workbook.activeSheet === active_sheet
      ? stored_workbook
      : { ...stored_workbook, activeSheet: active_sheet };

  const progress = grid.progress({ message: `Exporting ${filename}` });
  let bytes: Uint8Array;
  try {
    bytes = await toXlsxTable(workbook, store, { signal: run.signal });
  } finally {
    progress.done();
  }
  run.signal.throwIfAborted();

  downloadBytesIn(
    lifetime,
    bytes,
    filename,
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
  );
}
