import { h } from "./dom.js";
import { downloadBytesIn } from "./download.js";
import type { RibbonButtonSpec } from "./ribbon/command-spec.js";
import { Scope } from "./scope.js";
import type { WorkbookSnapshot } from "./types/document.js";
import type { Grid } from "./types/grid.js";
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

/**
 * The workbook `source` gives. An abort rejects at once with `signal.reason`,
 * even when the loader ignores the signal, so a loader that never settles
 * does not hold the caller's operation.
 */
export async function loadWorkbook(
  source: WorkbookSnapshot | ((signal: AbortSignal) => Promise<WorkbookSnapshot>),
  signal: AbortSignal,
): Promise<WorkbookSnapshot> {
  signal.throwIfAborted();
  const stopped = Promise.withResolvers<never>();
  const abort = (): void => stopped.reject(signal.reason);
  signal.addEventListener("abort", abort, { once: true });

  try {
    return await Promise.race([
      typeof source === "function" ? source(signal) : source,
      stopped.promise,
    ]);
  } finally {
    signal.removeEventListener("abort", abort);
  }
}

/** Native file selection keeps keyboard and assistive-technology behavior with the browser. */
export async function pickXlsxWorkbook(
  grid: Grid,
  host: HTMLElement,
  lifetime: Scope,
): Promise<void> {
  lifetime.signal.throwIfAborted();
  const run = lifetime.child();
  const selected = Promise.withResolvers<File | null>();
  const picker = h("input", {
    type: "file",
    accept: ".xlsx,application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    "aria-label": "Import XLSX",
    hidden: true,
  });
  host.append(picker);
  run.add(() => {
    picker.remove();
    selected.resolve(null);
  });
  picker.addEventListener("change", () => selected.resolve(picker.files?.item(0) ?? null), {
    once: true,
    signal: run.signal,
  });
  picker.addEventListener("cancel", () => selected.resolve(null), {
    once: true,
    signal: run.signal,
  });

  try {
    picker.click();
    const file = await selected.promise;
    if (file !== null) {
      await grid.importWorkbook((signal) => openXlsxWorkbookFile(file, { signal }), {
        signal: run.signal,
      });
    }
  } finally {
    run.close();
    if (!lifetime.closed) host.focus();
  }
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
