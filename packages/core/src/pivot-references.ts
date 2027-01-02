// Reference checks for shape-valid pivots: their anchors, saved output,
// sources and field indices against the workbook they live in, a live one
// (the store) or a snapshot (the protocol). A model pivot may read a data
// model's stored table, which no sheet holds.

import {
  PIVOT_GROUP_FIELD_BASE,
  pivotDerivedFieldsExist,
  pivotGroupBaseFields,
} from "./pivot-calculations.js";
import {
  MAX_PIVOTS_PER_WORKBOOK,
  type PivotIssue,
  type PivotIssueSink,
  withoutSource,
} from "./pivot.js";
import type { SheetId } from "./types/coordinates.js";
import type { DataModel, StoredTable } from "./types/data-model.js";
import type { Sheet, SheetSnapshot } from "./types/document.js";
import type { PivotDefinition } from "./types/pivot.js";
import type { WorkbookTable } from "./types/table.js";
import type { DocumentValidationError } from "./validation-schema.js";

/** The workbook facts a pivot's references are checked against. */
export interface PivotReferenceScope {
  sheetSize(sheet: SheetId): { rows: number; cols: number } | undefined;
  /** Table data columns, or undefined when no table has this ID. */
  tableWidth(table: string): number | undefined;
  /** Columns of the data model's stored table `table`, which only a model pivot reads. */
  storedTableWidth(table: string): number | undefined;
}

function issue(
  issues: PivotIssueSink,
  path: string,
  message: string,
  code: PivotIssue["code"] = "invalid-value",
): void {
  issues.push({ path, code, message });
}

/**
 * Highest source field index any part of the definition references, or -1.
 * Grouped and calculated fields count by the source fields they read.
 */
function highest_field(pivot: PivotDefinition): number {
  const fields = [
    ...pivot.rows,
    ...pivot.columns,
    ...pivot.values.flatMap((value) => ("field" in value ? [value.field] : [])),
    ...(pivot.filters ?? []).map((filter) => filter.field),
    ...(pivot.labelFilters ?? []).map((filter) => filter.field),
    ...(pivot.valueFilters ?? []).map((filter) => filter.field),
    ...(pivot.dateFilters ?? []).map((filter) => filter.field),
    ...(pivot.fields ?? []).map((settings) => settings.field),
    ...(pivot.itemNames ?? []).map((name) => name.field),
    ...(pivot.collapsed ?? []).map((entry) => entry.field),
  ].filter((field) => field < PIVOT_GROUP_FIELD_BASE);
  return Math.max(-1, ...fields, ...pivotGroupBaseFields(pivot));
}

/**
 * Reference checks for a shape-valid pivot owned by a sheet of `ownerSize`.
 * An invalid source keeps its reference verbatim, so only a live source is
 * resolved; field indices must fit a live source's width.
 */
export function validatePivotReferences(
  pivot: PivotDefinition,
  ownerSize: { rows: number; cols: number },
  scope: PivotReferenceScope,
  path: string,
  issues: PivotIssueSink,
): void {
  if (!("model" in pivot.source) && pivot.values.some((value) => "measure" in value)) {
    issue(issues, `${path}.values`, "Measures need a model source");
  }

  // Deleting every row keeps an anchor at row 0, so an empty sheet still owns it.
  if (
    pivot.anchor.row >= Math.max(ownerSize.rows, 1) ||
    pivot.anchor.col >= Math.max(ownerSize.cols, 1)
  ) {
    issue(issues, `${path}.anchor`, "Pivot anchor lies outside its sheet", "out-of-bounds");
  }

  const saved = pivot.savedOutput;
  if (
    saved &&
    (pivot.anchor.row + saved.rows > ownerSize.rows ||
      pivot.anchor.col + saved.cols > ownerSize.cols)
  ) {
    issue(
      issues,
      `${path}.savedOutput`,
      "Pivot saved output lies outside its sheet",
      "out-of-bounds",
    );
  }

  if (pivot.source.invalid) return;

  let width: number;
  if ("range" in pivot.source) {
    const range = pivot.source.range;
    const size = scope.sheetSize(range.sheet);
    if (!size) {
      issue(
        issues,
        `${path}.source.range.sheet`,
        "Pivot source sheet does not exist",
        "missing-reference",
      );
      return;
    }

    if (range.end.row >= size.rows || range.end.col >= size.cols) {
      issue(issues, `${path}.source.range`, "Pivot source lies outside its sheet", "out-of-bounds");
      return;
    }

    width = range.end.col - range.start.col + 1;
  } else {
    const table_width = width_of_table(pivot, scope);
    if (table_width === undefined) {
      issue(
        issues,
        `${path}.source.table`,
        "Pivot source table does not exist",
        "missing-reference",
      );
      return;
    }

    width = "model" in pivot.source ? pivot.source.model.fields.length : table_width;
  }

  if (highest_field(pivot) >= width) {
    issue(issues, path, "Pivot field index lies outside its source", "out-of-bounds");
  }
  if (!pivotDerivedFieldsExist(pivot)) {
    issue(issues, path, "Pivot names a grouped or calculated field it does not define");
  }
}

