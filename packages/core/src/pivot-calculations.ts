// Show Values As, grouped fields, calculated fields and sorts by value of a
// pivot definition: their validation, copy and wire encoding, which the
// definition rules in `pivot.ts` apply. Nothing here touches the engine.

import { errorMessage, type SheetwriteErrorMessage } from "./error-text.js";
import { isPlainRecord, ownValue, type PlainRecord } from "./plain-data.js";
import type { CellScalar } from "./types/cell.js";
import type {
  PivotCalculatedField,
  PivotDateGroupBy,
  PivotDefinition,
  PivotFieldGroup,
  PivotShowValues,
  PivotShowValuesAs,
  PivotSort,
  PivotValueField,
} from "./types/pivot.js";

/**
 * The first field number of grouped fields: grouped field `g` is
 * `PIVOT_GROUP_FIELD_BASE + g`. It is past every source column (Excel's
 * 16,384), so a column added to the source does not renumber it.
 */
export const PIVOT_GROUP_FIELD_BASE = 16_384;
/** The first field number of calculated fields, which value fields name. */
export const PIVOT_CALCULATED_FIELD_BASE = 32_768;

/** Most grouped or calculated fields of one pivot. */
const MAX_DERIVED_FIELDS = 256;
/** Most items across the Group Selections of one pivot. */
const MAX_GROUPED_ITEMS = 10_000;
/** Most items a sort by value may name on the other axis. */
const MAX_SORT_PATH = 256;
/** Longest calculated-field formula: Excel's formula length limit. */
const MAX_FORMULA_LENGTH = 8_192;
/** Longest group or field name. */
const MAX_NAME_LENGTH = 255;
/** Most days one day run may hold, the width of Excel's spin box. */
const MAX_GROUP_DAYS = 32_767;
/** Longest text item. */
const MAX_TEXT_LENGTH = 32_767;
/** Highest source field index: a sheet has 16,384 columns. */
const MAX_SOURCE_FIELD = PIVOT_GROUP_FIELD_BASE - 1;

/**
 * Show Values As codes on the wire, ECMA-376's `showDataAs` values followed
 * by Excel 2010's; twin of `ShowAs::from_code` in the engine. 0 is No
 * Calculation.
 */
const SHOW_AS_CODES: Readonly<Record<PivotShowValuesAs, number>> = {
  differenceFrom: 1,
  percentOf: 2,
  percentDifferenceFrom: 3,
  runningTotalIn: 4,
  percentOfRowTotal: 5,
  percentOfColumnTotal: 6,
  percentOfGrandTotal: 7,
  index: 8,
  percentOfParentRowTotal: 9,
  percentOfParentColumnTotal: 10,
  percentOfParentTotal: 11,
  percentRunningTotalIn: 12,
  rankSmallestToLargest: 13,
  rankLargestToSmallest: 14,
};

/** The calculations that read a base field. */
const BASE_FIELD_CALCULATIONS: Readonly<Partial<Record<PivotShowValuesAs, true>>> = {
  percentOf: true,
  differenceFrom: true,
  percentDifferenceFrom: true,
  percentOfParentTotal: true,
  runningTotalIn: true,
  percentRunningTotalIn: true,
  rankSmallestToLargest: true,
  rankLargestToSmallest: true,
};
/** The calculations that read a base item. */
const BASE_ITEM_CALCULATIONS: Readonly<Partial<Record<PivotShowValuesAs, true>>> = {
  percentOf: true,
  differenceFrom: true,
  percentDifferenceFrom: true,
};

/**
 * Date parts by wire code, ECMA-376's `groupBy` order; twin of
 * `DatePart::from_code` in the engine.
 */
const PIVOT_DATE_GROUP_BY: readonly PivotDateGroupBy[] = [
  "seconds",
  "minutes",
  "hours",
  "days",
  "months",
  "quarters",
  "years",
];

/** Grouping kinds, base item kinds and scalar kinds on the wire. */
const GROUP_DATES = 0;
const GROUP_NUMBERS = 1;
const GROUP_ITEMS = 2;
const BASE_ITEM_NONE = 0;
const BASE_ITEM_VALUE = 1;
const BASE_ITEM_PREVIOUS = 2;
const BASE_ITEM_NEXT = 3;
/** The absent-field and absent-name marker on the wire. */
const NO_SLOT = -1;

/** Reports one problem with a pivot definition. */
export type PivotProblem = (path: string, message: SheetwriteErrorMessage, limit?: boolean) => void;

