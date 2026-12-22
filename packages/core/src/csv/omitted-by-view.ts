import type { CsvExportReport } from "../types/csv.js";

/** Tells the user which hidden rows and columns the file lacks; `undefined` when it has all. */
export function omittedByViewNotice(
  filename: string,
  { rowCount, columnCount }: CsvExportReport["omittedByView"],
): string | undefined {
  const parts: string[] = [];
  if (rowCount > 0) {
    parts.push(`${rowCount.toLocaleString("en-US")} hidden ${rowCount === 1 ? "row" : "rows"}`);
  }

  if (columnCount > 0) {
    parts.push(`${columnCount} hidden ${columnCount === 1 ? "column" : "columns"}`);
  }

  return parts.length > 0 ? `Exported ${filename} without ${parts.join(" and ")}.` : undefined;
}
