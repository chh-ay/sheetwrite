// Excel's Show Details (drill-down): a double-click on a pivot value, or
// Show Details in its menu, lists the source rows behind the value on a new
// sheet, as a table, left of the pivot's sheet. A row counts when its row
// and column items are those of the value, when it passes the pivot's
// filters, and when the items it falls under are ones the output shows, so
// a label or value filter that hides an item leaves its rows out too.
// https://support.microsoft.com/en-us/excel/expand-collapse-or-show-details-in-a-pivottable-or-pivotchart

import { alertDialog } from "../dialog.js";
import { dialogHostOf } from "../grid-dialogs.js";
import { newSheetShape, nextSheetName } from "../sheet-commands.js";
import type { CellScalar, Column } from "../types/cell.js";
import type { CellAddress } from "../types/coordinates.js";
import type { SheetSnapshot, SnapshotCell } from "../types/document.js";
import type { Grid } from "../types/grid.js";
import type { PivotDefinition } from "../types/pivot.js";
import type { WorkbookTable, WorkbookTableColumn } from "../types/table.js";
import {
  type PivotCell,
  type PivotItem,
  type PivotOutput,
  pivotOutputAt,
  pivotOutputCell,
  pivotRowPaths,
} from "./pivot-cell.js";
import { sourceDataRange } from "./pivot-model.js";

/** Excel's message when Enable Show Details is off, or the cell is not a value. */
export const PIVOT_CANNOT_CHANGE = "Cannot change this part of a PivotTable report.";
/** Excel's style for the table Show Details creates. */
const DETAIL_TABLE_STYLE = "TableStyleMedium2";
/** Rows one window reads, so a large source is read in bounded pieces. */
const READ_CHUNK_ROWS = 4096;

/** One source table, read whole: its data rows row-major, with each cell's number format. */
interface SourceBlock {
  readonly headers: readonly string[];
  readonly width: number;
  readonly rows: number;
  readonly values: readonly CellScalar[];
  readonly formats: readonly (string | undefined)[];
}

/**
 * The grouping key of a value, as the engine's `key_part`: blank, FALSE, 0
 * and empty text are one item; text compares without case.
 */
function item_key(value: CellScalar): string {
  if (value === null || value === false || value === 0 || value === "") return "z";
  if (typeof value === "number") return `n${value}`;
  if (typeof value === "string") return `t${value.toLowerCase()}`;
  return "b";
}

function path_key(values: readonly CellScalar[]): string {
  return values.map(item_key).join("\u0000");
}

/**
 * The data rows of `range` on its sheet, with their header names. Each
 * cell keeps the number format it shows: its own, else its column's (a date
 * column without one shows `m/d/yyyy`), so dates list as dates, as Excel's
 * Show Details copies them.
 */
function read_block(
  grid: Grid,
  range: { sheet: string; start: { row: number; col: number }; end: { row: number; col: number } },
  headers: readonly string[],
): SourceBlock {
  const width = range.end.col - range.start.col + 1;
  const rows = range.end.row - range.start.row + 1;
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
  for (let start = range.start.row; start <= range.end.row; start += READ_CHUNK_ROWS) {
    const end = Math.min(range.end.row + 1, start + READ_CHUNK_ROWS);
    const window = grid.store.getDataWindow?.(range.sheet, { start, end }, columns);
    for (let row = start; row < end; row++) {
      for (let offset = 0; offset < width; offset++) {
        if (window) {
          const index = (row - start) * width + offset;
          values.push(window.values[index] ?? null);
          formats.push(
            window.styles[window.styleIds[index] ?? 0]?.numberFormat ?? column_formats[offset],
          );
        } else {
          const cell = grid.store.getCell({
            sheet: range.sheet,
            row,
            col: range.start.col + offset,
          });
          values.push(cell.resolved);
          formats.push(cell.style.numberFormat ?? column_formats[offset]);
        }
      }
    }
  }
  return { headers, width, rows, values, formats };
}

