// Pure pivot-definition rules shared by the protocol, the document controller,
// the store and the history: validation, cloning, structural rebase and the
// WASM payload encoder. Nothing here touches the engine.

import { errorMessage, issueMessage, type SheetwriteErrorMessage } from "./error-text.js";
import {
  copyPivotCalculations,
  copyShowValues,
  copySort,
  encodePivotCalculations,
  isPivotAxisField,
  isPivotValueField,
  PIVOT_GROUP_FIELD_BASE,
  pivotDerivedFieldsExist,
  pivotGroupBaseFields,
  pivotGroupCount,
  validatePivotCalculations,
} from "./pivot-calculations.js";
import { isPlainRecord, ownValue, type PlainRecord } from "./plain-data.js";
import { moveIndex, remapSpan } from "./store/ranges.js";
import type { CellScalar } from "./types/cell.js";
import type { Range, SheetId } from "./types/coordinates.js";
import type { DocumentOp, Sheet } from "./types/document.js";
import type {
  PivotAggregation,
  PivotDefinition,
  PivotFilter,
  PivotLabelFilter,
  PivotLabelOp,
  PivotResultView,
  PivotSort,
  PivotSource,
  PivotStyle,
  PivotValueField,
  PivotValueFilter,
  PivotValueOp,
} from "./types/pivot.js";

/** Most pivots one workbook may hold; each one owns an engine cache. */
export const MAX_PIVOTS_PER_WORKBOOK = 1_000;
/**
 * Longest pivot ID. It is longer than the 128 that table, chart and hyperlink
 * IDs allow because pivot tables shipped with 255 in 0.6.0: a lower bound
 * would refuse documents saved since then.
 */
const MAX_PIVOT_ID_LENGTH = 255;
/** Longest pivot or value-field caption. */
const MAX_PIVOT_NAME_LENGTH = 255;
/** Most entries in one of `rows`, `columns`, `values`, `filters` or `sort`. */
const MAX_PIVOT_FIELD_ENTRIES = 256;
/** Most keep-list values across all filters of one pivot. */
export const MAX_PIVOT_FILTER_VALUES = 10_000;
/** Longest text filter value; Excel's cell text limit. */
const MAX_PIVOT_FILTER_TEXT_LENGTH = 32_767;
/** Most output cells one pivot may hold, computed or saved; the engine's bound. */
const MAX_PIVOT_OUTPUT_CELLS = 1_000_000;

const AGGREGATION_CODES: Readonly<Record<PivotAggregation, number>> = {
  SUM: 0,
  COUNT: 1,
  AVERAGE: 2,
  MIN: 3,
  MAX: 4,
  COUNTA: 5,
  DISTINCTCOUNT: 6,
};

/** Label filter operators on the wire; twin of `LABEL_*` in the engine's `pivot.rs`. */
const LABEL_OP_CODES: Readonly<Record<PivotLabelOp, number>> = {
  eq: 0,
  neq: 1,
  beginsWith: 2,
  notBeginsWith: 3,
  endsWith: 4,
  notEndsWith: 5,
  contains: 6,
  notContains: 7,
  gt: 8,
  gte: 9,
  lt: 10,
  lte: 11,
  between: 12,
  notBetween: 13,
};

/** Value filter operators on the wire; twin of `ValueRule::from_code` in the engine. */
const VALUE_OP_CODES: Readonly<Record<PivotValueOp, number>> = {
  eq: 0,
  neq: 1,
  gt: 2,
  gte: 3,
  lt: 4,
  lte: 5,
  between: 6,
  notBetween: 7,
};

/** Top 10 filters on the wire, after the comparisons. */
const TOP_CODES: Readonly<
  Record<"top" | "bottom", Readonly<Record<"items" | "percent" | "sum", number>>>
> = {
  top: { items: 8, percent: 9, sum: 10 },
  bottom: { items: 11, percent: 12, sum: 13 },
};

/** Excel's message when a value field's name is a source field's name. */
export const PIVOT_FIELD_NAME_EXISTS = errorMessage(
  "pivot-field-name-exists",
  "PivotTable field name already exists.",
);

/**
 * The index of the first value field whose custom name equals, without case,
 * one of `fieldNames` (the source field names), or -1. Excel refuses such a
 * name with {@link PIVOT_FIELD_NAME_EXISTS}.
 */
export function pivotValueNameClash(pivot: PivotDefinition, fieldNames: readonly string[]): number {
  const names = new Set(fieldNames.map((name) => name.toLowerCase()));
  return pivot.values.findIndex(
    (value) => value.name !== undefined && names.has(value.name.toLowerCase()),
  );
}

/** Path-qualified pivot problem; structurally a `DocumentValidationError`. */
export interface PivotIssue {
  path: string;
  code: "invalid-value" | "missing-reference" | "out-of-bounds" | "resource-limit";
  message: string;
  messageId?: string;
}

/** Where checks append issues; a `DocumentValidationError[]` qualifies. */
export interface PivotIssueSink {
  push(...issues: PivotIssue[]): number;
}

function is_index(value: unknown, max = Number.MAX_SAFE_INTEGER): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0 && value <= max;
}

/** Whether `value` is a cell scalar that a filter keep-list may hold. */
export function isPivotScalar(value: unknown): value is CellScalar {
  return (
    value === null ||
    typeof value === "boolean" ||
    (typeof value === "number" && Number.isFinite(value)) ||
    (typeof value === "string" && value.length <= MAX_PIVOT_FILTER_TEXT_LENGTH)
  );
}

function issue(
  issues: PivotIssueSink,
  path: string,
  message: SheetwriteErrorMessage,
  code: PivotIssue["code"] = "invalid-value",
): void {
  issues.push({ path, code, ...issueMessage(message) });
}

function bounded_array(
  record: PlainRecord,
  key: string,
  path: string,
  issues: PivotIssueSink,
  required: boolean,
): unknown[] | undefined {
  const value = ownValue(record, key);
  if (value === undefined && !required) return undefined;
  if (!Array.isArray(value)) {
    issue(
      issues,
      `${path}.${key}`,
      errorMessage("pivot-list-not-array", `${key} must be an array`),
    );
    return undefined;
  }
  if (value.length > MAX_PIVOT_FIELD_ENTRIES) {
    issue(
      issues,
      `${path}.${key}`,
      errorMessage("pivot-list-too-long", `Pivot ${key} limit ${MAX_PIVOT_FIELD_ENTRIES} exceeded`),
      "resource-limit",
    );
    return undefined;
  }
  return value;
}

function validate_field_list(
  record: PlainRecord,
  key: "rows" | "columns",
  path: string,
  issues: PivotIssueSink,
): number[] {
  const fields = bounded_array(record, key, path, issues, true) ?? [];
  const groups = pivotGroupCount(record);
  const seen = new Set<number>();
  fields.forEach((field, index) => {
    if (!isPivotAxisField(field, groups)) {
      issue(
        issues,
        `${path}.${key}[${index}]`,
        errorMessage("pivot-axis-field-invalid", "Pivot field must be a source or grouped field"),
      );
    } else if (seen.has(field)) {
      issue(
        issues,
        `${path}.${key}[${index}]`,
        errorMessage("pivot-axis-field-repeated", "Pivot field appears twice on one axis"),
      );
    } else {
      seen.add(field);
    }
  });
  return fields.filter((field): field is number => isPivotAxisField(field, groups));
}

