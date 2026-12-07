// Excel's Show Details (drill-down): a double-click on a pivot value, or
// Show Details in its menu, lists the source rows behind the value on a new
// sheet, as a table, left of the pivot's sheet. The engine names the rows
// (`detail_rows` in pivot/cell_path.rs): those the pivot counts under the
// value's row and column items, so its filters leave theirs out, and a
// collapsed item's rows stay under it, as its totals count them.
// https://support.microsoft.com/en-us/excel/expand-collapse-or-show-details-in-a-pivottable-or-pivotchart

import { gridAlert } from "../grid-dialogs.js";
import { sourceDataRange } from "../pivot-source-cells.js";
import { newSheetShape, nextSheetName } from "../sheet-commands.js";
import { storeEngine } from "../store/engine-registry.js";
import type { CellScalar, Column } from "../types/cell.js";
import type { CellAddress, Range } from "../types/coordinates.js";
import type { SheetSnapshot, SnapshotCell } from "../types/document.js";
import type { Grid } from "../types/grid.js";
import type { PivotDefinition } from "../types/pivot.js";
import type { WorkbookTable, WorkbookTableColumn } from "../types/table.js";
import { pivotCellAt } from "./pivot-cell.js";

/** Excel's message when Enable Show Details is off, or the cell is not a value. */
export const PIVOT_CANNOT_CHANGE = "Cannot change this part of a PivotTable report.";
/** Excel's style for the table Show Details creates. */
const DETAIL_TABLE_STYLE = "TableStyleMedium2";
/** Rows one window reads, so a long run of rows is read in bounded pieces. */
const READ_CHUNK_ROWS = 4096;

/** The listed source rows, row-major, with each cell's number format. */
interface DetailRows {
  readonly headers: readonly string[];
  readonly width: number;
  readonly values: readonly CellScalar[];
  readonly formats: readonly (string | undefined)[];
}

/**
 * The data rows of a pivot's source with their header names: the range,
 * its table, or a model's base table, whose rows the engine counts.
 */
function source_of(grid: Grid, pivot: PivotDefinition): { range: Range; headers: string[] } | null {
  const { source } = pivot;
  if (source.invalid) return null;
  const tables = grid.store.getWorkbook().sheets.flatMap((sheet) => sheet.tables ?? []);
  if ("range" in source) {
    const { range } = source;
    const headers: string[] = [];
    for (let col = range.start.col; col <= range.end.col; col++) {
      const header = grid.store.getCell({ sheet: range.sheet, row: range.start.row, col }).resolved;
      headers.push(
        header === null || header === "" ? `Column${col - range.start.col + 1}` : String(header),
      );
    }
    const data = sourceDataRange(source, tables);
    return data === null ? null : { range: data, headers };
  }
  const base_id = "model" in source ? source.model.table : source.table;
  const base = tables.find((table) => table.id === base_id);
  const data = base ? sourceDataRange({ table: base.id }, tables) : null;
  return base && data ? { range: data, headers: base.columns.map((column) => column.name) } : null;
}

/**
 * Data rows `rows` of `range` (offsets from its first row, ascending), one
 * window per run of consecutive rows. Each cell keeps the number format it
 * shows: its own, else its column's (a date column without one shows
 * `m/d/yyyy`), so dates list as dates, as Excel's Show Details copies them.
 */
function read_rows(
  grid: Grid,
  range: Range,
  headers: readonly string[],
  rows: Uint32Array,
): DetailRows {
  const width = range.end.col - range.start.col + 1;
  const columns = Array.from({ length: width }, (_, offset) => range.start.col + offset);
  const sheet_columns =
    grid.store.getWorkbook().sheets.find((sheet) => sheet.id === range.sheet)?.columns ?? [];
  const column_formats = columns.map((col) => {
    const column = sheet_columns[col];
    return (
      column?.cellStyle?.numberFormat ??
      column?.numberFormat ??
      (column?.type === "date" ? "m/d/yyyy" : undefined)
    );
  });
  const values: CellScalar[] = [];
  const formats: (string | undefined)[] = [];
  let at = 0;
  while (at < rows.length) {
    let end = at + 1;
    while (
      end < rows.length &&
      end - at < READ_CHUNK_ROWS &&
      rows[end] === (rows[end - 1] ?? 0) + 1
    ) {
      end++;
    }
    const first = range.start.row + (rows[at] ?? 0);
    const count = end - at;
    const window = grid.store.getDataWindow?.(
      range.sheet,
      { start: first, end: first + count },
      columns,
    );
    for (let row = 0; row < count; row++) {
      for (let offset = 0; offset < width; offset++) {
        const index = row * width + offset;
        const cell = window
          ? null
          : grid.store.getCell({
              sheet: range.sheet,
              row: first + row,
              col: range.start.col + offset,
            });
        values.push(window ? (window.values[index] ?? null) : (cell?.resolved ?? null));
        const own = window
          ? window.styles[window.styleIds[index] ?? 0]?.numberFormat
          : cell?.style.numberFormat;
        formats.push(own ?? column_formats[offset]);
      }
    }
    at = end;
  }
  return { headers, width, values, formats };
}

