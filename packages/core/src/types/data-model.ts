// Data model contracts: relationships between workbook tables.
// No runtime values live here.

import type { WorkbookTableId } from "./table.js";

/** One column of a model table, by stable IDs that survive renames and moves. */
export interface TableColumnRef {
  /** Stable `WorkbookTable.id`, or `StoredTable.id` for a stored table. */
  table: WorkbookTableId;
  /** Stable `WorkbookTableColumn.id`, or `StoredTableColumn.id`. */
  column: string;
}

/**
 * One-to-many link between two workbook tables with a single key column on
 * each side. Each `from` row matches at most one `to` row.
 *
 * The names follow `x15:modelRelationship`: `from` is the foreign-key (many)
 * side and `to` is the primary-key (one) side. A relationship whose table or
 * column was removed stays saved, so undoing the removal restores it.
 */
export interface TableRelationship {
  /** Stable identity, unique in the workbook. */
  id: string;
  /** Many side: the foreign-key column. */
  from: TableColumnRef;
  /** One side: the key column, whose non-blank values must be unique. */
  to: TableColumnRef;
  /**
   * Whether filters follow the relationship; absent means active. Between
   * two tables there is one active path, as in Excel. An inactive one takes
   * part only where a measure's `USERELATIONSHIP` turns it on.
   */
  active?: boolean;
}

/** A DAX formula evaluated separately in each pivot cell's filter context. */
export interface Measure {
  /** Stable identity, unique in the workbook. */
  id: string;
  /** Caption, unique among measures ignoring case. */
  name: string;
  /** Home table, workbook or stored, used to organize the field list. */
  table: WorkbookTableId;
  /** DAX formula with its leading `=`, as Excel's Power Pivot writes it. */
  formula: string;
}

/**
 * A column of the data model computed by a DAX formula once for each row of
 * its table, in that row's context and with no filter, as Excel's Power
 * Pivot computes a calculated column. Measures, other calculated columns and
 * model pivots read it as a column of its table, `Table[Name]`.
 */
export interface CalculatedColumn {
  /** Stable identity, unique in the workbook. */
  id: string;
  /** Column name, unique among its table's columns and the measures, ignoring case. */
  name: string;
  /** The table it is a column of, workbook or stored. */
  table: WorkbookTableId;
  /** DAX formula with its leading `=`, as Excel's Power Pivot writes it. */
  formula: string;
}

/**
 * A hierarchy of a model table, as Excel's Power Pivot creates one in
 * Diagram View: some of its columns in order, outermost first. The
 * PivotTable Fields list shows it under its table, and adding it puts its
 * levels on an axis in that order.
 */
export interface ModelHierarchy {
  /** Stable identity, unique in the workbook. */
  id: string;
  /** Name, unique among its table's hierarchies and columns, ignoring case. */
  name: string;
  /** The table whose columns it orders, workbook or stored. */
  table: WorkbookTableId;
  /**
   * Its levels, outermost first: IDs of its table's columns, worksheet or
   * calculated, each once. A level whose column is gone is skipped.
   */
  levels: string[];
}

/**
 * Status of a saved measure, checked from the saved model. It is `missingTable`
 * when its home table is gone, `syntax` when the formula is not DAX syntax
 * (checked once the engine's pivot family has loaded), and
 * `unavailable` for an unknown ID. A reference that does not resolve shows its
 * error in the pivot cells that calculate the measure.
 */
export interface MeasureStatus {
  /** `ok` when the measure can be calculated; otherwise why it cannot. */
  status: "ok" | "syntax" | "missingTable" | "unavailable";
}

/**
 * Stable ID of a stored table: `excel-model:` followed by Excel's ID of the
 * model table. Unique among stored tables and workbook tables.
 */
export type StoredTableId = string;

/**
 * Type of a stored column, from Excel's model: text, a whole number, a
 * decimal, a currency amount, a date serial, or true/false.
 */
export type StoredColumnType = "text" | "whole" | "decimal" | "currency" | "date" | "boolean";

/** One column of a stored table. */
export interface StoredTableColumn {
  /** Stable ID: Excel's column name at import. A stored column is never renamed. */
  id: string;
  /** Column name, which DAX uses: `Table[Name]`. */
  name: string;
  type: StoredColumnType;
  /** Excel number-format code from the model, such as `"$#,##0.00"`; absent means General. */
  numberFormat?: string;
}