function validate_source_shape(value: unknown, path: string, issues: PivotIssueSink): void {
  if (!isPlainRecord(value)) {
    issue(issues, path, errorMessage("pivot-source-not-object", "Pivot source must be an object"));
    return;
  }

  const flag = ownValue(value, "invalid");
  if (flag !== undefined && flag !== true) {
    issue(
      issues,
      `${path}.invalid`,
      errorMessage("pivot-source-invalid-flag", "invalid must be true when present"),
    );
  }

  const range = ownValue(value, "range");
  const table = ownValue(value, "table");
  const model = ownValue(value, "model");
  if ([range, table, model].filter((source) => source !== undefined).length !== 1) {
    issue(
      issues,
      path,
      errorMessage(
        "pivot-source-kind-ambiguous",
        "Pivot source needs exactly one of range, table or model",
      ),
    );
    return;
  }

  if (model !== undefined) {
    if (
      !isPlainRecord(model) ||
      typeof ownValue(model, "table") !== "string" ||
      !ownValue(model, "table")
    ) {
      issue(
        issues,
        `${path}.model`,
        errorMessage("pivot-model-table-missing", "model must name a base table"),
      );
      return;
    }
    const fields = ownValue(model, "fields");
    if (!Array.isArray(fields) || fields.length > MAX_PIVOT_FIELD_ENTRIES) {
      issue(
        issues,
        `${path}.model.fields`,
        errorMessage("pivot-model-fields-invalid", "model fields must be a bounded array"),
      );
      return;
    }
    for (const [index, field] of fields.entries()) {
      if (
        !isPlainRecord(field) ||
        typeof ownValue(field, "table") !== "string" ||
        !ownValue(field, "table") ||
        typeof ownValue(field, "column") !== "string" ||
        !ownValue(field, "column")
      ) {
        issue(
          issues,
          `${path}.model.fields[${index}]`,
          errorMessage("pivot-model-field-invalid", "field must name a table and column"),
        );
      }
    }
    return;
  }

  if (table !== undefined) {
    if (typeof table !== "string" || table.length === 0) {
      issue(
        issues,
        `${path}.table`,
        errorMessage("pivot-source-table-invalid", "table must be a non-empty table ID"),
      );
    }

    return;
  }

  const range_path = `${path}.range`;
  if (!isPlainRecord(range)) {
    issue(
      issues,
      range_path,
      errorMessage("pivot-source-range-not-object", "range must be an object"),
    );
    return;
  }

  const sheet = ownValue(range, "sheet");
  if (typeof sheet !== "string" || sheet.length === 0) {
    issue(
      issues,
      `${range_path}.sheet`,
      errorMessage("pivot-source-sheet-invalid", "sheet must be a non-empty string"),
    );
  }

  const corners: { row: number; col: number }[] = [];
  for (const end of ["start", "end"]) {
    const corner = ownValue(range, end);
    const row = isPlainRecord(corner) ? ownValue(corner, "row") : undefined;
    const col = isPlainRecord(corner) ? ownValue(corner, "col") : undefined;
    if (!is_index(row) || !is_index(col)) {
      issue(
        issues,
        `${range_path}.${end}`,
        errorMessage(
          "pivot-source-corner-invalid",
          `${end} must hold non-negative integer row and col`,
        ),
      );
      return;
    }

    corners.push({ row, col });
  }

  const [start, finish] = corners;
  // The first range row is the header row, so the rectangle must be canonical.
  if (start && finish && (start.row > finish.row || start.col > finish.col)) {
    issue(
      issues,
      range_path,
      errorMessage(
        "pivot-source-range-reversed",
        "Pivot source range must run from top-left to bottom-right",
      ),
    );
  }
}

function validate_value_shape(
  value: unknown,
  path: string,
  pivot: PlainRecord,
  issues: PivotIssueSink,
): void {
  if (!isPlainRecord(value)) {
    issue(
      issues,
      path,
      errorMessage("pivot-value-not-object", "Pivot value field must be an object"),
    );
    return;
  }
  const measure = ownValue(value, "measure");
  if (measure !== undefined) {
    const mixed =
      ownValue(value, "field") !== undefined ||
      ownValue(value, "aggregation") !== undefined ||
      ownValue(value, "showValuesAs") !== undefined;
    if (!is_bounded_name(measure) || mixed) {
      issue(
        issues,
        `${path}.measure`,
        errorMessage("pivot-measure-value-invalid", "Invalid measure value"),
      );
    }
  } else {
    if (!isPivotValueField(ownValue(value, "field"), pivot)) {
      issue(
        issues,
        `${path}.field`,
        errorMessage(
          "pivot-value-field-invalid",
          "field must be a source, grouped or calculated field",
        ),
      );
    }
    const aggregation = ownValue(value, "aggregation");
    if (typeof aggregation !== "string" || !Object.hasOwn(AGGREGATION_CODES, aggregation)) {
      issue(
        issues,
        `${path}.aggregation`,
        errorMessage("pivot-aggregation-unknown", "Unknown pivot aggregation"),
      );
    }
  }
  const name = ownValue(value, "name");
  if (name !== undefined && (typeof name !== "string" || name.length > MAX_PIVOT_NAME_LENGTH)) {
    issue(
      issues,
      `${path}.name`,
      errorMessage(
        "pivot-value-name-invalid",
        `name must be a string of at most ${MAX_PIVOT_NAME_LENGTH}`,
      ),
    );
  }
  // The same bound as a cell's number format.
  const number_format = ownValue(value, "numberFormat");
  if (number_format !== undefined && !is_bounded_name(number_format)) {
    issue(
      issues,
      `${path}.numberFormat`,
      errorMessage(
        "pivot-number-format-invalid",
        "numberFormat must be a format code of 1 to 255 characters",
      ),
    );
  }
}

/** A non-empty string no longer than a pivot name. */
function is_bounded_name(value: unknown): value is string {
  return typeof value === "string" && value.length > 0 && value.length <= MAX_PIVOT_NAME_LENGTH;
}

/** Each field takes at most one filter, and all filters share one value budget. */
function validate_filters_shape(pivot: PlainRecord, path: string, issues: PivotIssueSink): void {
  let filter_values = 0;
  const filtered_fields = new Set<unknown>();
  bounded_array(pivot, "filters", path, issues, false)?.forEach((entry, index) => {
    const filter_path = `${path}.filters[${index}]`;
    if (!isPlainRecord(entry)) {
      issue(
        issues,
        filter_path,
        errorMessage("pivot-filter-not-object", "Pivot filter must be an object"),
      );
      return;
    }

    const field = ownValue(entry, "field");
    if (!isPivotAxisField(field, pivotGroupCount(pivot))) {
      issue(
        issues,
        `${filter_path}.field`,
        errorMessage("pivot-filter-field-invalid", "field must be a source column index"),
      );
    } else if (filtered_fields.has(field)) {
      issue(
        issues,
        `${filter_path}.field`,
        errorMessage("pivot-filter-field-repeated", "A field may have only one filter"),
      );
    }
    filtered_fields.add(field);

    const values = ownValue(entry, "values");
    if (!Array.isArray(values)) {
      issue(
        issues,
        `${filter_path}.values`,
        errorMessage("pivot-filter-values-not-array", "values must be an array"),
      );
      return;
    }
    filter_values += values.length;
    if (filter_values > MAX_PIVOT_FILTER_VALUES) {
      issue(
        issues,
        `${filter_path}.values`,
        errorMessage(
          "pivot-filter-values-too-many",
          `Pivot filter value limit ${MAX_PIVOT_FILTER_VALUES} exceeded`,
        ),
        "resource-limit",
      );
      return;
    }
    values.forEach((filter_value, value_index) => {
      if (!isPivotScalar(filter_value)) {
        issue(
          issues,
          `${filter_path}.values[${value_index}]`,
          errorMessage("pivot-filter-value-invalid", "Filter value must be a cell scalar"),
        );
      }
    });
  });
}

