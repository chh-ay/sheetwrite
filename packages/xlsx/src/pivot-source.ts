import type { PivotDefinition, SheetSnapshot, WorkbookSnapshot } from "@sheetwrite/core";

import { emitWarning, type XlsxCodecContext } from "./resources.js";

/** Whether the workbook has the sheet or table that `pivot` reads. */
export function pivotSourceExists(snapshot: WorkbookSnapshot, pivot: PivotDefinition): boolean {
  const { source } = pivot;
  if ("range" in source) {
    return snapshot.sheets.some((sheet) => sheet.id === source.range.sheet);
  }

  const id = "model" in source ? source.model.table : source.table;
  if (snapshot.sheets.some((sheet) => sheet.tables?.some((table) => table.id === id))) return true;

  const stored = snapshot.workbook.dataModel?.storedTables ?? [];
  return "model" in source && stored.some((table) => table.id === id);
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
