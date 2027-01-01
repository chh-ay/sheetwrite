import type { PivotDefinition, SheetSnapshot, WorkbookSnapshot } from "@sheetwrite/core";

import { emitWarning, type XlsxCodecContext } from "./resources.js";

/** Whether the workbook has the sheet, or every table, that `pivot` reads. */
export function pivotSourceExists(snapshot: WorkbookSnapshot, pivot: PivotDefinition): boolean {
  const { source } = pivot;
  if ("range" in source) {
    return snapshot.sheets.some((sheet) => sheet.id === source.range.sheet);
  }

  const on_sheets = snapshot.sheets.flatMap((sheet) => sheet.tables ?? []);
  if (!("model" in source)) return on_sheets.some((table) => table.id === source.table);

  const tables = [...on_sheets, ...(snapshot.workbook.dataModel?.storedTables ?? [])];
  const ids = new Set(tables.map((table) => table.id));
  return [source.model, ...source.model.fields].every(({ table }) => ids.has(table));
}

/**
 * Marks the pivots of a dashboard whose source is no longer in the file. They stay, because the
 * dashboard has a place for each and the file holds no cells to show instead.
 */
export function markMissingPivotSources(
  snapshot: WorkbookSnapshot,
  dashboard: SheetSnapshot,
  context: XlsxCodecContext,
): void {
  for (const pivot of dashboard.pivots ?? []) {
    if (pivot.source.invalid || pivotSourceExists(snapshot, pivot)) continue;

    pivot.source = { ...pivot.source, invalid: true };
    emitWarning(context, {
      code: "unsupported-feature",
      message: `The dashboard's pivot table ${pivot.name} shows #REF! because its source is not in the file`,
      sheet: dashboard.name,
    });
  }
}