/** A label filter operand: text no longer than a cell's, or a finite number. */
function is_label_operand(value: unknown): value is string | number {
  return (
    (typeof value === "string" && value.length <= MAX_PIVOT_FILTER_TEXT_LENGTH) ||
    (typeof value === "number" && Number.isFinite(value))
  );
}

/** Each field takes at most one label filter and one value filter. */
function validate_condition_filters_shape(
  pivot: PlainRecord,
  path: string,
  issues: PivotIssueSink,
): void {
  const labelled = new Set<unknown>();
  bounded_array(pivot, "labelFilters", path, issues, false)?.forEach((entry, index) => {
    const filter_path = `${path}.labelFilters[${index}]`;
    if (!isPlainRecord(entry)) {
      issue(
        issues,
        filter_path,
        errorMessage("pivot-label-filter-not-object", "Label filter must be an object"),
      );
      return;
    }
    const field = ownValue(entry, "field");
    if (!isPivotAxisField(field, pivotGroupCount(pivot)) || labelled.has(field)) {
      issue(
        issues,
        `${filter_path}.field`,
        errorMessage(
          "pivot-label-filter-field-invalid",
          "field must be a source column without a label filter",
        ),
      );
    }
    labelled.add(field);
    const op = ownValue(entry, "op");
    if (typeof op !== "string" || !Object.hasOwn(LABEL_OP_CODES, op)) {
      issue(
        issues,
        `${filter_path}.op`,
        errorMessage("pivot-label-filter-operator-unknown", "Unknown label filter operator"),
      );
    }
    if (!is_label_operand(ownValue(entry, "value"))) {
      issue(
        issues,
        `${filter_path}.value`,
        errorMessage("pivot-label-filter-value-invalid", "value must be text or a finite number"),
      );
    }
    const to = ownValue(entry, "to");
    if (op === "between" || op === "notBetween" ? !is_label_operand(to) : to !== undefined) {
      issue(
        issues,
        `${filter_path}.to`,
        errorMessage("pivot-filter-to-invalid", "to must end a between filter, and only it"),
      );
    }
  });

  const valued = new Set<unknown>();
  bounded_array(pivot, "valueFilters", path, issues, false)?.forEach((entry, index) => {
    const filter_path = `${path}.valueFilters[${index}]`;
    if (!isPlainRecord(entry)) {
      issue(
        issues,
        filter_path,
        errorMessage("pivot-value-filter-not-object", "Value filter must be an object"),
      );
      return;
    }
    const field = ownValue(entry, "field");
    if (!isPivotAxisField(field, pivotGroupCount(pivot)) || valued.has(field)) {
      issue(
        issues,
        `${filter_path}.field`,
        errorMessage(
          "pivot-value-filter-field-invalid",
          "field must be a source column without a value filter",
        ),
      );
    }
    valued.add(field);
    if (!is_index(ownValue(entry, "valueField"), MAX_PIVOT_FIELD_ENTRIES)) {
      issue(
        issues,
        `${filter_path}.valueField`,
        errorMessage(
          "pivot-value-filter-value-field-invalid",
          "valueField must be a value field index",
        ),
      );
    }
    const finite = (key: string): boolean => Number.isFinite(ownValue(entry, key));
    const top = ownValue(entry, "top");
    if (top !== undefined) {
      const by = ownValue(entry, "by");
      if (
        (top !== "top" && top !== "bottom") ||
        (by !== "items" && by !== "percent" && by !== "sum")
      ) {
        issue(
          issues,
          filter_path,
          errorMessage(
            "pivot-top-filter-invalid",
            "A Top 10 filter needs top or bottom and items, percent or sum",
          ),
        );
      }
      if (!finite("count") || (ownValue(entry, "count") as number) < 0) {
        issue(
          issues,
          `${filter_path}.count`,
          errorMessage("pivot-top-filter-count-invalid", "count must be a non-negative number"),
        );
      }
      return;
    }
    const op = ownValue(entry, "op");
    if (typeof op !== "string" || !Object.hasOwn(VALUE_OP_CODES, op)) {
      issue(
        issues,
        `${filter_path}.op`,
        errorMessage("pivot-value-filter-operator-unknown", "Unknown value filter operator"),
      );
    }
    if (!finite("value")) {
      issue(
        issues,
        `${filter_path}.value`,
        errorMessage("pivot-value-filter-value-invalid", "value must be a finite number"),
      );
    }
    const range = op === "between" || op === "notBetween";
    if (range ? !finite("to") : ownValue(entry, "to") !== undefined) {
      issue(
        issues,
        `${filter_path}.to`,
        errorMessage("pivot-filter-to-invalid", "to must end a between filter, and only it"),
      );
    }
  });
}

/** A sort key must name a field that groups its axis. */
function validate_sort_shape(
  pivot: PlainRecord,
  path: string,
  grouped: { rows: readonly unknown[]; columns: readonly unknown[] },
  issues: PivotIssueSink,
): void {
  bounded_array(pivot, "sort", path, issues, false)?.forEach((entry, index) => {
    const sort_path = `${path}.sort[${index}]`;
    if (!isPlainRecord(entry)) {
      issue(
        issues,
        sort_path,
        errorMessage("pivot-sort-not-object", "Pivot sort must be an object"),
      );
      return;
    }

    const axis = ownValue(entry, "axis");
    const field = ownValue(entry, "field");
    if (axis !== "rows" && axis !== "columns") {
      issue(
        issues,
        `${sort_path}.axis`,
        errorMessage("pivot-sort-axis-invalid", "axis must be rows or columns"),
      );
    } else if (!is_index(field) || !grouped[axis].includes(field)) {
      issue(
        issues,
        `${sort_path}.field`,
        errorMessage("pivot-sort-field-invalid", "A sort field must group the sorted axis"),
      );
    }
    if (typeof ownValue(entry, "descending") !== "boolean") {
      issue(
        issues,
        `${sort_path}.descending`,
        errorMessage("pivot-sort-descending-invalid", "descending must be a boolean"),
      );
    }
  });
}