/** A header unique in the table, without case, as Excel names duplicate columns. */
function unique_names(headers: readonly string[]): string[] {
  const used = new Set<string>();
  return headers.map((header) => {
    const base = header.trim() === "" ? "Column" : header;
    let name = base;
    for (let suffix = 2; used.has(name.toLowerCase()); suffix++) name = `${base}${suffix}`;
    used.add(name.toLowerCase());
    return name;
  });
}

/** The first `TableN` name and `table-N` ID no table in the workbook uses. */
function next_table_identity(tables: readonly WorkbookTable[]): { id: string; name: string } {
  const ids = new Set(tables.map((table) => table.id));
  const names = new Set(tables.map((table) => table.name.toLowerCase()));
  let number = tables.length + 1;
  while (ids.has(`table-${number}`) || names.has(`table${number}`)) number += 1;
  return { id: `table-${number}`, name: `Table${number}` };
}

/** Excel's PivotTable alert, such as "Cannot change this part of a PivotTable report." */
export function pivotAlert(grid: Grid, message: string): void {
  gridAlert(grid, "PivotTable", message);
}

/**
 * Show Details for the pivot value at `address`: a new sheet, left of the
 * pivot's, with the source rows behind it as a table, in one undo step. The
 * new sheet is activated. Off for a pivot whose Enable Show Details is off,
 * where Excel says it cannot change this part of the report.
 */
export function showPivotDetails(grid: Grid, address: CellAddress): void {
  const cell = pivotCellAt(grid, address);
  const source = cell?.area === "value" ? source_of(grid, cell.pivot) : null;
  const listed =
    cell && source
      ? storeEngine(grid.store)?.pivotDetailRows(
          cell.sheet,
          cell.pivot.id,
          address.row,
          address.col,
        )
      : null;
  if (!cell || !source || !listed || cell.pivot.enableShowDetails === false) {
    pivotAlert(grid, PIVOT_CANNOT_CHANGE);
    return;
  }

  const block = read_rows(grid, source.range, source.headers, listed);
  const count = listed.length;
  const names = unique_names(block.headers);
  const sheets = grid.store.getWorkbook().sheets;
  // Left of the pivot's sheet, as Excel puts the details sheet.
  const order = Math.max(
    0,
    sheets.findIndex((sheet) => sheet.id === cell.sheet),
  );
  const ids = new Set(sheets.map((sheet) => sheet.id));
  let suffix = sheets.length + 1;
  while (ids.has(`sheet-${suffix}`)) suffix += 1;
  const id = `sheet-${suffix}`;

  const cells: SnapshotCell[] = names.map((name, col) => ({
    rowOffset: 0,
    colOffset: col,
    value: { kind: "literal", value: name },
  }));
  for (let index = 0; index < count; index++) {
    for (let col = 0; col < block.width; col++) {
      const value = block.values[index * block.width + col] ?? null;
      const format = block.formats[index * block.width + col];
      if (value === null && format === undefined) continue;
      cells.push({
        rowOffset: index + 1,
        colOffset: col,
        value: { kind: "literal", value },
        ...(format === undefined ? {} : { style: { numberFormat: format } }),
      });
    }
  }

  const shape = newSheetShape();
  const columns: Column[] = shape.columns.slice();
  const template = columns.at(-1);
  for (let col = columns.length; col < block.width; col++) {
    if (template) columns.push({ ...template, key: `C${col + 1}`, header: `C${col + 1}` });
  }
  const table_columns: WorkbookTableColumn[] = names.map((name, col) => ({
    id: `column-${col + 1}`,
    name,
  }));
  const table: WorkbookTable = {
    ...next_table_identity(sheets.flatMap((sheet) => sheet.tables ?? [])),
    range: {
      sheet: id,
      start: { row: 0, col: 0 },
      end: { row: Math.max(1, count), col: block.width - 1 },
    },
    columns: table_columns,
    headerRow: true,
    totalsRow: false,
    style: { name: DETAIL_TABLE_STYLE, showRowStripes: true },
  };
  const snapshot: SheetSnapshot = {
    id,
    name: nextSheetName(sheets),
    order,
    rowCount: Math.max(shape.rowCount, count + 2),
    columns,
    tables: [table],
    cells: [{ startRow: 0, startCol: 0, rowCount: count + 1, colCount: block.width, cells }],
  };

  const result = grid.applyTransaction({ patches: [{ op: "addSheet", sheet: snapshot }] });
  if (result.status !== "applied") {
    pivotAlert(
      grid,
      result.status === "rejected"
        ? (result.issues[0]?.message ?? PIVOT_CANNOT_CHANGE)
        : PIVOT_CANNOT_CHANGE,
    );
    return;
  }
  grid.setActiveSheet(id);
  grid.setSelection({ kind: "cell", addr: { sheet: id, row: 0, col: 0 } });
}
