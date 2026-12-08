/**
 * The table commands: Insert › Table and Format as Table (Ctrl+T, Ctrl+L),
 * with Excel's Create Table dialog, and Table Design's Resize Table, Header
 * Row and Total Row. Each change is one undoable step. The module loads the
 * first time one of them runs.
 */

import { cellA1 } from "./a1.js";
import {
  type CellCommandsHost,
  insertShift,
  SHIFT_OFF_SHEET,
  selectedRegion,
} from "./cell-commands.js";
import type { DialogHost } from "./dialog-host.js";
import { h } from "./dom.js";
import { formulaNameKey } from "./name-key.js";
import { parseRangeText } from "./panels/range-text.js";
import { looksLikeHeader } from "./sort-target.js";
import { EMPTY_TABLE_AUTO_FILTER } from "./store/autofilter.js";
import { rangesIntersect } from "./store/ranges.js";
import type { Range } from "./types/coordinates.js";
import type { DocumentOp } from "./types/document.js";
import type { WorkbookTable, WorkbookTableColumn, WorkbookTablePatch } from "./types/table.js";
import { DEFAULT_TABLE_STYLE } from "./workbook-table.js";

/** What the commands read and change in the grid that runs them. */
export interface TableCommandsHost {
  readonly dialogs: DialogHost;
  /** The selection, the sheet, the structural commit and the alert the cell commands use. */
  readonly cells: CellCommandsHost;
}

const TITLE = "Create Table";
const RESIZE_TITLE = "Resize Table";
const DESIGN_TITLE = "Table Design";
/** Excel's messages. */
const OVERLAP = "A table can't overlap another table.";
const BAD_REFERENCE = "Reference isn't valid.";
const NOT_CREATED = "The table couldn't be created.";
const NOT_CHANGED = "The table couldn't be changed.";
const RESIZE_RULE =
  "The headers must remain in the same row and the resulting table range must overlap the original table range.";
const SHIFT_TABLE =
  "This operation is not allowed. The operation is attempting to shift cells in a table on your worksheet.";
/** Longest reference the range box takes. */
const MAX_REFERENCE = 255;
/** SUBTOTAL's sum and count of the shown rows, as Excel's total row writes them. */
const SUBTOTAL_SUM = 109;
const SUBTOTAL_COUNT = 103;

/** Excel's own form of a range on the active sheet: `=$A$1:$C$9`. */
function reference_text(range: Range): string {
  const absolute = (row: number, col: number): string =>
    cellA1(row, col).replace(/^([A-Z]+)(\d+)$/, "$$$1$$$2");
  return `=${absolute(range.start.row, range.start.col)}:${absolute(range.end.row, range.end.col)}`;
}

/** Excel's next free default name: Table1, Table2, … unused by any table or defined name. */
function default_table_name(host: CellCommandsHost): string {
  const workbook = host.style.store.getWorkbook();
  const taken = new Set(
    [
      ...workbook.sheets.flatMap((sheet) => (sheet.tables ?? []).map((table) => table.name)),
      ...(workbook.namedRanges ?? []).map((name) => name.name),
    ].map(formulaNameKey),
  );
  let index = 1;
  while (taken.has(formulaNameKey(`Table${index}`))) index++;
  return `Table${index}`;
}

/** A column name not yet in `used`: `base`, or `base` with a number (Region2), as Excel makes it. */
function unique_name(base: string, used: Set<string>): string {
  let name = base;
  for (let suffix = 2; used.has(formulaNameKey(name)); suffix++) name = `${base}${suffix}`;
  used.add(formulaNameKey(name));
  return name;
}

/**
 * The columns of a table over `range`, and the header cells to write. A
 * column in `kept` (by sheet column) keeps its ID and name. Any other takes
 * its header cell's text with `headers`, as Excel does: a blank header
 * becomes ColumnN, and a repeated one gets a number (Region2). Without,
 * every new column is ColumnN.
 */