/** Shape and resource checks for one untrusted pivot definition. */
export function validatePivotShape(value: unknown, path: string, issues: PivotIssueSink): void {
  if (!isPlainRecord(value)) {
    issue(issues, path, errorMessage("pivot-not-object", "Pivot definition must be an object"));
    return;
  }

  const id = ownValue(value, "id");
  if (typeof id !== "string" || id.length === 0 || id.length > MAX_PIVOT_ID_LENGTH) {
    issue(
      issues,
      `${path}.id`,
      errorMessage(
        "pivot-id-invalid",
        `id must be a non-empty string of at most ${MAX_PIVOT_ID_LENGTH}`,
      ),
    );
  }
  const name = ownValue(value, "name");
  if (typeof name !== "string" || name.length > MAX_PIVOT_NAME_LENGTH) {
    issue(
      issues,
      `${path}.name`,
      errorMessage(
        "pivot-name-invalid",
        `name must be a string of at most ${MAX_PIVOT_NAME_LENGTH}`,
      ),
    );
  }

  validate_source_shape(ownValue(value, "source"), `${path}.source`, issues);

  const anchor = ownValue(value, "anchor");
  if (
    !isPlainRecord(anchor) ||
    !is_index(ownValue(anchor, "row")) ||
    !is_index(ownValue(anchor, "col"))
  ) {
    issue(
      issues,
      `${path}.anchor`,
      errorMessage("pivot-anchor-invalid", "anchor must hold non-negative integer row and col"),
    );
  }

  const rows = validate_field_list(value, "rows", path, issues);
  const columns = validate_field_list(value, "columns", path, issues);
  const row_fields = new Set(rows);
  columns.forEach((field, index) => {
    if (row_fields.has(field)) {
      issue(
        issues,
        `${path}.columns[${index}]`,
        errorMessage("pivot-field-on-both-axes", "A field may group rows or columns, not both"),
      );
    }
  });

  bounded_array(value, "values", path, issues, true)?.forEach((entry, index) => {
    validate_value_shape(entry, `${path}.values[${index}]`, value, issues);
  });

  validate_filters_shape(value, path, issues);
  validate_condition_filters_shape(value, path, issues);
  validate_sort_shape(value, path, { rows, columns }, issues);
  validatePivotCalculations(value, path, (problem_path, message, limit) =>
    issue(issues, problem_path, message, limit ? "resource-limit" : "invalid-value"),
  );

  for (const key of [
    "rowTotals",
    "columnTotals",
    "subtotals",
    "autofitColumns",
    "preserveFormatting",
    "enableShowDetails",
  ]) {
    const flag = ownValue(value, key);
    if (flag !== undefined && typeof flag !== "boolean") {
      issue(
        issues,
        `${path}.${key}`,
        errorMessage("pivot-flag-not-boolean", `${key} must be a boolean`),
      );
    }
  }
  const layout = ownValue(value, "layout");
  if (layout !== undefined && layout !== "compact" && layout !== "tabular") {
    issue(
      issues,
      `${path}.layout`,
      errorMessage("pivot-layout-invalid", "layout must be compact or tabular"),
    );
  }
  const style = ownValue(value, "style");
  if (style !== undefined) validate_style_shape(style, `${path}.style`, issues);
  const saved_output = ownValue(value, "savedOutput");
  if (saved_output !== undefined)
    validate_saved_output(saved_output, `${path}.savedOutput`, issues);
}

/** Excel's PivotTable Style Options, in the order the Design tab lists them. */
const PIVOT_STYLE_OPTIONS = ["rowHeaders", "columnHeaders", "bandedRows", "bandedColumns"] as const;

function validate_style_shape(value: unknown, path: string, issues: PivotIssueSink): void {
  if (!isPlainRecord(value)) {
    issue(issues, path, errorMessage("pivot-style-not-object", "style must be an object"));
    return;
  }
  const name = ownValue(value, "name");
  if (
    name !== undefined &&
    (typeof name !== "string" || name.length === 0 || name.length > MAX_PIVOT_NAME_LENGTH)
  ) {
    issue(
      issues,
      `${path}.name`,
      errorMessage(
        "pivot-style-name-invalid",
        `name must be a non-empty string of at most ${MAX_PIVOT_NAME_LENGTH}`,
      ),
    );
  }
  for (const key of PIVOT_STYLE_OPTIONS) {
    const flag = ownValue(value, key);
    if (flag !== undefined && typeof flag !== "boolean") {
      issue(
        issues,
        `${path}.${key}`,
        errorMessage("pivot-flag-not-boolean", `${key} must be a boolean`),
      );
    }
  }
}

/**
 * `validatePivotShape` as a type guard: whether it found no issue, which
 * proves `value` has the pivot definition schema.
 */
export function isPivotShape(
  value: unknown,
  path: string,
  issues: PivotIssue[],
): value is PivotDefinition {
  const found = issues.length;
  validatePivotShape(value, path, issues);
  return issues.length === found;
}

function validate_saved_output(value: unknown, path: string, issues: PivotIssueSink): void {
  if (!isPlainRecord(value)) {
    issue(
      issues,
      path,
      errorMessage("pivot-saved-output-not-object", "savedOutput must be an object"),
    );
    return;
  }
  const rows = ownValue(value, "rows");
  const cols = ownValue(value, "cols");
  if (!is_index(rows) || !is_index(cols) || rows === 0 || cols === 0) {
    issue(
      issues,
      path,
      errorMessage(
        "pivot-saved-output-size-invalid",
        "savedOutput must hold positive integer rows and cols",
      ),
    );
    return;
  }
  if (rows * cols > MAX_PIVOT_OUTPUT_CELLS) {
    issue(
      issues,
      path,
      errorMessage(
        "pivot-saved-output-too-large",
        `Pivot saved output limit ${MAX_PIVOT_OUTPUT_CELLS} cells exceeded`,
      ),
      "resource-limit",
    );
    return;
  }
  const cells = ownValue(value, "cells");
  if (!Array.isArray(cells) || cells.length !== rows * cols) {
    issue(
      issues,
      `${path}.cells`,
      errorMessage(
        "pivot-saved-output-cells-invalid",
        "cells must be an array of rows * cols values",
      ),
    );
    return;
  }
  const invalid_cell = cells.findIndex((cell) => !isPivotScalar(cell));
  if (invalid_cell >= 0) {
    issue(
      issues,
      `${path}.cells[${invalid_cell}]`,
      errorMessage("pivot-saved-output-cell-invalid", "Saved output cell must be a cell scalar"),
    );
  }
}

/** The workbook facts a pivot's references are checked against. */
export interface PivotReferenceScope {
  sheetSize(sheet: SheetId): { rows: number; cols: number } | undefined;
  /** Table data columns, or undefined when no table has this ID. */
  tableWidth(table: string): number | undefined;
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
    issue(
      issues,
      `${path}.values`,
      errorMessage("pivot-measures-need-model", "Measures need a model source"),
    );
  }

  // Deleting every row keeps an anchor at row 0, so an empty sheet still owns it.
  if (
    pivot.anchor.row >= Math.max(ownerSize.rows, 1) ||
    pivot.anchor.col >= Math.max(ownerSize.cols, 1)
  ) {
    issue(
      issues,
      `${path}.anchor`,
      errorMessage("pivot-anchor-outside-sheet", "Pivot anchor lies outside its sheet"),
      "out-of-bounds",
    );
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
      errorMessage("pivot-saved-output-outside-sheet", "Pivot saved output lies outside its sheet"),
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
        errorMessage("pivot-source-sheet-missing", "Pivot source sheet does not exist"),
        "missing-reference",
      );
      return;
    }

    if (range.end.row >= size.rows || range.end.col >= size.cols) {
      issue(
        issues,
        `${path}.source.range`,
        errorMessage("pivot-source-outside-sheet", "Pivot source lies outside its sheet"),
        "out-of-bounds",
      );
      return;
    }

    width = range.end.col - range.start.col + 1;
  } else {
    const table_width = scope.tableWidth(
      "model" in pivot.source ? pivot.source.model.table : pivot.source.table,
    );
    if (table_width === undefined) {
      issue(
        issues,
        `${path}.source.table`,
        errorMessage("pivot-source-table-missing", "Pivot source table does not exist"),
        "missing-reference",
      );
      return;
    }

    width = "model" in pivot.source ? pivot.source.model.fields.length : table_width;
  }

  if (highest_field(pivot) >= width) {
    issue(
      issues,
      path,
      errorMessage("pivot-field-outside-source", "Pivot field index lies outside its source"),
      "out-of-bounds",
    );
  }
  if (!pivotDerivedFieldsExist(pivot)) {
    issue(
      issues,
      path,
      errorMessage(
        "pivot-derived-field-undefined",
        "Pivot names a grouped or calculated field it does not define",
      ),
    );
  }
}

