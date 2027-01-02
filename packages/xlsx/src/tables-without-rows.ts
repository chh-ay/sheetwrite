import type { SheetSnapshot, WorkbookSnapshot, WorkbookTable } from "@sheetwrite/core";
import { snapshotWithoutTables } from "@sheetwrite/core/codec";

import { MAX_ROWS } from "./drawing-anchor.js";
import {
  boundedErrorText,
  emitWarning,
  engineSnapshotLimits,
  type XlsxCodecContext,
} from "./resources.js";

interface Area {
  readonly row: number;
  readonly endRow: number;
  readonly col: number;
  readonly endCol: number;
}

function area_of({ start, end }: WorkbookTable["range"]): Area {
  return { row: start.row, endRow: end.row, col: start.col, endCol: end.col };
}

function meet(one: Area, other: Area): boolean {
  return (
    one.row <= other.endRow &&
    other.row <= one.endRow &&
    one.col <= other.endCol &&
    other.col <= one.endCol
  );
}

/** Whether nothing stands on the cells, not even a totals row, so that they can be a table's row. */
function are_free(area: Area, sheet: SheetSnapshot): boolean {
  const has_cell = sheet.cells.some(({ startRow: start_row, startCol: start_col, cells }) =>
    cells.some(({ rowOffset: row_offset, colOffset: col_offset, value }) => {
      const is_blank = value.kind === "literal" && value.value === null;
      const row = start_row + row_offset;
      const col = start_col + col_offset;
      return !is_blank && meet(area, { row, endRow: row, col, endCol: col });
    }),
  );
  if (has_cell) return false;

  const tables = (sheet.tables ?? []).map(({ range }) => area_of(range));
  const merges = (sheet.merges ?? []).map(({ r0, c0, r1, c1 }): Area => ({
    row: r0,
    endRow: r1,
    col: c0,
    endCol: c1,
  }));
  const pivots = (sheet.pivots ?? []).map(
    ({ anchor: { row, col }, savedOutput: output }): Area => ({
      row,
      endRow: row + Math.max((output?.rows ?? 1) - 1, 0),
      col,
      endCol: col + Math.max((output?.cols ?? 1) - 1, 0),
    }),
  );
  return ![...tables, ...merges, ...pivots].some((other) => meet(area, other));
}

/**
 * Every table in Excel has a row for data, and ours has none left when two people each deleted
 * one of its last two rows. In the file, it gets the row below its header if that is empty. Else
 * the file is written as if the table had been removed, and a warning names it. The same snapshot
 * comes back when every table has its rows.
 */
export async function withRowsInTables(
  snapshot: WorkbookSnapshot,
  context: XlsxCodecContext,
): Promise<{ readonly snapshot: WorkbookSnapshot; readonly hasLostTables: boolean }> {
  const left_out: { readonly sheet: SheetSnapshot; readonly table: WorkbookTable }[] = [];
  let is_changed = false;
  const sheets = snapshot.sheets.map((sheet): SheetSnapshot => {
    let { rowCount: row_count } = sheet;
    const tables = sheet.tables?.map((table): WorkbookTable => {
      const { range, headerRow: has_header, totalsRow: has_totals } = table;
      const row = range.start.row + 1;
      if (!has_header || range.end.row !== range.start.row + Number(has_totals)) return table;

      const below = { ...area_of(range), row, endRow: row };
      if (row >= MAX_ROWS || !are_free(below, sheet)) {
        left_out.push({ sheet, table });
        return table;
      }
      is_changed = true;
      row_count = Math.max(row_count, row + 1);
      return { ...table, range: { ...range, end: { ...range.end, row } } };
    });
    return tables ? { ...sheet, rowCount: row_count, tables } : sheet;
  });

  const grown = is_changed ? { ...snapshot, sheets } : snapshot;
  if (left_out.length === 0) return { snapshot: grown, hasLostTables: false };

  for (const { sheet, table } of left_out) {
    emitWarning(context, {
      code: "unsupported-feature",
      message: `The table ${table.name} has no row for data, and there is no empty row below its header. Its cells were saved without the table`,
      sheet: sheet.name,
      lost: boundedErrorText(`Table: ${table.name}`),
    });
  }
  const removed = left_out.map(({ sheet, table }) => ({ sheet: sheet.id, tableId: table.id }));
  return {
    snapshot: await snapshotWithoutTables(grown, removed, engineSnapshotLimits(context)),
    hasLostTables: true,
  };
}
