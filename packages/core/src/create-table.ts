/**
 * Insert › Table (Ctrl+T, Ctrl+L): Excel's Create Table dialog, and the
 * operations that turn its range into a workbook table as one undoable step.
 * The module loads the first time the command runs.
 */

import { cellA1 } from "./a1.js";
import { type CellCommandsHost, insertShift, SHIFT_OFF_SHEET } from "./cell-commands.js";
import { dialogCheckbox, dialogField, dialogTextBox } from "./dialog-fields.js";
import { type DialogHost, openDialog } from "./dialog.js";
import { formulaNameKey } from "./name-key.js";
import { parseRangeText } from "./panels/range-text.js";
import { currentRegion, looksLikeHeader } from "./sort-target.js";
import { rangesIntersect } from "./store/ranges.js";
import type { Range } from "./types/coordinates.js";
import type { DocumentOp } from "./types/document.js";
import type { WorkbookTable, WorkbookTableColumn } from "./types/table.js";

/** What the command reads and changes in the grid that runs it. */
export interface CreateTableHost {
  readonly dialogs: DialogHost;
  /** The selection, the sheet, the structural commit and the alert the cell commands use. */
  readonly cells: CellCommandsHost;
}

const TITLE = "Create Table";
/** Excel's messages. */
const OVERLAP = "A table can't overlap another table.";
const BAD_REFERENCE = "Reference isn't valid.";
const NOT_CREATED = "The table couldn't be created.";
/** The style Excel gives a new table: blue, with banded rows and filter buttons. */
const DEFAULT_STYLE = {
  name: "TableStyleMedium2",
  showFirstColumn: false,
  showLastColumn: false,
  showRowStripes: true,
  showColumnStripes: false,
};
/** Longest reference the range box takes. */
const MAX_REFERENCE = 255;

/**
 * The range Excel's Create Table starts with: the selected range, or the
 * current region around the active cell, or the active cell alone.
 */
function initial_range(host: CellCommandsHost): Range | null {
  const rect = host.rect();
  const deps = host.style;
  if (rect === null) return null;
  const sheet = deps.activeSheet();
  const r0 = deps.toDataRow(rect.r0);
  const r1 = deps.toDataRow(rect.r1);
  if (rect.r0 !== rect.r1 || rect.c0 !== rect.c1) {
    return {
      sheet,
      start: { row: Math.min(r0, r1), col: rect.c0 },
      end: { row: Math.max(r0, r1), col: rect.c1 },
    };
  }
  const focus = deps.selection().focusCell;
  const addr = {
    sheet,
    row: deps.toDataRow(focus?.row ?? rect.r0),
    col: focus?.col ?? rect.c0,
  };
  return currentRegion(deps.store, addr) ?? { sheet, start: addr, end: addr };
}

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

/**
 * The columns of a table over `range`, and the header cells to write. With
 * `headers`, each column takes its header cell's text, as Excel does: a blank
 * header becomes ColumnN, and a repeated one gets a number (Region2). Without,
 * every column is ColumnN.
 */
function table_columns(
  host: CellCommandsHost,
  range: Range,
  headers: boolean,
): { columns: WorkbookTableColumn[]; writes: DocumentOp[] } {
  const columns: WorkbookTableColumn[] = [];
  const writes: DocumentOp[] = [];
  const used = new Set<string>();
  for (let col = range.start.col; col <= range.end.col; col++) {
    const index = col - range.start.col + 1;
    const addr = { sheet: range.sheet, row: range.start.row, col };
    const text = headers ? host.grid.getCellText(addr).trim() : "";
    const base = text === "" ? `Column${index}` : text;
    let name = base;
    for (let suffix = 2; used.has(formulaNameKey(name)); suffix++) name = `${base}${suffix}`;
    used.add(formulaNameKey(name));
    columns.push({ id: String(index), name });
    // The header row holds the names as text, as Excel writes them.
    if (!headers || host.style.store.getCell(addr).resolved !== name) {
      writes.push({ op: "set", addr, value: { kind: "literal", value: name } });
    }
  }
  return { columns, writes };
}

