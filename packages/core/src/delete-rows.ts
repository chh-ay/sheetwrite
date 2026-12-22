import type { DocumentOp, Sheet } from "./types/document.js";

/**
 * The operations that delete rows for a person, as Excel does: a table that
 * would lose all of its data keeps the first data row, emptied.
 */
export function deleteRowsOperations(sheet: Sheet, at: number, count: number): DocumentOp[] {
  const end = at + count;
  const kept = new Set<number>();
  for (const { range, headerRow: header_row, totalsRow: totals_row } of sheet.tables ?? []) {
    const first = range.start.row + (header_row ? 1 : 0);
    const last = range.end.row - (totals_row ? 1 : 0);
    const loses_its_data = at <= first && first <= last && last < end;
    const goes = at <= range.start.row && range.end.row < end;
    if (loses_its_data && !goes) kept.add(first);
  }

  const operations: DocumentOp[] = [];
  let below = end;
  // From the bottom up, so that no deletion moves the rows of the next one.
  for (const row of [...kept].sort((left, right) => right - left)) {
    if (row + 1 < below) {
      operations.push({ op: "removeRows", sheet: sheet.id, at: row + 1, count: below - row - 1 });
    }
    operations.push({
      op: "clearRange",
      range: {
        sheet: sheet.id,
        start: { row, col: 0 },
        end: { row, col: sheet.columns.length - 1 },
      },
    });
    below = row;
  }
  if (at < below) operations.push({ op: "removeRows", sheet: sheet.id, at, count: below - at });

  return operations;
}