/** The number of grouped fields a definition declares, for field checks. */
export function pivotGroupCount(pivot: PlainRecord): number {
  const groups = ownValue(pivot, "groups");
  return Array.isArray(groups) ? groups.length : 0;
}

/** Whether `field` is a source field index or one of `groups` grouped fields. */
export function isPivotAxisField(field: unknown, groups: number): field is number {
  if (typeof field !== "number" || !Number.isSafeInteger(field) || field < 0) return false;
  return (
    field <= MAX_SOURCE_FIELD ||
    (field >= PIVOT_GROUP_FIELD_BASE && field - PIVOT_GROUP_FIELD_BASE < groups)
  );
}

/** Whether a value field's `field` names a source, grouped or calculated field. */
export function isPivotValueField(field: unknown, pivot: PlainRecord): field is number {
  if (isPivotAxisField(field, pivotGroupCount(pivot))) return true;
  const calculated = ownValue(pivot, "calculatedFields");
  const count = Array.isArray(calculated) ? calculated.length : 0;
  return (
    typeof field === "number" &&
    Number.isSafeInteger(field) &&
    field >= PIVOT_CALCULATED_FIELD_BASE &&
    field - PIVOT_CALCULATED_FIELD_BASE < count
  );
}

function is_scalar(value: unknown): value is CellScalar {
  return (
    value === null ||
    typeof value === "boolean" ||
    (typeof value === "number" && Number.isFinite(value)) ||
    (typeof value === "string" && value.length <= MAX_TEXT_LENGTH)
  );
}

function is_name(value: unknown): value is string {
  return typeof value === "string" && value.length > 0 && value.length <= MAX_NAME_LENGTH;
}

function is_optional_number(record: PlainRecord, key: string): boolean {
  const value = ownValue(record, key);
  return value === undefined || (typeof value === "number" && Number.isFinite(value));
}

/**
 * Checks `groups`, `calculatedFields`, each value field's `showValuesAs`
 * and each sort's `byValue` of an untrusted definition.
 */
export function validatePivotCalculations(
  pivot: PlainRecord,
  path: string,
  problem: PivotProblem,
): void {
  validate_groups(pivot, path, problem);
  const calculated = ownValue(pivot, "calculatedFields");
  if (calculated !== undefined) {
    if (!Array.isArray(calculated) || calculated.length > MAX_DERIVED_FIELDS) {
      problem(
        `${path}.calculatedFields`,
        errorMessage(
          "pivot-calculated-fields-invalid",
          "calculatedFields must be an array of at most 256",
        ),
        true,
      );
    } else {
      calculated.forEach((entry, index) => {
        const formula = isPlainRecord(entry) ? ownValue(entry, "formula") : undefined;
        if (
          !isPlainRecord(entry) ||
          !is_name(ownValue(entry, "name")) ||
          typeof formula !== "string" ||
          formula.length === 0 ||
          formula.length > MAX_FORMULA_LENGTH
        ) {
          problem(
            `${path}.calculatedFields[${index}]`,
            errorMessage(
              "pivot-calculated-field-invalid",
              "A calculated field needs a name and a formula",
            ),
          );
        }
      });
    }
  }
  const values = ownValue(pivot, "values");
  if (Array.isArray(values)) {
    values.forEach((value, index) => {
      const show = isPlainRecord(value) ? ownValue(value, "showValuesAs") : undefined;
      if (show !== undefined) {
        validate_show_values(show, `${path}.values[${index}].showValuesAs`, pivot, problem);
      }
    });
  }
  const sorts = ownValue(pivot, "sort");
  if (Array.isArray(sorts)) {
    sorts.forEach((sort, index) => {
      const by_value = isPlainRecord(sort) ? ownValue(sort, "byValue") : undefined;
      if (by_value !== undefined) {
        validate_sort_by_value(by_value, `${path}.sort[${index}].byValue`, values, problem);
      }
    });
  }
}

