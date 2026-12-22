import { downloadBytesIn } from "../download.js";
import type { Scope } from "../scope.js";
import type { CsvExportOptions, CsvExportReport } from "../types/csv.js";
import type { Grid } from "../types/grid.js";
import { exportCsv } from "./write-csv.js";

/**
 * Writes a sheet of `grid` and downloads the file. The grid loads this module
 * on first use and runs it in `run`, which replacing the document or
 * destroying the grid cancels.
 */
export async function downloadCsv(
  grid: Pick<Grid, "store" | "progress">,
  filename: string,
  options: CsvExportOptions,
  run: Scope,
  lifetime: Scope,
): Promise<CsvExportReport> {
  const signal = options.signal ? AbortSignal.any([run.signal, options.signal]) : run.signal;
  const progress = grid.progress({ message: `Exporting ${filename}` });
  try {
    const file = exportCsv(grid.store, { ...options, signal });
    const content = new Response(file.stream).blob();
    // The report fails with the cause, which the blob's own error can hide.
    content.catch(() => {});
    const report = await file.reportAfterRead;
    const blob = await content;

    signal.throwIfAborted();
    downloadBytesIn(lifetime, blob, filename, "text/csv;charset=utf-8");
    return report;
  } finally {
    progress.done();
  }
}