function table_columns(
  host: CellCommandsHost,
  range: Range,
  headers: boolean,
  kept: ReadonlyMap<number, WorkbookTableColumn> = new Map(),
): { columns: WorkbookTableColumn[]; writes: DocumentOp[] } {
  const columns: WorkbookTableColumn[] = [];
  const writes: DocumentOp[] = [];
  const used = new Set([...kept.values()].map((column) => formulaNameKey(column.name)));
  let next_id = Math.max(0, ...[...kept.values()].map((column) => Number(column.id) || 0)) + 1;
  for (let col = range.start.col; col <= range.end.col; col++) {
    const own = kept.get(col);
    if (own !== undefined) {
      columns.push(own);
      continue;
    }
    const index = col - range.start.col + 1;
    const addr = { sheet: range.sheet, row: range.start.row, col };
    const text = headers ? host.grid.getCellText(addr).trim() : "";
    const name = unique_name(text === "" ? `Column${index}` : text, used);
    columns.push({ id: String(next_id++), name });
    // The header row holds the names as text, as Excel writes them.
    if (!headers || host.style.store.getCell(addr).resolved !== name) {
      writes.push({ op: "set", addr, value: { kind: "literal", value: name } });
    }
  }
  return { columns, writes };
}

/** `removeMerge` for every merged cell that meets `range`; Excel unmerges them in a table. */
function unmerged(host: CellCommandsHost, range: Range): DocumentOp[] {
  const operations: DocumentOp[] = [];
  for (const merge of host.style.sheet().merges ?? []) {
    const merged = {
      sheet: range.sheet,
      start: { row: merge.r0, col: merge.c0 },
      end: { row: merge.r1, col: merge.c1 },
    };
    if (rangesIntersect(merged, range)) {
      operations.push({ op: "removeMerge", sheet: range.sheet, merge });
    }
  }
  return operations;
}

/** Whether `row` is on the sheet and empty in `range`'s columns. */
function row_free(host: CellCommandsHost, range: Range, row: number): boolean {
  const { store } = host.style;
  if (row < 0 || row >= host.style.sheet().rowCount) return false;
  for (let col = range.start.col; col <= range.end.col; col++) {
    const addr = { sheet: range.sheet, row, col };
    if (store.getCell(addr).resolved !== null || store.getFormula(addr) !== null) return false;
  }
  return true;
}

/**
 * The operations that make room for one row at `row` in `range`'s columns,
 * as Excel does for a new header or total row: none when the row is free,
 * else a shift down of the cells from there. A string is Excel's message
 * when the cells can't move.
 */
function row_room(host: CellCommandsHost, range: Range, row: number): DocumentOp[] | string {
  if (row_free(host, range, row)) return [];
  if (row >= host.style.sheet().rowCount) return SHIFT_OFF_SHEET;
  const shift = insertShift(host, true, row, 1, range.start.col, range.end.col);
  if (shift === "off-sheet") return SHIFT_OFF_SHEET;
  return shift === null ? [] : [shift];
}

/**
 * The operations that make `range` a table named `name` in `style`, or the
 * message Excel shows when it can't be one. Merged cells in the range are
 * unmerged, as Excel does. Without `headers`, a header row is inserted above
 * the data: the cells below shift down in the table's columns.
 */