function validate_groups(pivot: PlainRecord, path: string, problem: PivotProblem): void {
  const groups = ownValue(pivot, "groups");
  if (groups === undefined) return;
  if (!Array.isArray(groups) || groups.length > MAX_DERIVED_FIELDS) {
    problem(
      `${path}.groups`,
      errorMessage("pivot-groups-invalid", "groups must be an array of at most 256"),
      true,
    );
    return;
  }
  let items = 0;
  groups.forEach((group, index) => {
    const group_path = `${path}.groups[${index}]`;
    if (!isPlainRecord(group)) {
      problem(
        group_path,
        errorMessage("pivot-group-not-object", "A grouped field must be an object"),
      );
      return;
    }
    const field = ownValue(group, "field");
    if (
      typeof field !== "number" ||
      !Number.isSafeInteger(field) ||
      field < 0 ||
      field > MAX_SOURCE_FIELD
    ) {
      problem(
        `${group_path}.field`,
        errorMessage("pivot-group-field-invalid", "field must be a source column index"),
      );
    }
    const name = ownValue(group, "name");
    if (name !== undefined && !is_name(name)) {
      problem(
        `${group_path}.name`,
        errorMessage("pivot-group-name-invalid", "name must be a string of 1 to 255 characters"),
      );
    }
    items += validate_group_rule(group, group_path, problem);
  });
  if (items > MAX_GROUPED_ITEMS) {
    problem(
      `${path}.groups`,
      errorMessage(
        "pivot-grouped-items-too-many",
        `Grouped item limit ${MAX_GROUPED_ITEMS} exceeded`,
      ),
      true,
    );
  }
}

/** Checks one group's rule; returns the items its Group Selection lists. */
function validate_group_rule(group: PlainRecord, path: string, problem: PivotProblem): number {
  const dates = ownValue(group, "dates");
  const numbers = ownValue(group, "numbers");
  const items = ownValue(group, "items");
  if ([dates, numbers, items].filter((rule) => rule !== undefined).length !== 1) {
    problem(
      path,
      errorMessage(
        "pivot-group-rule-ambiguous",
        "A grouped field needs exactly one of dates, numbers or items",
      ),
    );
    return 0;
  }
  if (dates !== undefined) {
    const by = isPlainRecord(dates) ? ownValue(dates, "by") : undefined;
    const days = isPlainRecord(dates) ? ownValue(dates, "days") : undefined;
    if (
      !isPlainRecord(dates) ||
      typeof by !== "string" ||
      !PIVOT_DATE_GROUP_BY.includes(by as PivotDateGroupBy) ||
      (days !== undefined &&
        (typeof days !== "number" ||
          !Number.isSafeInteger(days) ||
          days < 1 ||
          days > MAX_GROUP_DAYS)) ||
      !is_optional_number(dates, "start") ||
      !is_optional_number(dates, "end")
    ) {
      problem(
        `${path}.dates`,
        errorMessage(
          "pivot-date-group-invalid",
          "dates needs a date part, a day count and number bounds",
        ),
      );
    }
    return 0;
  }
  if (numbers !== undefined) {
    const by = isPlainRecord(numbers) ? ownValue(numbers, "by") : undefined;
    if (
      !isPlainRecord(numbers) ||
      typeof by !== "number" ||
      !Number.isFinite(by) ||
      by <= 0 ||
      !is_optional_number(numbers, "start") ||
      !is_optional_number(numbers, "end")
    ) {
      problem(
        `${path}.numbers`,
        errorMessage(
          "pivot-number-group-invalid",
          "numbers needs a positive range width and number bounds",
        ),
      );
    }
    return 0;
  }
  if (!Array.isArray(items)) {
    problem(
      `${path}.items`,
      errorMessage("pivot-item-groups-invalid", "items must be an array of named groups"),
    );
    return 0;
  }
  let count = 0;
  items.forEach((entry, index) => {
    const listed = isPlainRecord(entry) ? ownValue(entry, "items") : undefined;
    if (
      !isPlainRecord(entry) ||
      !is_name(ownValue(entry, "name")) ||
      !Array.isArray(listed) ||
      !listed.every(is_scalar)
    ) {
      problem(
        `${path}.items[${index}]`,
        errorMessage("pivot-item-group-invalid", "A group needs a name and its items"),
      );
      return;
    }
    count += listed.length;
  });
  return count;
}

function validate_show_values(
  show: unknown,
  path: string,
  pivot: PlainRecord,
  problem: PivotProblem,
): void {
  const calculation = isPlainRecord(show) ? ownValue(show, "calculation") : undefined;
  if (
    !isPlainRecord(show) ||
    typeof calculation !== "string" ||
    !Object.hasOwn(SHOW_AS_CODES, calculation)
  ) {
    problem(path, errorMessage("pivot-show-values-unknown", "Unknown Show Values As calculation"));
    return;
  }
  const base_field = ownValue(show, "baseField");
  const needs_field = BASE_FIELD_CALCULATIONS[calculation as PivotShowValuesAs] === true;
  if (
    needs_field ? !isPivotAxisField(base_field, pivotGroupCount(pivot)) : base_field !== undefined
  ) {
    problem(
      `${path}.baseField`,
      needs_field
        ? errorMessage("pivot-show-values-needs-base-field", `${calculation} needs base field`)
        : errorMessage(
            "pivot-show-values-takes-no-base-field",
            `${calculation} takes no base field`,
          ),
    );
  }
  const base_item = ownValue(show, "baseItem");
  const needs_item = BASE_ITEM_CALCULATIONS[calculation as PivotShowValuesAs] === true;
  const item_ok =
    base_item === "previous" ||
    base_item === "next" ||
    (isPlainRecord(base_item) && is_scalar(ownValue(base_item, "item")));
  if (needs_item ? !item_ok : base_item !== undefined) {
    problem(
      `${path}.baseItem`,
      needs_item
        ? errorMessage("pivot-show-values-needs-base-item", `${calculation} needs base item`)
        : errorMessage("pivot-show-values-takes-no-base-item", `${calculation} takes no base item`),
    );
  }
}