function table_block(grid: Grid, table: WorkbookTable): SourceBlock {
  const tables = grid.store.getWorkbook().sheets.flatMap((sheet) => sheet.tables ?? []);
  const range = sourceDataRange({ table: table.id }, tables);
  const headers = table.columns.map((column) => column.name);
  return range === null
    ? { headers, width: headers.length, rows: 0, values: [], formats: [] }
    : read_block(grid, range, headers);
}

/** A Show Details source: the rows it lists, and pivot field `field` of listed row `row`. */
interface DetailSource {
  readonly block: SourceBlock;
  readonly field: (field: number, row: number) => CellScalar;
}

/**
 * What Show Details lists and the value of each pivot field in each listed
 * row: the source range or table, or a model's base table, whose related
 * fields are looked up through the model's relationships.
 */
function source_of(grid: Grid, pivot: PivotDefinition): DetailSource | null {
  const { source } = pivot;
  if (source.invalid) return null;
  const workbook = grid.store.getWorkbook();
  const tables = workbook.sheets.flatMap((sheet) => sheet.tables ?? []);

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
    const block =
      data === null
        ? { headers, width: headers.length, rows: 0, values: [], formats: [] }
        : read_block(grid, data, headers);
    return { block, field: (field, row) => block.values[row * block.width + field] ?? null };
  }

  const base_id = "model" in source ? source.model.table : source.table;
  const base = tables.find((table) => table.id === base_id);
  if (base === undefined) return null;
  const block = table_block(grid, base);
  if ("table" in source) {
    return { block, field: (field, row) => block.values[row * block.width + field] ?? null };
  }

  // Each table the base reaches, and the row of it each base row reaches.
  const reached = new Map<string, { block: SourceBlock; table: WorkbookTable; rows: Int32Array }>();
  reached.set(base.id, {
    block,
    table: base,
    rows: Int32Array.from({ length: block.rows }, (_, row) => row),
  });
  const relationships = workbook.dataModel?.relationships ?? [];
  for (const [id, from] of reached) {
    for (const relationship of relationships) {
      if (relationship.from.table !== id || reached.has(relationship.to.table)) continue;
      const to_table = tables.find((table) => table.id === relationship.to.table);
      const from_col = from.table.columns.findIndex(
        (column) => column.id === relationship.from.column,
      );
      const to_col = to_table?.columns.findIndex((column) => column.id === relationship.to.column);
      if (to_table === undefined || from_col < 0 || to_col === undefined || to_col < 0) continue;
      const to_block = table_block(grid, to_table);
      const key_rows = new Map<string, number>();
      for (let row = to_block.rows - 1; row >= 0; row--) {
        const key = to_block.values[row * to_block.width + to_col] ?? null;
        if (key !== null && key !== "") key_rows.set(item_key(key), row);
      }
      const rows = from.rows.map((at) => {
        if (at < 0) return -1;
        const key = from.block.values[at * from.block.width + from_col] ?? null;
        return key === null || key === "" ? -1 : (key_rows.get(item_key(key)) ?? -1);
      });
      reached.set(to_table.id, { block: to_block, table: to_table, rows });
    }
  }

  const fields = source.model.fields.map((ref) => {
    const holder = reached.get(ref.table);
    const col = holder?.table.columns.findIndex((column) => column.id === ref.column) ?? -1;
    return holder && col >= 0 ? { holder, col } : null;
  });
  return {
    block,
    field: (field, row) => {
      const found = fields[field];
      const at = found?.holder.rows[row] ?? -1;
      return found && at >= 0
        ? (found.holder.block.values[at * found.holder.block.width + found.col] ?? null)
        : null;
    },
  };
}

/**
 * The full row and column paths the output shows, as keys: a source row
 * counts only under a shown innermost item, which leaves out the rows of
 * items a label or value filter hides. Null for an axis without fields.
 */