/** Reference scope over live workbook sheets. */
export function sheetPivotScope(sheets: readonly Sheet[]): PivotReferenceScope {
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
  };
}

function clone_source(source: PivotSource): PivotSource {
  const clone: PivotSource =
    "range" in source
      ? {
          range: {
            sheet: source.range.sheet,
            start: { row: source.range.start.row, col: source.range.start.col },
            end: { row: source.range.end.row, col: source.range.end.col },
          },
        }
      : "model" in source
        ? {
            model: {
              table: source.model.table,
              fields: source.model.fields.map((field) => ({ ...field })),
            },
          }
        : { table: source.table };
  if (source.invalid) clone.invalid = true;
  return clone;
}

/** Deep copy holding only the defined fields of a shape-valid definition. */
export function clonePivot(pivot: PivotDefinition): PivotDefinition {
  const clone: PivotDefinition = {
    id: pivot.id,
    name: pivot.name,
    source: clone_source(pivot.source),
    anchor: { row: pivot.anchor.row, col: pivot.anchor.col },
    rows: pivot.rows.slice(),
    columns: pivot.columns.slice(),
    values: pivot.values.map((value) => {
      const copy: PivotValueField =
        "measure" in value
          ? { measure: value.measure }
          : { field: value.field, aggregation: value.aggregation };
      if (value.name !== undefined) copy.name = value.name;
      if (value.numberFormat !== undefined) copy.numberFormat = value.numberFormat;
      if ("field" in value && "field" in copy && value.showValuesAs) {
        copy.showValuesAs = copyShowValues(value.showValuesAs);
      }
      return copy;
    }),
  };
  if (pivot.filters) {
    clone.filters = pivot.filters.map((filter) => ({
      field: filter.field,
      values: filter.values.slice(),
    }));
  }
  if (pivot.labelFilters) clone.labelFilters = pivot.labelFilters.map((filter) => ({ ...filter }));
  if (pivot.valueFilters) clone.valueFilters = pivot.valueFilters.map((filter) => ({ ...filter }));
  if (pivot.sort) clone.sort = pivot.sort.map(copySort);
  copyPivotCalculations(pivot, clone);
  if (pivot.style) {
    const style: PivotStyle = {};
    if (pivot.style.name !== undefined) style.name = pivot.style.name;
    for (const key of PIVOT_STYLE_OPTIONS) {
      const flag = pivot.style[key];
      if (flag !== undefined) style[key] = flag;
    }
    clone.style = style;
  }
  if (pivot.rowTotals !== undefined) clone.rowTotals = pivot.rowTotals;
  if (pivot.columnTotals !== undefined) clone.columnTotals = pivot.columnTotals;
  if (pivot.subtotals !== undefined) clone.subtotals = pivot.subtotals;
  if (pivot.layout !== undefined) clone.layout = pivot.layout;
  if (pivot.autofitColumns !== undefined) clone.autofitColumns = pivot.autofitColumns;
  if (pivot.preserveFormatting !== undefined) clone.preserveFormatting = pivot.preserveFormatting;
  if (pivot.enableShowDetails !== undefined) clone.enableShowDetails = pivot.enableShowDetails;
  if (pivot.savedOutput) {
    const { rows, cols, cells } = pivot.savedOutput;
    clone.savedOutput = { rows, cols, cells: cells.slice() };
  }
  return clone;
}

/** A copy of `pivot` without its saved output. */
export function withoutSavedOutput(pivot: PivotDefinition): PivotDefinition {
  const copy = { ...pivot };
  delete copy.savedOutput;
  return copy;
}

/** One row or column edit, in the coordinates before the edit. */
export interface PivotAxisEdit {
  readonly sheet: SheetId;
  readonly axis: "row" | "col";
  /** New index of an old row or column; null when the edit deletes it. */
  readonly remap: (index: number) => number | null;
  /** Where an anchor moves when the edit deletes its row or column. */
  readonly anchorFallback: number;
  /**
   * The new span of `[start, end]` after a move. Only moves set it: a move is
   * not monotone, so the lowest and highest new index can come from inside
   * the span, not from its ends.
   */
  readonly span?: (start: number, end: number) => [number, number];
}

/** Everything one document operation changes about pivot references. */
export interface PivotEditPlan {
  readonly axisEdit?: PivotAxisEdit;
  readonly removedSheet?: SheetId;
  readonly removedTables: ReadonlySet<string>;
  /** Column spans, before a column edit, of the tables on the edited sheet. */
  readonly tableColumns: ReadonlyMap<string, { start: number; end: number }>;
}

/** A pivot whose definition an operation rewrites. */
export interface PivotRewrite {
  readonly owner: SheetId;
  readonly before: PivotDefinition;
  readonly after: PivotDefinition;
}

const NO_TABLES: ReadonlySet<string> = new Set();
const NO_TABLE_COLUMNS: ReadonlyMap<string, { start: number; end: number }> = new Map();

function has_pivots(sheets: readonly Sheet[]): boolean {
  return sheets.some((sheet) => (sheet.pivots?.length ?? 0) > 0);
}

function axis_plan(
  sheet: Sheet,
  axis: "row" | "col",
  remap: (index: number) => number | null,
  anchor_fallback: number,
  span?: PivotAxisEdit["span"],
): PivotEditPlan {
  const removed_tables = new Set<string>();
  const table_columns = new Map<string, { start: number; end: number }>();
  for (const table of sheet.tables ?? []) {
    const start = axis === "row" ? table.range.start.row : table.range.start.col;
    const end = axis === "row" ? table.range.end.row : table.range.end.col;
    if (!(span ? span(start, end) : remapSpan(start, end, remap))) removed_tables.add(table.id);
    if (axis === "col") {
      table_columns.set(table.id, { start: Math.min(start, end), end: Math.max(start, end) });
    }
  }
  return {
    axisEdit: { sheet: sheet.id, axis, remap, anchorFallback: anchor_fallback, span },
    removedTables: removed_tables,
    tableColumns: table_columns,
  };
}

/** A move has three monotone segments; inspect their ends, not every source row. */
function moved_span(from: number, count: number, to: number): NonNullable<PivotAxisEdit["span"]> {
  const cuts = [from, from + count, to < from ? to : to + count];
  return (start, end) => {
    let low = Math.min(moveIndex(start, from, count, to), moveIndex(end, from, count, to));
    let high = Math.max(moveIndex(start, from, count, to), moveIndex(end, from, count, to));
    for (const cut of cuts) {
      for (let index = cut - 1; index <= cut; index++) {
        if (index < start || index > end) continue;
        const mapped = moveIndex(index, from, count, to);
        low = Math.min(low, mapped);
        high = Math.max(high, mapped);
      }
    }
    return [low, high];
  };
}

/**
 * The pivot changes `operation` makes, computed from the workbook before it
 * runs. Null when no pivot exists or the operation cannot move a reference.
 * The store applies the result and the undo inverse restores from it, so both
 * use this one rule.
 */