function validate_sort_by_value(
  by_value: unknown,
  path: string,
  values: unknown,
  problem: PivotProblem,
): void {
  const value = isPlainRecord(by_value) ? ownValue(by_value, "value") : undefined;
  const column = isPlainRecord(by_value) ? ownValue(by_value, "column") : undefined;
  const value_count = Array.isArray(values) ? values.length : 0;
  if (
    typeof value !== "number" ||
    !Number.isSafeInteger(value) ||
    value < 0 ||
    value >= value_count ||
    (column !== undefined &&
      (!Array.isArray(column) || column.length > MAX_SORT_PATH || !column.every(is_scalar)))
  ) {
    problem(
      path,
      errorMessage(
        "pivot-sort-by-value-invalid",
        "byValue needs a value field index and the column items to sort by",
      ),
    );
  }
}

/** Deep copies of a shape-valid definition's groups and calculated fields onto `clone`. */
export function copyPivotCalculations(pivot: PivotDefinition, clone: PivotDefinition): void {
  if (pivot.groups) clone.groups = pivot.groups.map(copy_group);
  if (pivot.calculatedFields) {
    clone.calculatedFields = pivot.calculatedFields.map((field): PivotCalculatedField => ({
      name: field.name,
      formula: field.formula,
    }));
  }
}

function copy_group(group: PivotFieldGroup): PivotFieldGroup {
  const head =
    group.name === undefined ? { field: group.field } : { field: group.field, name: group.name };
  if ("dates" in group) return { ...head, dates: { ...group.dates } };
  if ("numbers" in group) return { ...head, numbers: { ...group.numbers } };
  return {
    ...head,
    items: group.items.map((entry) => ({ name: entry.name, items: entry.items.slice() })),
  };
}

/** A deep copy of a Show Values As setting. */
export function copyShowValues(show: PivotShowValues): PivotShowValues {
  const copy: PivotShowValues = { calculation: show.calculation };
  if (show.baseField !== undefined) copy.baseField = show.baseField;
  if (show.baseItem !== undefined) {
    copy.baseItem =
      typeof show.baseItem === "string" ? show.baseItem : { item: show.baseItem.item };
  }
  return copy;
}

/** A deep copy of a sort key. */
export function copySort(sort: PivotSort): PivotSort {
  const copy: PivotSort = { axis: sort.axis, field: sort.field, descending: sort.descending };
  if (sort.byValue) {
    copy.byValue = { value: sort.byValue.value };
    if (sort.byValue.column) copy.byValue.column = sort.byValue.column.slice();
  }
  return copy;
}

/** Whether every grouped and calculated field a definition names exists. */
export function pivotDerivedFieldsExist(pivot: PivotDefinition): boolean {
  const groups = pivot.groups?.length ?? 0;
  const axis_ok = (field: number): boolean => isPivotAxisField(field, groups);
  const calculated = pivot.calculatedFields?.length ?? 0;
  return (
    pivot.rows.every(axis_ok) &&
    pivot.columns.every(axis_ok) &&
    pivot.values.every(
      (value) =>
        "measure" in value ||
        axis_ok(value.field) ||
        (value.field >= PIVOT_CALCULATED_FIELD_BASE &&
          value.field - PIVOT_CALCULATED_FIELD_BASE < calculated),
    )
  );
}

/** The source fields a definition's groups read, for the source width check. */
export function pivotGroupBaseFields(pivot: PivotDefinition): number[] {
  return (pivot.groups ?? []).map((group) => group.field);
}

/** Adds a scalar to the wire as a kind and a payload. */
export type PushScalar = (value: CellScalar) => void;