/** 0 for a source that isn't a table, and nothing for a table that doesn't exist. */
function width_of_table(
  { source }: PivotDefinition,
  scope: PivotReferenceScope,
): number | undefined {
  if ("range" in source) return 0;
  if ("table" in source) return scope.tableWidth(source.table);
  return scope.tableWidth(source.model.table) ?? scope.storedTableWidth(source.model.table);
}

/** Reference scope over live workbook sheets and their data model `model`. */
export function sheetPivotScope(
  sheets: readonly Sheet[],
  model: DataModel | undefined,
): PivotReferenceScope {
  return {
    sheetSize(id) {
      const sheet = sheets.find((candidate) => candidate.id === id);
      return sheet ? { rows: sheet.rowCount, cols: sheet.columns.length } : undefined;
    },
    tableWidth(id) {
      for (const sheet of sheets) {
        const table = sheet.tables?.find((candidate) => candidate.id === id);
        if (table) return table.columns.length;
      }
      return undefined;
    },
    storedTableWidth(id) {
      return model?.storedTables?.find((table) => table.id === id)?.columns.length;
    },
  };
}

/**
 * Checks the pivots of a snapshot's `sheets`: unique IDs, the workbook
 * limit, and references. Pivot references may point at any sheet or table,
 * including ones listed later, so they are checked after every sheet and
 * table is known.
 *
 * Returns the pivots whose table is gone. They don't keep the document from
 * opening: they show that they have no source, as after deleting the table.
 */
export function validateSnapshotPivots(
  sheets: readonly SheetSnapshot[],
  tables: readonly WorkbookTable[],
  stored: readonly StoredTable[],
  errors: DocumentValidationError[],
  repairs: DocumentValidationError[],
): ReadonlySet<string> {
  const without_source = new Set<string>();
  const sheet_sizes = new Map(
    sheets.map((sheet) => [sheet.id, { rows: sheet.rowCount, cols: sheet.columns.length }]),
  );
  const table_widths = new Map(tables.map((table) => [table.id, table.columns.length]));
  const stored_widths = new Map(stored.map((table) => [table.id, table.columns.length]));
  const scope = {
    sheetSize: (id: string) => sheet_sizes.get(id),
    tableWidth: (id: string) => table_widths.get(id),
    storedTableWidth: (id: string) => stored_widths.get(id),
  };
  const ids = new Set<string>();

  for (let sheet_index = 0; sheet_index < sheets.length; sheet_index++) {
    const sheet = sheets[sheet_index];
    if (!sheet?.pivots) continue;
    const owner_size = { rows: sheet.rowCount, cols: sheet.columns.length };
    for (let index = 0; index < sheet.pivots.length; index++) {
      const pivot = sheet.pivots[index];
      if (!pivot) continue;
      const path = `sheets[${sheet_index}].pivots[${index}]`;
      if (ids.has(pivot.id)) {
        errors.push({
          path: `${path}.id`,
          code: "duplicate-id",
          message: "Pivot IDs must be unique in the workbook",
        });
      }
      ids.add(pivot.id);
      if (ids.size > MAX_PIVOTS_PER_WORKBOOK) {
        errors.push({
          path,
          code: "resource-limit",
          message: `Workbook pivot limit ${MAX_PIVOTS_PER_WORKBOOK} exceeded`,
        });
        return without_source;
      }

      const lacks_table = !pivot.source.invalid && width_of_table(pivot, scope) === undefined;
      if (lacks_table) {
        without_source.add(pivot.id);
        repairs.push({
          path: `${path}.source.table`,
          code: "missing-reference",
          message: `The table of ${pivot.name} is gone, so this PivotTable has no source now`,
        });
      }
      const checked = lacks_table ? withoutSource(pivot) : pivot;
      validatePivotReferences(checked, owner_size, scope, path, errors);
    }
  }
  return without_source;
}