function table_operations(
  host: CellCommandsHost,
  given: Range,
  headers: boolean,
  name: string,
  style: string,
): DocumentOp[] | string {
  const sheet = host.style.sheet();
  let range = given;
  // A header row alone gets one empty data row under it, as in Excel.
  if (headers && range.start.row === range.end.row) {
    if (range.end.row + 1 >= sheet.rowCount) return SHIFT_OFF_SHEET;
    range = { ...range, end: { ...range.end, row: range.end.row + 1 } };
  }
  if (sheet.tables?.some((table) => rangesIntersect(table.range, range))) return OVERLAP;

  const operations = unmerged(host, range);
  if (!headers) {
    const shift = insertShift(host, true, range.start.row, 1, range.start.col, range.end.col);
    if (shift === "off-sheet" || (shift === null && range.end.row + 1 >= sheet.rowCount)) {
      return SHIFT_OFF_SHEET;
    }
    if (shift !== null) operations.push(shift);
    range = { ...range, end: { ...range.end, row: range.end.row + 1 } };
  }

  const { columns: named, writes } = table_columns(host, range, headers);
  // The worksheet's filters over the new table's columns become the table's
  // own, so its hidden rows stay hidden (verified in Excel 16.0.20625).
  const kept_filters = new Map(
    sheet.autoFilter && rangesIntersect(sheet.autoFilter.range, range) ? (sheet.filters ?? []) : [],
  );
  const columns = named.map((column, index) => {
    const filter = kept_filters.get(range.start.col + index);
    return filter === undefined ? column : { ...column, filter };
  });
  const table: WorkbookTable = {
    id: `table-${crypto.randomUUID()}`,
    name,
    range,
    columns,
    headerRow: true,
    totalsRow: false,
    // Excel's options for a new table: banded rows and filter buttons.
    style: {
      name: style,
      showFirstColumn: false,
      showLastColumn: false,
      showRowStripes: true,
      showColumnStripes: false,
    },
    autoFilter: EMPTY_TABLE_AUTO_FILTER,
  };
  operations.push(...writes, { op: "addTable", table });
  // A worksheet AutoFilter over the table would make a file Excel repairs;
  // the table's own AutoFilter takes its place, with its filters, after the
  // table is made, so undo, which undoes the operations in order, brings it
  // back once the table is gone.
  if (sheet.autoFilter && rangesIntersect(sheet.autoFilter.range, range)) {
    operations.push({
      op: "setSheetMeta",
      sheet: sheet.id,
      patch: { autoFilter: null, filters: [] },
    });
  }
  return operations;
}

/** What Excel's range dialogs show: Create Table's, with its headers box, and Resize Table's. */
interface RangeDialog {
  readonly title: string;
  readonly prompt: string;
  /** "My table has headers", checked or not; null leaves the box out. */
  readonly headers: boolean | null;
}

/** Excel's Create Table or Resize Table dialog; resolves to the range and the header choice, or null. */
function range_dialog(
  dialogs: DialogHost,
  host: CellCommandsHost,
  range: Range,
  options: RangeDialog,
): Promise<{ range: Range; headers: boolean } | null> {
  const { code } = dialogs;
  const reference = code.dialogTextBox(reference_text(range), MAX_REFERENCE) as HTMLInputElement;
  reference.spellcheck = false;
  const has_headers =
    options.headers === null ? null : code.dialogCheckbox("My table has headers", options.headers);
  const status = h("p", { className: "sheetwrite-dialog-error", role: "alert" });
  const body = h("div", "sheetwrite-dialog-section", code.dialogField(options.prompt, reference));
  if (has_headers !== null) body.append(has_headers.wrapper);
  body.append(status);

  const sheet = host.style.sheet();
  let accepted: Range | null = null;
  const dialog = code.openDialog(dialogs, {
    title: options.title,
    body,
    buttons: [
      { label: "OK", value: "ok", default: true },
      { label: "Cancel", value: "cancel" },
    ],
    cancel: "cancel",
    initialFocus: reference,
    accept: () => {
      const parsed = parseRangeText(reference.value.trim().replace(/^=/, ""), [sheet], sheet.id);
      if ("error" in parsed) {
        status.textContent = BAD_REFERENCE;
        reference.focus();
        return false;
      }
      accepted = parsed.range;
      return true;
    },
  });
  reference.select();
  return dialog.result.then((choice) =>
    choice === "ok" && accepted !== null
      ? { range: accepted, headers: has_headers?.input.checked ?? true }
      : null,
  );
}

/**
 * Run Insert › Table, or Format as Table with `style`, for the selection of
 * the grid behind `host`: Excel's Create Table dialog first.
 */