export function planPivotEdit(
  operation: DocumentOp,
  sheets: readonly Sheet[],
): PivotEditPlan | null {
  // The kind check comes first, so cell edits never scan the sheets.
  switch (operation.op) {
    case "removeSheet":
    case "removeTable":
    case "addRows":
    case "removeRows":
    case "moveRows":
    case "addColumns":
    case "removeColumns":
    case "moveColumns":
      if (!has_pivots(sheets)) return null;
      break;

    default:
      return null;
  }

  if (operation.op === "removeSheet") {
    return {
      removedSheet: operation.sheet,
      removedTables: new Set(
        sheets.find((sheet) => sheet.id === operation.sheet)?.tables?.map((table) => table.id) ??
          [],
      ),
      tableColumns: NO_TABLE_COLUMNS,
    };
  }

  if (operation.op === "removeTable") {
    return { removedTables: new Set([operation.tableId]), tableColumns: NO_TABLE_COLUMNS };
  }

  const sheet = sheets.find((candidate) => candidate.id === operation.sheet);
  if (!sheet) return null;
  switch (operation.op) {
    case "addRows":
      return axis_plan(
        sheet,
        "row",
        (row) => (row >= operation.at ? row + operation.count : row),
        0,
      );

    case "removeRows": {
      const { at, count } = operation;
      return axis_plan(
        sheet,
        "row",
        (row) => (row < at ? row : row < at + count ? null : row - count),
        Math.max(0, Math.min(at, sheet.rowCount - count - 1)),
      );
    }

    case "moveRows":
      return axis_plan(
        sheet,
        "row",
        (row) => moveIndex(row, operation.from, operation.count, operation.to),
        0,
        moved_span(operation.from, operation.count, operation.to),
      );

    case "addColumns": {
      const count = operation.columns.length;
      return axis_plan(sheet, "col", (col) => (col >= operation.at ? col + count : col), 0);
    }

    case "removeColumns": {
      const { at, count } = operation;
      return axis_plan(
        sheet,
        "col",
        (col) => (col < at ? col : col < at + count ? null : col - count),
        Math.max(0, Math.min(at, sheet.columns.length - count - 1)),
      );
    }

    default:
      return axis_plan(
        sheet,
        "col",
        (col) => moveIndex(col, operation.from, operation.count, operation.to),
        0,
        moved_span(operation.from, operation.count, operation.to),
      );
  }
}

/** Plan for a history or rebase edit that knows only the edited index span. */
export function pivotAxisPlan(edit: PivotAxisEdit): PivotEditPlan {
  return { axisEdit: edit, removedTables: NO_TABLES, tableColumns: NO_TABLE_COLUMNS };
}

function remap_fields(
  pivot: PivotDefinition,
  map_field: (field: number) => number | null,
): PivotDefinition {
  // A grouped field goes with its source field and the later ones move up;
  // calculated fields, past every group, keep their numbers.
  const groups = pivot.groups ?? [];
  const group_index: (number | null)[] = [];
  let kept_groups = 0;
  for (const group of groups) {
    group_index.push(map_field(group.field) === null ? null : kept_groups++);
  }
  const map_any = (field: number): number | null => {
    if (field < PIVOT_GROUP_FIELD_BASE) return map_field(field);
    const index = field - PIVOT_GROUP_FIELD_BASE;
    if (index >= groups.length) return field;
    const kept = group_index[index] ?? null;
    return kept === null ? null : PIVOT_GROUP_FIELD_BASE + kept;
  };
  const changed =
    pivot.rows.some((field) => map_any(field) !== field) ||
    pivot.columns.some((field) => map_any(field) !== field) ||
    pivot.values.some((value) => "field" in value && map_any(value.field) !== value.field) ||
    (pivot.filters?.some((filter) => map_any(filter.field) !== filter.field) ?? false) ||
    (pivot.labelFilters?.some((filter) => map_any(filter.field) !== filter.field) ?? false) ||
    (pivot.valueFilters?.some((filter) => map_any(filter.field) !== filter.field) ?? false) ||
    groups.some((group) => map_field(group.field) !== group.field);
  if (!changed) return pivot;

  // A deleted source column leaves the pivot, as Excel drops a deleted field.
  const map_list = (fields: readonly number[]): number[] =>
    fields.map(map_any).filter((field): field is number => field !== null);
  // Value filters and value sorts name a value field by its index, which a
  // dropped value shifts.
  const value_index: (number | null)[] = [];
  let kept_values = 0;
  const next: PivotDefinition = {
    ...pivot,
    rows: map_list(pivot.rows),
    columns: map_list(pivot.columns),
    values: pivot.values.flatMap((value): PivotValueField[] => {
      const field = "measure" in value ? null : map_any(value.field);
      const kept = "measure" in value || field !== null;
      value_index.push(kept ? kept_values++ : null);
      if ("measure" in value) return [value];
      if (field === null) return [];
      const copy = { ...value, field };
      // A calculation whose base field is gone shows the values as they are.
      const base = value.showValuesAs?.baseField;
      const base_field = base === undefined ? undefined : map_any(base);
      if (value.showValuesAs && base !== undefined) {
        if (base_field === null || base_field === undefined) delete copy.showValuesAs;
        else copy.showValuesAs = { ...value.showValuesAs, baseField: base_field };
      }
      return [copy];
    }),
  };
  if (pivot.groups) {
    next.groups = groups.flatMap((group) => {
      const field = map_field(group.field);
      return field === null ? [] : [{ ...group, field }];
    });
  }
  if (pivot.filters) {
    next.filters = pivot.filters.flatMap((filter): PivotFilter[] => {
      const field = map_any(filter.field);
      return field === null ? [] : [{ ...filter, field }];
    });
  }
  if (pivot.labelFilters) {
    next.labelFilters = pivot.labelFilters.flatMap((filter): PivotLabelFilter[] => {
      const field = map_any(filter.field);
      return field === null ? [] : [{ ...filter, field }];
    });
  }
  if (pivot.valueFilters) {
    next.valueFilters = pivot.valueFilters.flatMap((filter): PivotValueFilter[] => {
      const field = map_any(filter.field);
      const value_field = value_index[filter.valueField] ?? null;
      return field === null || value_field === null
        ? []
        : [{ ...filter, field, valueField: value_field }];
    });
  }
  if (pivot.sort) {
    next.sort = pivot.sort.flatMap((sort): PivotSort[] => {
      const field = map_any(sort.field);
      if (field === null) return [];
      if (!sort.byValue) return [{ ...sort, field }];
      const value = value_index[sort.byValue.value] ?? null;
      return value === null ? [] : [{ ...sort, field, byValue: { ...sort.byValue, value } }];
    });
  }
  return next;
}

function invalidated(source: PivotSource): PivotSource {
  return { ...source, invalid: true };
}

/**
 * Whether `edit` keeps the `count` indices from `start` together: in order,
 * without a gap or a deletion. Saved output survives only such an edit.
 */
function keeps_span_intact(edit: PivotAxisEdit, start: number, count: number): boolean {
  const first = edit.remap(start);
  if (first === null) return false;
  // Inserts and deletes are monotone, so the ends prove the whole span.
  if (!edit.span) return edit.remap(start + count - 1) === first + count - 1;

  // A move is not monotone: a block moved inside the span keeps its ends.
  for (let offset = 1; offset < count; offset++) {
    if (edit.remap(start + offset) !== first + offset) return false;
  }
  return true;
}

/**
 * The anchor of a pivot on the edited sheet after `edit`, and whether its
 * saved output survives the edit.
 */
function move_anchor(
  pivot: PivotDefinition,
  edit: PivotAxisEdit,
): { anchor: PivotDefinition["anchor"]; keepsSavedOutput: boolean } {
  const old = edit.axis === "row" ? pivot.anchor.row : pivot.anchor.col;
  const remapped = edit.remap(old);
  const moved = remapped ?? edit.anchorFallback;
  // A deleted anchor needs an exact inverse even if clamping keeps its index.
  const anchor =
    moved === old && remapped !== null
      ? pivot.anchor
      : edit.axis === "row"
        ? { ...pivot.anchor, row: moved }
        : { ...pivot.anchor, col: moved };

  const saved = pivot.savedOutput;
  const keeps_saved_output =
    !saved || keeps_span_intact(edit, old, edit.axis === "row" ? saved.rows : saved.cols);
  return { anchor, keepsSavedOutput: keeps_saved_output };
}