function shown_paths(
  grid: Grid,
  output: PivotOutput,
): {
  rows: Set<string> | null;
  columns: Set<string> | null;
} {
  const { pivot, result } = output;
  const rows = pivot.rows.length > 0 ? new Set<string>() : null;
  const columns = pivot.columns.length > 0 ? new Set<string>() : null;
  if (rows) {
    for (const path of pivotRowPaths(grid, output)) {
      if (path.length === pivot.rows.length) rows.add(path_key(path.map((item) => item.value)));
    }
  }
  if (columns) {
    for (let col = result.labelCols; col < result.cols; col++) {
      const items = pivotOutputCell(output, result.rows - 1, col).columnItems;
      if (items.length === pivot.columns.length) {
        columns.add(path_key(items.map((item) => item.value)));
      }
    }
  }
  return { rows, columns };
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

/**
 * The source rows behind the value of `cell`, by row number in the source
 * block, top to bottom.
 */
function detail_rows(
  grid: Grid,
  output: PivotOutput,
  cell: PivotCell,
  source: DetailSource,
): number[] {
  const { pivot } = cell;
  const wanted = (items: readonly PivotItem[]) =>
    items.map((item) => ({ field: item.field, key: item_key(item.value) }));
  const match = [...wanted(cell.rowItems), ...wanted(cell.columnItems)];
  const keep = (pivot.filters ?? []).map((filter) => ({
    field: filter.field,
    keys: new Set(filter.values.map(item_key)),
  }));
  const shown = shown_paths(grid, output);

  const rows: number[] = [];
  for (let row = 0; row < source.block.rows; row++) {
    const key_of = (field: number) => item_key(source.field(field, row));
    if (!match.every((item) => key_of(item.field) === item.key)) continue;
    if (!keep.every((filter) => filter.keys.has(key_of(filter.field)))) continue;
    if (shown.rows && !shown.rows.has(pivot.rows.map(key_of).join("\u0000"))) continue;
    if (shown.columns && !shown.columns.has(pivot.columns.map(key_of).join("\u0000"))) continue;
    rows.push(row);
  }
  return rows;
}

function alert(grid: Grid, message: string): void {
  const dialogs = dialogHostOf(grid);
  if (dialogs) void alertDialog(dialogs, { title: "PivotTable", message });
}

/**
 * Show Details for the pivot value at `address`: a new sheet, left of the
 * pivot's, with the source rows behind it as a table, in one undo step. The
 * new sheet is activated. Off for a pivot whose Enable Show Details is off,
 * where Excel says it cannot change this part of the report.
 */
export function showPivotDetails(grid: Grid, address: CellAddress): void {
  const output = pivotOutputAt(grid, address);
  const cell =
    output &&
    pivotOutputCell(
      output,
      address.row - output.result.anchor.row,
      address.col - output.result.anchor.col,
    );
  const source = cell && cell.area === "value" ? source_of(grid, cell.pivot) : null;
  if (!output || !cell || !source || cell.pivot.enableShowDetails === false) {
    alert(grid, PIVOT_CANNOT_CHANGE);
    return;
  }

  const rows = detail_rows(grid, output, cell, source);
  const { block } = source;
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
  for (const [index, row] of rows.entries()) {
    for (let col = 0; col < block.width; col++) {
      const value = block.values[row * block.width + col] ?? null;
      const format = block.formats[row * block.width + col];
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
      end: { row: Math.max(1, rows.length), col: block.width - 1 },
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
    rowCount: Math.max(shape.rowCount, rows.length + 2),
    columns,
    tables: [table],
    cells: [{ startRow: 0, startCol: 0, rowCount: rows.length + 1, colCount: block.width, cells }],
  };

  const result = grid.applyTransaction({ patches: [{ op: "addSheet", sheet: snapshot }] });
  if (result.status !== "applied") {
    alert(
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