/**
 * A read-only table of Excel's data model whose rows no worksheet holds: a
 * Power Query query loaded only to the Data Model. Its rows stay in the kept
 * model part of the workbook (`workbook.xlsxSource`), as Excel stored them,
 * and are read from there when the workbook loads. Measures, calculated
 * columns, relationships, hierarchies and model pivots use it as they use a
 * workbook table; nothing edits its rows.
 */
export interface StoredTable {
  id: StoredTableId;
  /** The table's model name, which DAX uses. */
  name: string;
  /** Data rows, in the order Excel stored them. */
  rows: number;
  /** Its columns, in the model's order. */
  columns: StoredTableColumn[];
  /** Where its rows are: Excel's ID of the model table inside the kept model part. */
  source: { table: string };
}

/**
 * The values of a stored column by Excel's data identifier: `text`, where
 * identifier `k` is `text.slice(ends[k - 4] ?? 0, ends[k - 3])`; `numbers`,
 * where it is `numbers[k - 3]`; or Excel's value encoding `arithmetic`,
 * where it is `(k + base) / magnitude`.
 */
export type StoredColumnValues =
  | { readonly encoding: "text"; readonly text: string; readonly ends: Uint32Array }
  | { readonly encoding: "numbers"; readonly numbers: Float64Array }
  | { readonly encoding: "arithmetic"; readonly base: number; readonly magnitude: number };

/** One stored column's rows, as Excel stored them. */
export interface DecodedStoredColumn {
  readonly id: string;
  /**
   * Excel's data identifier of each row, in storage order: 2 is blank, and 3
   * and up name a value of `values`. Its length is the table's row count.
   */
  readonly ids: Int32Array;
  readonly values: StoredColumnValues;
}

/** A stored table's rows, read from the kept model part. */
export interface DecodedStoredTable {
  readonly id: StoredTableId;
  readonly rows: number;
  /** In the table's column order. */
  readonly columns: readonly DecodedStoredColumn[];
}

/**
 * Whether a stored table's rows are in the engine: `loading` while they are
 * read, `ok` once measures and pivots can use them, and `unavailable` when
 * they cannot be read (the kept model part is gone, no XLSX add-on reads it,
 * or it could not be read), with the reason.
 */
export type StoredTableStatus =
  | { status: "loading" }
  | { status: "ok" }
  | { status: "unavailable"; reason: string };

/** The workbook's data model. Every workbook table is a model table. */
export interface DataModel {
  /** Relationships; at most one joins a pair of tables, and they form no cycle. */
  relationships: TableRelationship[];
  /** Saved model formulas; absent means none. */
  measures?: Measure[];
  /** Calculated columns, in their tables' column order; absent means none. */
  calculatedColumns?: CalculatedColumn[];
  /**
   * The tables marked as date tables, each with its date column, as Excel's
   * Mark as Date Table: a filter on that column, such as the dates a
   * `TOTALYTD` computes, replaces every filter on its table. At most one per
   * table; absent means none. A relationship's key column of dates acts so
   * without a mark, as in Excel.
   */
  dateTables?: TableColumnRef[];
  /** Hierarchies of model tables; absent means none. */
  hierarchies?: ModelHierarchy[];
  /** Read-only tables whose rows only Excel's data model holds; absent means none. */
  storedTables?: StoredTable[];
}

/**
 * Whether the keys of a relationship resolve, checked from the current cell
 * values. Rows are data-row offsets in their table, header row excluded.
 *
 * - `ok`: every non-blank one-side key is unique; `unmatched` counts the
 *   non-blank many-side keys that match no one-side row.
 * - `missingTable`, `missingColumn`: a table or column was removed.
 * - `typeMismatch`: the key at `row` on `side` is a boolean, an error on the
 *   one side, or not the same kind (number or text) as the other keys.
 * - `duplicateKey`: two one-side rows hold equal keys (text without case).
 * - `unavailable`: the loaded engine does not check keys (the default
 *   engine), or no relationship has this ID.
 */
export type RelationshipStatus =
  | { status: "ok"; unmatched: number }
  | { status: "missingTable" }
  | { status: "missingColumn" }
  | { status: "typeMismatch"; side: "from" | "to"; row: number }
  | { status: "duplicateKey"; rows: [number, number] }
  | { status: "unavailable" };
