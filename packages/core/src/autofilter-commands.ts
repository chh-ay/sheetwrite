// The AutoFilter's commands: Data › Filter, Clear, Reapply and Filter by
// Selected Cell's Value. In a table they act on the table's AutoFilter, else
// on the worksheet's. They apply when they are called; the header's dropdown
// is in `autofilter-actions.ts`, which loads on first use.

import { tableCommandsOf } from "./grid-dialogs.js";
import { currentRegion } from "./sort-target.js";
import { EMPTY_TABLE_AUTO_FILTER, tableHidesRows } from "./store/autofilter.js";
import { rangeContains, rangesIntersect } from "./store/ranges.js";
import { clearTableFiltersPatch, tableColumnFilterPatch } from "./store/view-patches.js";
import type { ColumnFilter } from "./types/cell.js";
import type { CellAddress, Range } from "./types/coordinates.js";
import type { DocumentOp, Sheet } from "./types/document.js";
import type { Grid } from "./types/grid.js";
import type { WorkbookTable } from "./types/table.js";

/** What the commands need from the grid beyond its public methods. */
export interface AutoFilterCommandsHost {
  readonly grid: Grid;
  readonly sheet: () => Sheet;
  /** The focus cell in sheet rows, or `null` without a selection. */
  readonly focus: () => CellAddress | null;
  /** The one selected rectangle of several cells in sheet rows, as sorting reads it. */
  readonly selectedRange: () => Range | null;
  /** Commit `op` as one undo step. */
  readonly commit: (op: DocumentOp) => void;
  readonly feedback: (message: string) => void;
}

/**
 * Whether `range`, a selection of several cells, covers part of a table and
 * cells outside it. Excel 16.0.20625 greys out Data › Filter then, and
 * Ctrl+Shift+L does nothing, with no message.
 */
export function selectionStraddlesTable(sheet: Sheet, range: Range | null): boolean {
  if (range === null) return false;
  const corner = (cell: Range["start"]) => ({ sheet: range.sheet, ...cell });
  return (sheet.tables ?? []).some(
    (table) =>
      rangesIntersect(table.range, range) &&
      !(
        rangeContains(table.range, corner(range.start)) &&
        rangeContains(table.range, corner(range.end))
      ),
  );
}

/**
 * Data › Filter (Ctrl+Shift+L). In a table it turns the table's AutoFilter
 * off, which removes its filters and shows every row, or on, as Excel does;
 * in a table without a header row it turns the header row back on, with
 * its buttons (verified in Excel 16.0.20625). Elsewhere it turns the
 * worksheet's off when there is one, else on for the range Excel picks.
 */
export function toggleAutoFilter(host: AutoFilterCommandsHost): void {
  if (selectionStraddlesTable(host.sheet(), host.selectedRange())) return;
  const table = focus_table(host);
  if (table) {
    if (!table.headerRow) {
      tableCommandsOf(host.grid)?.filterHeader(table);
      return;
    }
    host.commit({
      op: "updateTable",
      sheet: table.range.sheet,
      tableId: table.id,
      patch: { autoFilter: table.autoFilter ? null : EMPTY_TABLE_AUTO_FILTER },
    });
    return;
  }

  if (host.sheet().autoFilter) {
    host.grid.setAutoFilter(null);
    return;
  }
  const range = auto_filter_target(host);
  if (range) host.grid.setAutoFilter(range);
  else host.feedback("Select a cell in a range of data to filter.");
}

/** Data › Clear: remove every column filter of the table at the focus cell, else of the worksheet; the buttons stay. */
export function clearFilters(host: AutoFilterCommandsHost): void {
  const table = focus_table(host);
  if (table) {
    const patch = clearTableFiltersPatch(table);
    if (patch) host.commit(patch);
    return;
  }

  const sheet = host.sheet();
  if ((sheet.filters?.length ?? 0) === 0) return;
  host.commit({ op: "setSheetMeta", sheet: sheet.id, patch: { filters: [] } });
}

/**
 * Set or clear `col`'s filter in the table `tableId` as it is now (an edit
 * may have changed it while a dropdown was open), else in the worksheet.
 */
export function setColumnFilterIn(
  host: AutoFilterCommandsHost,
  tableId: string | undefined,
  col: number,
  filter: ColumnFilter | null,
): void {
  if (tableId === undefined) {
    host.grid.setColumnFilter(col, filter);
    return;
  }
  const table = host.sheet().tables?.find((candidate) => candidate.id === tableId);
  const patch = table && tableColumnFilterPatch(table, col, filter);
  if (patch) host.commit(patch);
}

/** Clear Filter: remove the filter of `col` in the table at the focus cell, else in the worksheet. */
export function clearColumnFilter(host: AutoFilterCommandsHost, col: number): void {
  setColumnFilterIn(host, focus_table(host)?.id, col, null);
}

/**
 * Data › Reapply: filter the table at the focus cell again, else the
 * worksheet, after edits changed which rows match.
 */
export function reapplyFilter(host: AutoFilterCommandsHost): void {
  const table = focus_table(host);
  if (!table) {
    host.grid.reapplyFilter();
    return;
  }
  if (!tableHidesRows(table)) return;
  host.commit({
    op: "updateTable",
    sheet: table.range.sheet,
    tableId: table.id,
    patch: { columns: table.columns },
  });
}

/** Filter the focus cell's column to its value, turning the AutoFilter on if needed. */
export function filterBySelection(host: AutoFilterCommandsHost): void {
  const focus = host.focus();
  if (!focus) return;
  const filter = { kind: "values" as const, values: [host.grid.store.getCell(focus).resolved] };
  const table = focus_table(host);
  if (table) {
    if (!table.headerRow) return;
    const patch = tableColumnFilterPatch(table, focus.col, filter);
    if (!patch) return;
    // One step, as Excel's: the AutoFilter turns on with the filter.
    host.commit(
      table.autoFilter
        ? patch
        : { ...patch, patch: { ...patch.patch, autoFilter: EMPTY_TABLE_AUTO_FILTER } },
    );
    return;
  }

  const current = host.sheet().autoFilter?.range;
  if (current && focus.col >= current.start.col && focus.col <= current.end.col) {
    host.grid.setColumnFilter(focus.col, filter);
    return;
  }

  const range = auto_filter_target(host);
  if (!range) return;
  host.commit({
    op: "setSheetMeta",
    sheet: focus.sheet,
    patch: { autoFilter: { range }, filters: [[focus.col, filter]] },
  });
}

/** The table at the focus cell, whose AutoFilter the commands act on. */
function focus_table(host: AutoFilterCommandsHost): WorkbookTable | undefined {
  const addr = host.focus();
  return addr
    ? host.sheet().tables?.find((candidate) => rangeContains(candidate.range, addr))
    : undefined;
}

/**
 * The range Data › Filter turns the worksheet's filters on for, as Excel
 * picks it: the selected range, else the current region around the focus
 * cell. `null` on an empty cell.
 */
function auto_filter_target(host: AutoFilterCommandsHost): Range | null {
  const addr = host.focus();
  if (!addr) return null;
  const range = host.selectedRange() ?? currentRegion(host.grid.store, addr);
  return range && rangeContains(range, addr) ? range : null;
}