/**
 * The operations that make `range` a table named `name`, or the message
 * Excel shows when it can't be one. Merged cells in the range are unmerged,
 * as Excel does. Without `headers`, a header row is inserted above the data:
 * the cells below shift down in the table's columns.
 */
function table_operations(
  host: CellCommandsHost,
  given: Range,
  headers: boolean,
  name: string,
): DocumentOp[] | string {
  const deps = host.style;
  const sheet = deps.sheet();
  let range = given;
  // A header row alone gets one empty data row under it, as in Excel.
  if (headers && range.start.row === range.end.row) {
    if (range.end.row + 1 >= sheet.rowCount) return SHIFT_OFF_SHEET;
    range = { ...range, end: { ...range.end, row: range.end.row + 1 } };
  }
  if (sheet.tables?.some((table) => rangesIntersect(table.range, range))) return OVERLAP;

  const operations: DocumentOp[] = [];
  for (const merge of sheet.merges ?? []) {
    const merged = {
      sheet: range.sheet,
      start: { row: merge.r0, col: merge.c0 },
      end: { row: merge.r1, col: merge.c1 },
    };
    if (rangesIntersect(merged, range)) {
      operations.push({ op: "removeMerge", sheet: range.sheet, merge });
    }
  }
  if (!headers) {
    const shift = insertShift(host, true, range.start.row, 1, range.start.col, range.end.col);
    if (shift === "off-sheet" || (shift === null && range.end.row + 1 >= sheet.rowCount)) {
      return SHIFT_OFF_SHEET;
    }
    if (shift !== null) operations.push(shift);
    range = { ...range, end: { ...range.end, row: range.end.row + 1 } };
  }

  const { columns, writes } = table_columns(host, range, headers);
  const table: WorkbookTable = {
    id: `table-${crypto.randomUUID()}`,
    name,
    range,
    columns,
    headerRow: true,
    totalsRow: false,
    style: DEFAULT_STYLE,
    autoFilter: { name: "autoFilter", attributes: {}, text: "", children: [] },
  };
  operations.push(...writes, { op: "addTable", table });
  return operations;
}

/** Excel's Create Table dialog; resolves to the range and the header choice, or null. */
function create_table_dialog(
  dialogs: DialogHost,
  host: CellCommandsHost,
  range: Range,
  headers: boolean,
): Promise<{ range: Range; headers: boolean } | null> {
  const body = document.createElement("div");
  body.className = "sheetwrite-dialog-section";
  const reference = dialogTextBox(reference_text(range), MAX_REFERENCE) as HTMLInputElement;
  reference.spellcheck = false;
  const has_headers = dialogCheckbox("My table has headers", headers);
  const status = document.createElement("p");
  status.className = "sheetwrite-dialog-error";
  status.setAttribute("role", "alert");
  body.append(
    dialogField("Where is the data for your table?", reference),
    has_headers.wrapper,
    status,
  );

  const sheet = host.style.sheet();
  let accepted: Range | null = null;
  const dialog = openDialog(dialogs, {
    title: TITLE,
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
      ? { range: accepted, headers: has_headers.input.checked }
      : null,
  );
}

/** Run Insert › Table for the selection of the grid behind `host`. */
export async function createTableCommand(host: CreateTableHost): Promise<void> {
  const { cells } = host;
  if (cells.style.readOnly()) return;
  const range = initial_range(cells);
  if (range === null) return;
  const answer = await create_table_dialog(
    host.dialogs,
    cells,
    range,
    looksLikeHeader(cells.style.store, range),
  );
  if (answer === null || cells.style.readOnly()) return;

  const operations = table_operations(
    cells,
    answer.range,
    answer.headers,
    default_table_name(cells),
  );
  if (typeof operations === "string") {
    cells.alert(TITLE, operations);
    return;
  }
  if (!cells.commit(operations)) cells.alert(TITLE, NOT_CREATED);
}