export async function createTableCommand(
  host: TableCommandsHost,
  style = DEFAULT_TABLE_STYLE,
): Promise<void> {
  const { cells } = host;
  if (cells.style.readOnly()) return;
  const range = selectedRegion(cells);
  if (range === null) return;
  const answer = await range_dialog(host.dialogs, cells, range, {
    title: TITLE,
    prompt: "Where is the data for your table?",
    headers: looksLikeHeader(cells.style.store, range),
  });
  if (answer === null || cells.style.readOnly()) return;

  const operations = table_operations(
    cells,
    answer.range,
    answer.headers,
    default_table_name(cells),
    style,
  );
  if (typeof operations === "string") {
    cells.alert(TITLE, operations);
    return;
  }
  if (!cells.commit(operations)) cells.alert(TITLE, NOT_CREATED);
}

function update(table: WorkbookTable, patch: WorkbookTablePatch): DocumentOp {
  return { op: "updateTable", sheet: table.range.sheet, tableId: table.id, patch };
}

/**
 * Table Design › Resize Table: Excel's dialog with the table's range. As in
 * Excel, the header row stays in its row and the new range overlaps the old
 * one; columns that stay keep their names, and new ones take their header
 * cells' text.
 */
export async function resizeTableCommand(
  host: TableCommandsHost,
  table: WorkbookTable,
): Promise<void> {
  const { cells } = host;
  if (cells.style.readOnly()) return;
  const answer = await range_dialog(host.dialogs, cells, table.range, {
    title: RESIZE_TITLE,
    prompt: "Select the new data range for your table:",
    headers: null,
  });
  if (answer === null || cells.style.readOnly()) return;
  const { range } = answer;
  if (
    (table.headerRow && range.start.row !== table.range.start.row) ||
    !rangesIntersect(range, table.range)
  ) {
    cells.alert(RESIZE_TITLE, RESIZE_RULE);
    return;
  }
  const others = cells.style.sheet().tables?.filter((other) => other.id !== table.id) ?? [];
  if (others.some((other) => rangesIntersect(other.range, range))) {
    cells.alert(RESIZE_TITLE, OVERLAP);
    return;
  }
  const kept = new Map(
    table.columns.map((column, index) => [table.range.start.col + index, column] as const),
  );
  const { columns, writes } = table_columns(cells, range, table.headerRow, kept);
  const operations = [...unmerged(cells, range), ...writes, update(table, { range, columns })];
  if (!cells.commit(operations)) cells.alert(RESIZE_TITLE, NOT_CHANGED);
}

/** Empty one row of the table's cells. */
function clear_row(table: WorkbookTable, row: number): DocumentOp {
  const { sheet, start, end } = table.range;
  return {
    op: "clearRange",
    range: { sheet, start: { row, col: start.col }, end: { row, col: end.col } },
    contents: true,
  };
}

/**
 * Table Design › Header Row: off, the header row leaves the table, its cells
 * are emptied and the table's filter buttons go, as Excel turns AutoFilter off
 * with it; the column names stay with the table. On, the names come back in
 * the row above the data, which must be free.
 */
function header_row(
  host: CellCommandsHost,
  table: WorkbookTable,
  on: boolean,
): DocumentOp[] | string {
  const { range } = table;
  if (!on) {
    if (range.start.row === range.end.row - (table.totalsRow ? 1 : 0)) return NOT_CHANGED;
    return [
      clear_row(table, range.start.row),
      update(table, {
        headerRow: false,
        range: { ...range, start: { ...range.start, row: range.start.row + 1 } },
        autoFilter: null,
      }),
    ];
  }
  // The header needs the free row above the data: a table's cells never shift
  // in part, so cells there refuse it with Excel's message.
  const above = range.start.row - 1;
  if (!row_free(host, range, above)) return SHIFT_TABLE;
  const names: DocumentOp[] = table.columns.map((column, index) => ({
    op: "set",
    addr: { sheet: range.sheet, row: above, col: range.start.col + index },
    value: { kind: "literal", value: column.name },
  }));
  const grown = { ...range, start: { ...range.start, row: above } };
  return [...names, update(table, { headerRow: true, range: grown })];
}

