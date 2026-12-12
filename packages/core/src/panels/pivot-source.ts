// The data Insert › PivotTable analyzes, as Excel's Create PivotTable dialog
// chooses it: the Table/Range box, filled from the selection's current
// region or the table that holds it, or the workbook's Data Model. Kept
// free of the panel chunk, so the ribbon form can fill its box without it.

import { colToA1 } from "../a1.js";
import type { ModelTableColumns } from "../data-model.js";
import { sheetNameKey } from "../name-key.js";
import { currentRegion } from "../sort-target.js";
import type { Range, Selection } from "../types/coordinates.js";
import type { TableRelationship } from "../types/data-model.js";
import type { Grid } from "../types/grid.js";
import type { PivotSource } from "../types/pivot.js";
import type { WorkbookTable } from "../types/table.js";
import { modelTableEntries } from "./model-tables.js";
import { parseRangeText } from "./range-text.js";

/** What the Create PivotTable dialog chose to analyze. */
export interface PivotSourceChoice {
  /** The Table/Range box's text, or Excel's "Use this workbook's Data Model". */
  readonly data: { readonly kind: "range"; readonly text: string } | { readonly kind: "model" };
  /** Excel's "Add this data to the Data Model". */
  readonly addToDataModel: boolean;
}

/** Excel's message for a Table/Range box that names no table or range. */
const PIVOT_SOURCE_ERROR = "Reference isn't valid.";
/** The Data Model reads tables; a plain range has to become one first. */
const PIVOT_MODEL_NEEDS_TABLE = "Format the data as a table first: the Data Model reads tables.";
/** "Use this workbook's Data Model" with no table in the workbook. */
const PIVOT_MODEL_EMPTY = "This workbook's Data Model has no tables.";

/** The table whose rectangle holds all of `range`, if one does. */
function table_holding(range: Range, tables: readonly WorkbookTable[]): WorkbookTable | undefined {
  return tables.find(
    (table) =>
      table.range.sheet === range.sheet &&
      table.range.start.row <= range.start.row &&
      table.range.start.col <= range.start.col &&
      table.range.end.row >= range.end.row &&
      table.range.end.col >= range.end.col,
  );
}

/** The rectangle of `selection`: a single cell, a range, or the first of several. */
function selected_rectangle(selection: Selection | null): Range | null {
  if (selection === null) return null;
  if (selection.kind === "cell") {
    return { sheet: selection.addr.sheet, start: selection.addr, end: selection.addr };
  }
  if (selection.kind === "range") return selection.range;
  if (selection.kind === "multi") return selection.ranges[0] ?? null;
  return null;
}

/**
 * The range Excel puts in the Table/Range box: a multi-cell selection as it
 * is, or the current region around a single selected cell, Ctrl+A's block of
 * filled cells. Null on an empty cell or a whole-row or whole-column selection.
 */
function pivot_source_range(grid: Grid): Range | null {
  const rectangle = selected_rectangle(grid.getSelection());
  if (rectangle === null) return null;
  const single =
    rectangle.start.row === rectangle.end.row && rectangle.start.col === rectangle.end.col;
  if (!single) return rectangle;
  return currentRegion(grid.store, { sheet: rectangle.sheet, ...rectangle.start });
}

/**
 * The text Excel first shows in the Table/Range box: the name of the table
 * that holds the source range, or the range as an absolute, sheet-qualified
 * reference such as `Sheet1!$A$1:$D$20`. Empty when there is nothing to analyze.
 */
export function pivotSourceText(grid: Grid): string {
  const range = pivot_source_range(grid);
  if (range === null) return "";
  const workbook = grid.store.getWorkbook();
  const tables = workbook.sheets.flatMap((sheet) => sheet.tables ?? []);
  const table = table_holding(range, tables);
  if (table !== undefined) return table.name;
  const sheet = workbook.sheets.find((candidate) => candidate.id === range.sheet);
  if (sheet === undefined) return "";
  const corner = (row: number, col: number): string => `$${colToA1(col)}$${row + 1}`;
  const name = /^[A-Za-z_][A-Za-z0-9_.]*$/.test(sheet.name)
    ? sheet.name
    : `'${sheet.name.replaceAll("'", "''")}'`;
  return `${name}!${corner(range.start.row, range.start.col)}:${corner(range.end.row, range.end.col)}`;
}

/**
 * The base table of the workbook's Data Model: the table on the many side
 * of the most relationships that is on the one side of none, as a fact table
 * is; else the first table. Undefined without tables.
 */
function model_base_table(
  tables: readonly ModelTableColumns[],
  relationships: readonly TableRelationship[],
): ModelTableColumns | undefined {
  const lookups = new Set(relationships.map((relationship) => relationship.to.table));
  let base: ModelTableColumns | undefined;
  let most = -1;
  for (const table of tables) {
    if (lookups.has(table.id)) continue;
    const count = relationships.filter(
      (relationship) => relationship.from.table === table.id,
    ).length;
    if (count > most) {
      base = table;
      most = count;
    }
  }
  return base ?? tables[0];
}

/** A model source over `table`, its columns as the fields in order. */
function model_source(table: ModelTableColumns): PivotSource {
  return {
    model: {
      table: table.id,
      fields: table.columns.map((column) => ({ table: table.id, column: column.id })),
    },
  };
}

/**
 * The source `choice` names, or the message the dialog shows under it. A
 * typed name is a table's, ignoring case; a range inside a table reads that
 * table, so the pivot follows its rows as Excel's does.
 */
export function resolvePivotSource(grid: Grid, choice: PivotSourceChoice): PivotSource | string {
  const workbook = grid.store.getWorkbook();
  const tables = workbook.sheets.flatMap((sheet) => sheet.tables ?? []);
  if (choice.data.kind === "model") {
    const base = model_base_table(
      modelTableEntries(workbook),
      workbook.dataModel?.relationships ?? [],
    );
    return base === undefined ? PIVOT_MODEL_EMPTY : model_source(base);
  }

  const text = choice.data.text.trim();
  const named = tables.find((table) => sheetNameKey(table.name) === sheetNameKey(text));
  let table = named;
  if (table === undefined) {
    const parsed = parseRangeText(text, workbook.sheets, grid.getActiveSheet());
    if ("error" in parsed) return PIVOT_SOURCE_ERROR;
    table = table_holding(parsed.range, tables);
    if (table === undefined) {
      return choice.addToDataModel ? PIVOT_MODEL_NEEDS_TABLE : { range: parsed.range };
    }
  }
  return choice.addToDataModel ? model_source(table) : { table: table.id };
}
