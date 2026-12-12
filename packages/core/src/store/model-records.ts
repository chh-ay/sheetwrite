// How the data model travels between the store and the engine: the records
// `setRelationships` takes, and the record `relationshipStatus` returns.

import type { DataModel, RelationshipStatus, TableColumnRef } from "../types/data-model.js";

/** Values in a `relationshipStatus` record: code, firstRow, secondRow, unmatched. */
const RELATIONSHIP_STATUS_STRIDE = 4;
/** Codes of `relationshipStatus`; twins of the `STATUS_*` codes in `store/relationships.rs`. */
const RELATIONSHIP_STATUS = {
  ok: 0,
  missingTable: 1,
  missingColumn: 2,
  oneSideType: 3,
  manySideType: 4,
  duplicateKey: 5,
} as const;

/**
 * The one-side table of a date column's record in `setRelationships`; twin
 * of `DATE_COLUMN` in `store/relationships.rs`.
 */
const DATE_COLUMN_RECORD = "\u0001";

/**
 * The one-side table of a calculated column's record in `setRelationships`;
 * twin of `CALCULATED_COLUMN` in `store/relationships.rs`.
 */
const CALCULATED_COLUMN_RECORD = "\u0000";

/** `columns` as one `table\u0000column` line each, to compare two lists. */
export function dateKeyLines(columns: readonly TableColumnRef[]): string {
  return columns.map((column) => `${column.table}\u0000${column.column}`).join("\n");
}

/**
 * The `setRelationships` arguments for `model` with the relationship keys
 * of dates `dateKeys`. A relationship travels as `[id, fromTable,
 * fromColumn, toTable, toColumn]`; a measure as a relationship record with
 * an empty one-side table: `[id, homeTable, formula, "", name]`; a
 * calculated column as `[id, table, formula, "\u0000", name]`; a date
 * column, of a marked date table or in `dateKeys`, as `[table, table,
 * column, "\u0001", ""]`. `inactive` holds the indices of the inactive
 * relationships.
 */
export function modelRecords(
  model: DataModel | undefined,
  dateKeys: readonly TableColumnRef[],
): { strings: string[]; inactive: Uint32Array } {
  const relationships = model?.relationships ?? [];
  const strings = relationships.flatMap((relationship) => [
    relationship.id,
    relationship.from.table,
    relationship.from.column,
    relationship.to.table,
    relationship.to.column,
  ]);
  const inactive = relationships.flatMap((relationship, index) =>
    relationship.active === false ? [index] : [],
  );
  for (const measure of model?.measures ?? []) {
    strings.push(measure.id, measure.table, measure.formula, "", measure.name);
  }
  for (const column of model?.calculatedColumns ?? []) {
    strings.push(column.id, column.table, column.formula, CALCULATED_COLUMN_RECORD, column.name);
  }
  for (const column of [...(model?.dateTables ?? []), ...dateKeys]) {
    strings.push(column.table, column.table, column.column, DATE_COLUMN_RECORD, "");
  }
  return { strings, inactive: new Uint32Array(inactive) };
}

/**
 * The status in a `relationshipStatus` record; undefined for the short
 * record the engine returns before its pivot family loads.
 */
export function relationshipStatusOf(record: Uint32Array): RelationshipStatus | undefined {
  if (record.length < RELATIONSHIP_STATUS_STRIDE) return undefined;
  const [code, first = 0, second = 0, unmatched = 0] = record;
  switch (code) {
    case RELATIONSHIP_STATUS.ok:
      return { status: "ok", unmatched };
    case RELATIONSHIP_STATUS.missingTable:
      return { status: "missingTable" };
    case RELATIONSHIP_STATUS.missingColumn:
      return { status: "missingColumn" };
    case RELATIONSHIP_STATUS.oneSideType:
      return { status: "typeMismatch", side: "to", row: first };
    case RELATIONSHIP_STATUS.manySideType:
      return { status: "typeMismatch", side: "from", row: first };
    case RELATIONSHIP_STATUS.duplicateKey:
      return { status: "duplicateKey", rows: [first, second] };
    default:
      throw new Error(`Sheetwrite: unknown relationship status code ${code}`);
  }
}