/**
 * Table Design › Total Row: on, a row under the data (shifted down from what
 * is below when that isn't free) with "Total" under the first column and a
 * SUBTOTAL of the last, as Excel writes them; off, the row leaves the table,
 * emptied.
 */
function total_row(
  host: CellCommandsHost,
  table: WorkbookTable,
  on: boolean,
): DocumentOp[] | string {
  const { range } = table;
  if (!on) {
    if (range.end.row - 1 === range.start.row && table.headerRow) return NOT_CHANGED;
    const columns = table.columns.map(
      ({ totalsRowLabel: _label, totalsRowFunction: _function, ...column }) => column,
    );
    return [
      clear_row(table, range.end.row),
      update(table, {
        totalsRow: false,
        range: { ...range, end: { ...range.end, row: range.end.row - 1 } },
        columns,
      }),
    ];
  }
  const row = range.end.row + 1;
  const room = row_room(host, range, row);
  if (typeof room === "string") return room;
  const last = table.columns.length - 1;
  const first_data = {
    sheet: range.sheet,
    row: range.start.row + (table.headerRow ? 1 : 0),
    col: range.end.col,
  };
  const numeric = typeof host.style.store.getCell(first_data).resolved === "number";
  // Structured references escape [, ], # and ' with a '.
  const column_name = (table.columns[last]?.name ?? "").replace(/[[\]#']/g, "'$&");
  const subtotal = `=SUBTOTAL(${numeric ? SUBTOTAL_SUM : SUBTOTAL_COUNT},${table.name}[${column_name}])`;
  const columns = table.columns.map((column, index) => {
    if (index === last) return { ...column, totalsRowFunction: numeric ? "sum" : "count" } as const;
    return index === 0 ? { ...column, totalsRowLabel: "Total" } : column;
  });
  const writes: DocumentOp[] = [
    {
      op: "set",
      addr: { sheet: range.sheet, row, col: range.end.col },
      value: { kind: "formula", src: subtotal },
    },
  ];
  if (last > 0) {
    writes.push({
      op: "set",
      addr: { sheet: range.sheet, row, col: range.start.col },
      value: { kind: "literal", value: "Total" },
    });
  }
  const extended = { ...range, end: { ...range.end, row } };
  return [...room, ...writes, update(table, { totalsRow: true, range: extended, columns })];
}

/** Table Design › Header Row or Total Row for `table`, as one undoable step. */
export function tableRowCommand(
  cells: CellCommandsHost,
  table: WorkbookTable,
  part: "header" | "total",
  on: boolean,
): void {
  if (cells.style.readOnly()) return;
  const operations = part === "header" ? header_row(cells, table, on) : total_row(cells, table, on);
  if (typeof operations === "string") {
    cells.alert(DESIGN_TITLE, operations);
    return;
  }
  if (!cells.commit(operations)) cells.alert(DESIGN_TITLE, NOT_CHANGED);
}

/**
 * Data › Filter in a table without a header row: Excel 16.0.20625 turns the
 * header row back on, with its filter buttons, as Header Row would and in
 * the same step.
 */
export function tableFilterHeaderCommand(cells: CellCommandsHost, table: WorkbookTable): void {
  if (cells.style.readOnly()) return;
  const operations = header_row(cells, table, true);
  if (typeof operations === "string") {
    cells.alert(DESIGN_TITLE, operations);
    return;
  }
  const with_buttons = operations.map((operation) =>
    operation.op === "updateTable"
      ? { ...operation, patch: { ...operation.patch, autoFilter: EMPTY_TABLE_AUTO_FILTER } }
      : operation,
  );
  if (!cells.commit(with_buttons)) cells.alert(DESIGN_TITLE, NOT_CHANGED);
}