/**
 * A live source after `edit`, and the source-column remap a column edit
 * implies for its fields; null when the field indices stay put.
 */
function move_source(
  source: PivotSource,
  edit: PivotAxisEdit,
  table_columns: PivotEditPlan["tableColumns"],
): { source: PivotSource; mapField: ((field: number) => number | null) | null } {
  if (!source.invalid && "range" in source && source.range.sheet === edit.sheet) {
    const range = source.range;
    const start = edit.axis === "row" ? range.start.row : range.start.col;
    const end = edit.axis === "row" ? range.end.row : range.end.col;
    const span = edit.span ? edit.span(start, end) : remapSpan(start, end, edit.remap);
    if (!span) return { source: invalidated(source), mapField: null };

    const [new_start, new_end] = span;
    const moved =
      new_start === start && new_end === end
        ? source
        : {
            ...source,
            range:
              edit.axis === "row"
                ? {
                    ...range,
                    start: { ...range.start, row: new_start },
                    end: { ...range.end, row: new_end },
                  }
                : {
                    ...range,
                    start: { ...range.start, col: new_start },
                    end: { ...range.end, col: new_end },
                  },
          };
    const map_field =
      edit.axis === "col"
        ? (field: number) => {
            const mapped = edit.remap(start + field);
            return mapped === null ? null : mapped - new_start;
          }
        : null;
    return { source: moved, mapField: map_field };
  }

  if (!source.invalid && "table" in source && edit.axis === "col") {
    const columns = table_columns.get(source.table);
    const span = columns
      ? edit.span
        ? edit.span(columns.start, columns.end)
        : remapSpan(columns.start, columns.end, edit.remap)
      : null;
    if (columns && span) {
      const new_start = span[0];
      const map_field = (field: number) => {
        const mapped = edit.remap(columns.start + field);
        return mapped === null ? null : mapped - new_start;
      };
      return { source, mapField: map_field };
    }
  }
  return { source, mapField: null };
}

/**
 * Rewrite one pivot owned by `owner` for `plan`. Returns the same object when
 * nothing changes. A source that disappears keeps its reference and becomes
 * invalid; an anchor whose row or column is deleted moves to the fallback.
 */
export function rebasePivot(
  pivot: PivotDefinition,
  owner: SheetId,
  plan: PivotEditPlan,
): PivotDefinition {
  const edit = plan.axisEdit;
  const { anchor, keepsSavedOutput: keeps_saved_output } =
    edit && owner === edit.sheet
      ? move_anchor(pivot, edit)
      : { anchor: pivot.anchor, keepsSavedOutput: true };
  const { source: moved_source, mapField: map_field } = edit
    ? move_source(pivot.source, edit, plan.tableColumns)
    : { source: pivot.source, mapField: null };

  let source = moved_source;
  if (
    !source.invalid &&
    (("range" in source && source.range.sheet === plan.removedSheet) ||
      ("table" in source && plan.removedTables.has(source.table)) ||
      ("model" in source && plan.removedTables.has(source.model.table)))
  ) {
    source = invalidated(source);
  }

  let moved =
    anchor === pivot.anchor && source === pivot.source ? pivot : { ...pivot, anchor, source };
  // The saved values no longer match an output rectangle the edit cut.
  if (!keeps_saved_output) moved = withoutSavedOutput(moved);
  return map_field && !source.invalid ? remap_fields(moved, map_field) : moved;
}

/** Every pivot `plan` rewrites, in sheet order. */
export function pivotRewrites(sheets: readonly Sheet[], plan: PivotEditPlan): PivotRewrite[] {
  const rewrites: PivotRewrite[] = [];
  for (const sheet of sheets) {
    if (sheet.id === plan.removedSheet) continue;
    for (const pivot of sheet.pivots ?? []) {
      const after = rebasePivot(pivot, sheet.id, plan);
      if (after !== pivot) rewrites.push({ owner: sheet.id, before: pivot, after });
    }
  }
  return rewrites;
}

/** Store each rewrite's `after` definition in place of its pivot. */
export function applyPivotRewrites(
  sheets: readonly Sheet[],
  rewrites: readonly PivotRewrite[],
): void {
  for (const rewrite of rewrites) {
    const sheet = sheets.find((candidate) => candidate.id === rewrite.owner);
    if (!sheet?.pivots) continue;
    sheet.pivots = sheet.pivots.map((pivot) =>
      pivot.id === rewrite.before.id ? rewrite.after : pivot,
    );
  }
}

export function pivotOwner(sheets: readonly Sheet[], id: string): Sheet | undefined {
  return sheets.find((sheet) => sheet.pivots?.some((pivot) => pivot.id === id));
}

/** Clones of the pivots on `sheet`, or on every sheet in sheet order. */
export function clonePivots(sheets: readonly Sheet[], sheet?: SheetId): PivotDefinition[] {
  const pivots: PivotDefinition[] = [];
  for (const candidate of sheets) {
    if (sheet !== undefined && candidate.id !== sheet) continue;
    for (const pivot of candidate.pivots ?? []) pivots.push(clonePivot(pivot));
  }
  return pivots;
}

/**
 * Result view of a pivot whose engine computes no pivots (the default engine,
 * or a custom store): its saved output, or `unavailable` without one.
 */
export function uncomputedPivotResult(sheet: SheetId, pivot: PivotDefinition): PivotResultView {
  const saved = pivot.savedOutput;
  return {
    status: saved ? "saved" : "unavailable",
    anchor: { sheet, row: pivot.anchor.row, col: pivot.anchor.col },
    rows: saved?.rows ?? 0,
    cols: saved?.cols ?? 0,
    headerRows: 0,
    labelCols: 0,
    cells: saved ? saved.cells.slice() : [],
  };
}

/** The rectangle `pivot.savedOutput` covers on `sheet`, or null without saved output. */
export function savedOutputRange(sheet: SheetId, pivot: PivotDefinition): Range | null {
  const saved = pivot.savedOutput;
  if (!saved) return null;
  return {
    sheet,
    start: { row: pivot.anchor.row, col: pivot.anchor.col },
    end: { row: pivot.anchor.row + saved.rows - 1, col: pivot.anchor.col + saved.cols - 1 },
  };
}

/** Source kinds in the engine payload. */
const SOURCE_RANGE = 0;
const SOURCE_TABLE = 1;
const SOURCE_INVALID = 2;
const SOURCE_MODEL = 3;
/** Marks an absent string, such as a value field without a caption. */
const NO_STRING = -1;
/**
 * Unused bound slots after a table id, and after the absent-string slot of an
 * invalid source, so every source takes the slots of a range (sheet, r0, c0,
 * r1, c1). Twins of `TABLE_SOURCE_PADDING` and `INVALID_SOURCE_PADDING` in
 * `packages/wasm/src/store/pivots.rs`.
 */
const TABLE_SOURCE_PADDING = 4;
const INVALID_SOURCE_PADDING = 4;
/** Sort axes in the engine payload; twins of the same names in `pivots.rs`. */
const SORT_ROWS = 0;
const SORT_COLUMNS = 1;
/** Filter value kinds in the engine payload. */
const FILTER_NULL = 0;
const FILTER_NUMBER = 1;
const FILTER_TEXT = 2;
const FILTER_BOOLEAN = 3;
/**
 * Aggregation code of a value field that names a measure; its field slot then
 * holds the measure ID as a string index.
 */