/**
 * Appends the groups, calculated fields, Show Values As and sorts by value
 * of `pivot` to the `setPivots` wire numbers, after the value filters;
 * twin of the engine's `Payload::groups` and the readers after it. The
 * `last` pivot of a payload without any ends after its value filters, which
 * the engine reads as none, so a one-pivot payload without them is the one
 * engines before these calculations read.
 */
export function encodePivotCalculations(
  pivot: PivotDefinition,
  numbers: number[],
  text: (value: string) => number,
  push_scalar: PushScalar,
  last: boolean,
): void {
  const groups = pivot.groups ?? [];
  const calculated = pivot.calculatedFields ?? [];
  const shows = pivot.values.some((value) => !("measure" in value) && value.showValuesAs);
  const by_value = (pivot.sort ?? []).filter((sort) => sort.byValue !== undefined);
  const none = groups.length === 0 && calculated.length === 0 && !shows && by_value.length === 0;
  if (last && none) return;
  numbers.push(groups.length);
  for (const group of groups) {
    numbers.push(group.field);
    if ("dates" in group) {
      const { by, days, start, end } = group.dates;
      numbers.push(GROUP_DATES, group.name === undefined ? NO_SLOT : text(group.name));
      numbers.push(PIVOT_DATE_GROUP_BY.indexOf(by), days ?? 1);
      push_bounds(numbers, start, end);
    } else if ("numbers" in group) {
      const { by, start, end } = group.numbers;
      numbers.push(GROUP_NUMBERS, group.name === undefined ? NO_SLOT : text(group.name), by);
      push_bounds(numbers, start, end);
    } else {
      numbers.push(GROUP_ITEMS, group.name === undefined ? NO_SLOT : text(group.name));
      numbers.push(group.items.length);
      for (const entry of group.items) {
        numbers.push(text(entry.name), entry.items.length);
        for (const item of entry.items) push_scalar(item);
      }
    }
  }

  numbers.push(calculated.length);
  for (const field of calculated) numbers.push(text(field.name), text(field.formula));

  // Show Values As: none, or one entry per value field.
  numbers.push(shows ? pivot.values.length : 0);
  for (const value of shows ? pivot.values : []) {
    const show = "measure" in value ? undefined : value.showValuesAs;
    const item = show?.baseItem;
    numbers.push(show ? SHOW_AS_CODES[show.calculation] : 0, show?.baseField ?? NO_SLOT);
    if (item === undefined) numbers.push(BASE_ITEM_NONE);
    else if (item === "previous") numbers.push(BASE_ITEM_PREVIOUS);
    else if (item === "next") numbers.push(BASE_ITEM_NEXT);
    else numbers.push(BASE_ITEM_VALUE);
    push_scalar(typeof item === "object" ? item.item : null);
  }

  numbers.push(by_value.length);
  for (const sort of by_value) {
    const column = sort.byValue?.column ?? [];
    numbers.push(
      sort.axis === "rows" ? 0 : 1,
      sort.field,
      sort.byValue?.value ?? 0,
      sort.descending ? 1 : 0,
      column.length,
    );
    for (const item of column) push_scalar(item);
  }
}

/** A grouping's bounds: a given flag (0 for Excel's Auto) and a number each. */
function push_bounds(numbers: number[], start?: number, end?: number): void {
  numbers.push(start === undefined ? 0 : 1, start ?? 0, end === undefined ? 0 : 1, end ?? 0);
}

/** The calculations that show a share, which Excel formats as a percentage. */
const PERCENT_CALCULATIONS: Readonly<Partial<Record<PivotShowValuesAs, true>>> = {
  percentOfGrandTotal: true,
  percentOfColumnTotal: true,
  percentOfRowTotal: true,
  percentOf: true,
  percentOfParentRowTotal: true,
  percentOfParentColumnTotal: true,
  percentOfParentTotal: true,
  percentDifferenceFrom: true,
  percentRunningTotalIn: true,
};

/**
 * The number format of a value field's cells: its own, else `0.00%` for a
 * Show Values As share, as Excel switches the format when one is chosen.
 */
export function pivotValueNumberFormat(value: PivotValueField): string | undefined {
  if (value.numberFormat !== undefined) return value.numberFormat;
  const show = "measure" in value ? undefined : value.showValuesAs;
  return show && PERCENT_CALCULATIONS[show.calculation] ? "0.00%" : undefined;
}

/** The date parts of an engine field's automatic date group bits. */
export function automaticDateGroups(bits: number): PivotDateGroupBy[] {
  return PIVOT_DATE_GROUP_BY.filter((_, code) => (bits & (1 << code)) !== 0).reverse();
}