const MEASURE_VALUE_CODE = 7;
/** Flag bits in the engine payload. */
const FLAG_ROW_TOTALS = 1;
const FLAG_COLUMN_TOTALS = 2;
const FLAG_SUBTOTALS = 4;
const FLAG_TABULAR = 8;

/** Bulk `setPivots` arguments for every pivot of one sheet. */
export interface PivotPayload {
  readonly numbers: Float64Array;
  readonly strings: string[];
}

/**
 * Encode the pivots of one sheet in the wire format `setPivots` reads.
 * Defaults are resolved here so the engine never guesses. A range source on a
 * sheet without an engine handle is sent as invalid. The full engine computes
 * the output, so saved output is not sent.
 */
export function encodePivotPayload(
  pivots: readonly PivotDefinition[],
  sheetHandle: (sheet: SheetId) => number | undefined,
): PivotPayload {
  const numbers: number[] = [];
  const strings: string[] = [];
  const string_index = new Map<string, number>();
  const text = (value: string): number => {
    let index = string_index.get(value);
    if (index === undefined) {
      index = strings.length;
      strings.push(value);
      string_index.set(value, index);
    }
    return index;
  };

  for (const pivot of pivots) {
    numbers.push(text(pivot.id));

    const source = pivot.source;
    const handle =
      !source.invalid && "range" in source ? sheetHandle(source.range.sheet) : undefined;
    if (!source.invalid && "range" in source && handle !== undefined) {
      const range = source.range;
      numbers.push(
        SOURCE_RANGE,
        handle,
        range.start.row,
        range.start.col,
        range.end.row,
        range.end.col,
      );
    } else if (!source.invalid && "table" in source) {
      numbers.push(SOURCE_TABLE, text(source.table));
      for (let slot = 0; slot < TABLE_SOURCE_PADDING; slot++) numbers.push(0);
    } else if (!source.invalid && "model" in source) {
      numbers.push(SOURCE_MODEL, text(source.model.table), source.model.fields.length);
      for (const field of source.model.fields) numbers.push(text(field.table), text(field.column));
    } else {
      numbers.push(SOURCE_INVALID, NO_STRING);
      for (let slot = 0; slot < INVALID_SOURCE_PADDING; slot++) numbers.push(0);
    }

    numbers.push(pivot.anchor.row, pivot.anchor.col);
    numbers.push(pivot.rows.length, ...pivot.rows);
    numbers.push(pivot.columns.length, ...pivot.columns);
    numbers.push(pivot.values.length);
    for (const value of pivot.values) {
      numbers.push(
        "measure" in value ? text(value.measure) : value.field,
        "measure" in value ? MEASURE_VALUE_CODE : AGGREGATION_CODES[value.aggregation],
        value.name === undefined ? NO_STRING : text(value.name),
      );
    }

    const push_scalar = (value: CellScalar): void => {
      if (value === null) numbers.push(FILTER_NULL, 0);
      else if (typeof value === "number") numbers.push(FILTER_NUMBER, value);
      else if (typeof value === "string") numbers.push(FILTER_TEXT, text(value));
      else numbers.push(FILTER_BOOLEAN, value ? 1 : 0);
    };
    const filters = pivot.filters ?? [];
    numbers.push(filters.length);
    for (const filter of filters) {
      numbers.push(filter.field, filter.values.length);
      for (const value of filter.values) push_scalar(value);
    }

    const sort = pivot.sort ?? [];
    numbers.push(sort.length);
    for (const key of sort) {
      numbers.push(
        key.axis === "rows" ? SORT_ROWS : SORT_COLUMNS,
        key.field,
        key.descending ? 1 : 0,
      );
    }

    numbers.push(
      ((pivot.rowTotals ?? true) ? FLAG_ROW_TOTALS : 0) |
        ((pivot.columnTotals ?? true) ? FLAG_COLUMN_TOTALS : 0) |
        ((pivot.subtotals ?? true) ? FLAG_SUBTOTALS : 0) |
        (pivot.layout === "tabular" ? FLAG_TABULAR : 0),
    );

    const label_filters = pivot.labelFilters ?? [];
    numbers.push(label_filters.length);
    for (const filter of label_filters) {
      numbers.push(filter.field, LABEL_OP_CODES[filter.op]);
      push_scalar(filter.value);
      push_scalar(filter.to ?? filter.value);
    }

    const value_filters = pivot.valueFilters ?? [];
    numbers.push(value_filters.length);
    for (const filter of value_filters) {
      if ("top" in filter) {
        numbers.push(
          filter.field,
          filter.valueField,
          TOP_CODES[filter.top][filter.by],
          filter.count,
          0,
        );
      } else {
        const to = filter.to ?? filter.value;
        numbers.push(filter.field, filter.valueField, VALUE_OP_CODES[filter.op], filter.value, to);
      }
    }

    encodePivotCalculations(pivot, numbers, text, push_scalar, pivot === pivots.at(-1));
  }

  return { numbers: Float64Array.from(numbers), strings };
}

/** Cell kinds in the `setSavedPivots` payload. */
const SAVED_BLANK = 0;
const SAVED_NUMBER = 1;
const SAVED_TEXT = 2;
const SAVED_BOOLEAN = 3;
/** `layout` values per saved output: anchor row, anchor column, rows, cols. */
const SAVED_LAYOUT_STRIDE = 4;

/** Bulk `setSavedPivots` arguments for every saved output of one sheet. */
export interface SavedPivotPayload {
  readonly layout: Uint32Array;
  readonly kinds: Uint8Array;
  readonly numbers: Float64Array;
  /** Text cells joined in order. */
  readonly text: string;
  /** Length of each text cell in UTF-16 code units, the unit of `string.length`. */
  readonly textLengths: Uint32Array;
}

/**
 * Encode the saved output of one sheet's pivots for the default engine,
 * which computes no pivots and shows saved output only. Pivots without saved
 * output are not sent.
 */
export function encodeSavedPivotPayload(pivots: readonly PivotDefinition[]): SavedPivotPayload {
  const saved = pivots.filter((pivot) => pivot.savedOutput !== undefined);
  const cell_count = saved.reduce(
    (total, pivot) => total + (pivot.savedOutput?.cells.length ?? 0),
    0,
  );

  const layout = new Uint32Array(saved.length * SAVED_LAYOUT_STRIDE);
  const kinds = new Uint8Array(cell_count);
  const numbers = new Float64Array(cell_count);
  const texts: string[] = [];
  const text_lengths: number[] = [];

  let cell = 0;
  saved.forEach((pivot, index) => {
    const output = pivot.savedOutput;
    if (!output) return;
    layout.set(
      [pivot.anchor.row, pivot.anchor.col, output.rows, output.cols],
      index * SAVED_LAYOUT_STRIDE,
    );

    for (const value of output.cells) {
      if (value === null) kinds[cell] = SAVED_BLANK;
      else if (typeof value === "number") {
        kinds[cell] = SAVED_NUMBER;
        numbers[cell] = value;
      } else if (typeof value === "string") {
        kinds[cell] = SAVED_TEXT;
        texts.push(value);
        text_lengths.push(value.length);
      } else {
        kinds[cell] = SAVED_BOOLEAN;
        numbers[cell] = value ? 1 : 0;
      }

      cell += 1;
    }
  });

  return {
    layout,
    kinds,
    numbers,
    text: texts.join(""),
    textLengths: Uint32Array.from(text_lengths),
  };
}
