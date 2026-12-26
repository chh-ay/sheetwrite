// Really wanted: `Workbook::edit` with `setObject` for a pivot in the document's own shape.

import { colToA1 } from "./a1.js";
import { PIVOT_CALCULATED_FIELD_BASE, PIVOT_GROUP_FIELD_BASE } from "./pivot-calculations.js";
import type { SheetId } from "./types/coordinates.js";
import type {
  PivotAggregation,
  PivotDateGroupBy,
  PivotDefinition,
  PivotFieldGroup,
  PivotFieldSettings,
  PivotLabelOp,
  PivotShowValues,
  PivotValueFilter,
  PivotValueOp,
} from "./types/pivot.js";

type Json = Record<string, unknown>;

const SLOP_AGGREGATIONS: Record<PivotAggregation, string> = {
  SUM: "sum",
  COUNT: "countNumbers",
  COUNTA: "count",
  DISTINCTCOUNT: "countDistinct",
  AVERAGE: "average",
  MIN: "min",
  MAX: "max",
  PRODUCT: "product",
  STDEV: "standardDeviation",
  STDEVP: "populationStandardDeviation",
  VAR: "variance",
  VARP: "populationVariance",
};

const SLOP_DATE_PARTS: Record<PivotDateGroupBy, string> = {
  years: "year",
  quarters: "quarter",
  months: "month",
  days: "day",
  hours: "hour",
  minutes: "minute",
  seconds: "second",
};

const SLOP_LABEL_OPS: Record<PivotLabelOp, string> = {
  eq: "equal",
  neq: "notEqual",
  beginsWith: "startsWith",
  notBeginsWith: "notStartsWith",
  endsWith: "endsWith",
  notEndsWith: "notEndsWith",
  contains: "contains",
  notContains: "notContains",
  gt: "greater",
  gte: "greaterOrEqual",
  lt: "less",
  lte: "lessOrEqual",
  between: "between",
  notBetween: "notBetween",
};

const SLOP_VALUE_OPS: Record<PivotValueOp, string> = {
  eq: "equal",
  neq: "notEqual",
  gt: "greater",
  gte: "greaterOrEqual",
  lt: "less",
  lte: "lessOrEqual",
  between: "between",
  notBetween: "notBetween",
};

const SLOP_RANK_UNITS = { items: "item", percent: "percent", sum: "sum" } as const;

const slop_field_id = (field: number) => `f${field}`;
const slop_value_id = (index: number) => `v${index}`;

/** `true` where the document has a flag; it leaves out `false`. */
const slop_flag = (name: string, is_set: boolean): Json => (is_set ? { [name]: true } : {});

const slop_given = (name: string, value: unknown): Json =>
  value === undefined ? {} : { [name]: value };

function slop_shown_as(show: PivotShowValues): Json {
  const field = slop_field_id(show.baseField ?? 0);
  const item = show.baseItem;
  const compared = {
    fieldId: field,
    comparedWith:
      typeof item === "object" ? { item: { value: item.item } } : { [item ?? "previous"]: true },
  };
  switch (show.calculation) {
    case "percentOf":
    case "differenceFrom":
    case "percentDifferenceFrom":
      return { [show.calculation]: compared };
    case "percentOfParentTotal":
      return { percentOfParentTotal: field };
    case "runningTotalIn":
      return { runningTotal: field };
    case "percentRunningTotalIn":
      return { percentRunningTotal: field };
    case "rankSmallestToLargest":
      return { rankFromSmallest: field };
    case "rankLargestToSmallest":
      return { rankFromLargest: field };
    default:
      return { [show.calculation]: true };
  }
}

function slop_grouping(group: PivotFieldGroup): Json {
  if ("dates" in group) {
    const { by, days, start, end } = group.dates;
    return {
      dates: {
        part: SLOP_DATE_PARTS[by],
        ...slop_given("dayCount", days),
        ...slop_given("start", start),
        ...slop_given("end", end),
      },
    };
  }
  if ("numbers" in group) {
    const { by, start, end } = group.numbers;
    return {
      numbers: { width: by, ...slop_given("start", start), ...slop_given("end", end) },
    };
  }
  return { items: group.items };
}

function slop_value_filter(filter: PivotValueFilter): Json {
  if ("top" in filter) {
    const rank = { amount: filter.count, unit: SLOP_RANK_UNITS[filter.by] };
    return { [filter.top === "top" ? "largest" : "smallest"]: rank };
  }
  const { op, value, to } = filter;
  const is_range = op === "between" || op === "notBetween";
  return { [SLOP_VALUE_OPS[op]]: is_range ? { from: value, to: to ?? value } : value };
}

function slop_field_layout(pivot: PivotDefinition, own: PivotFieldSettings): Json {
  const { subtotals, subtotalsAtTop } = own;
  const pivot_subtotals = pivot.subtotals ?? true;
  let place: string | undefined;
  if (subtotals !== undefined || subtotalsAtTop !== undefined) {
    const has_them = subtotals ? subtotals === "automatic" : pivot_subtotals !== false;
    const at_top = subtotalsAtTop ?? pivot_subtotals !== "bottom";
    place = has_them ? (at_top ? "top" : "bottom") : "none";
  }
  return {
    ...slop_given("form", own.layout),
    ...slop_given("subtotals", place),
    ...slop_given("repeatsLabels", own.repeatLabels),
    ...slop_given("blankLineAfterItems", own.blankRowAfter),
    ...slop_flag("pageBreakAfterItems", own.pageBreakAfter === true),
  };
}

function slop_field_numbers(pivot: PivotDefinition): number[] {
  const groups = pivot.groups ?? [];
  const numbers = new Set<number>([...pivot.rows, ...pivot.columns]);
  for (const value of pivot.values) {
    if ("measure" in value) continue;
    numbers.add(value.field);
    if (value.showValuesAs?.baseField !== undefined) numbers.add(value.showValuesAs.baseField);
  }
  for (const list of [
    pivot.filters,
    pivot.labelFilters,
    pivot.dateFilters,
    pivot.valueFilters,
    pivot.sort,
    pivot.fields,
    pivot.itemNames,
    pivot.collapsed,
    groups,
  ]) {
    for (const { field } of list ?? []) numbers.add(field);
  }
  for (const index of groups.keys()) numbers.add(PIVOT_GROUP_FIELD_BASE + index);
  for (const index of (pivot.calculatedFields ?? []).keys()) {
    numbers.add(PIVOT_CALCULATED_FIELD_BASE + index);
  }
  return [...numbers].sort((left, right) => left - right);
}

function slop_source(pivot: PivotDefinition): Json {
  const { source } = pivot;
  if (source.invalid) return { broken: true };
  if ("table" in source) return { tableId: source.table };
  if ("model" in source) return { modelTableId: source.model.table };
  const { sheet, start, end } = source.range;
  const area = `${colToA1(start.col)}${start.row + 1}:${colToA1(end.col)}${end.row + 1}`;
  return { cells: { sheetId: sheet, area } };
}

function slop_field_source(
  pivot: PivotDefinition,
  field: number,
  table_columns: (table: string) => readonly { readonly id: string }[] | undefined,
): Json {
  if (field >= PIVOT_CALCULATED_FIELD_BASE) {
    const calculated = pivot.calculatedFields?.[field - PIVOT_CALCULATED_FIELD_BASE];
    return calculated ? { calculation: { ...calculated } } : { missingColumn: true };
  }
  if (field >= PIVOT_GROUP_FIELD_BASE) {
    const group = pivot.groups?.[field - PIVOT_GROUP_FIELD_BASE];
    if (!group) return { missingColumn: true };
    return { group: { fieldId: slop_field_id(group.field), grouping: slop_grouping(group) } };
  }

  const { source } = pivot;
  if ("range" in source) {
    const { sheet, start } = source.range;
    return { sheetColumn: { sheetId: sheet, column: colToA1(start.col + field) } };
  }
  if ("model" in source) {
    const column = source.model.fields[field];
    if (!column) return { missingColumn: true };
    return { modelColumn: { tableId: column.table, columnId: column.column } };
  }
  const column = table_columns(source.table)?.[field];
  return column ? { columnId: column.id } : { missingColumn: true };
}

/**
 * The pivot as the document holds it. `has_report_filters` is false for the pivot of a dashboard
 * item, whose filters no report filter shows.
 */
export function slop_pivot(
  pivot: PivotDefinition,
  sheet: SheetId,
  has_report_filters: boolean,
  table_columns: (table: string) => readonly { readonly id: string }[] | undefined,
): Json {
  const on_axis = new Set([...pivot.rows, ...pivot.columns]);
  const has_value = (index: number) => index < pivot.values.length;
  const fields = slop_field_numbers(pivot).map((field) => {
    const own = pivot.fields?.find((entry) => entry.field === field);
    const sort = pivot.sort?.find((entry) => entry.field === field);
    const by_value = sort?.byValue && has_value(sort.byValue.value) ? sort.byValue : undefined;
    const names = (pivot.itemNames ?? []).filter((entry) => entry.field === field);
    const collapsed = pivot.collapsed?.find((entry) => entry.field === field);
    const group = pivot.groups?.[field - PIVOT_GROUP_FIELD_BASE];
    return {
      id: slop_field_id(field),
      source: slop_field_source(pivot, field, table_columns),
      ...slop_given("caption", own?.name ?? group?.name),
      ...(sort && {
        sort: {
          ...slop_flag("descending", sort.descending),
          ...(by_value && {
            byValue: {
              valueId: slop_value_id(by_value.value),
              ...slop_given("otherAxisItem", by_value.column),
            },
          }),
        },
      }),
      ...(own?.itemOrder?.length && { itemOrder: own.itemOrder }),
      ...(names.length > 0 && { itemNames: names.map(({ item, name }) => ({ item, name })) }),
      ...(collapsed && {
        collapsedItems: { [collapsed.all ? "allBut" : "only"]: collapsed.items ?? [] },
      }),
      ...(own && { layout: slop_field_layout(pivot, own) }),
    };
  });

  const filtered = new Map<number, Json>();
  const add_filter = (field: number, filter: Json) => {
    filtered.set(field, { fieldId: slop_field_id(field), ...filtered.get(field), ...filter });
  };
  for (const { field, values } of pivot.filters ?? []) add_filter(field, { keptItems: values });
  for (const { field, start, end } of pivot.dateFilters ?? []) {
    add_filter(field, { keptDates: { first: start, last: end } });
  }
  for (const { field, op, value, to } of pivot.labelFilters ?? []) {
    const is_range = op === "between" || op === "notBetween";
    const operand = is_range ? { from: value, to: to ?? value } : value;
    add_filter(field, { byLabel: { [SLOP_LABEL_OPS[op]]: operand } });
  }
  for (const filter of pivot.valueFilters ?? []) {
    if (!has_value(filter.valueField)) continue;
    const condition = slop_value_filter(filter);
    add_filter(filter.field, {
      byValue: { valueId: slop_value_id(filter.valueField), condition },
    });
  }

  const report_filters = (has_report_filters ? (pivot.filters ?? []) : [])
    .map(({ field }) => field)
    .filter((field) => !on_axis.has(field));
  const subtotals = pivot.subtotals ?? true;
  const style = pivot.style;

  return {
    id: pivot.id,
    name: pivot.name,
    source: slop_source(pivot),
    startCell: { sheetId: sheet, cell: `${colToA1(pivot.anchor.col)}${pivot.anchor.row + 1}` },
    fields,
    filters: [...filtered.values()],
    axes: {
      reportFilters: report_filters.map(slop_field_id),
      rows: pivot.rows.map(slop_field_id),
      columns: pivot.columns.map(slop_field_id),
    },
    values: pivot.values.map((value, index) => ({
      id: slop_value_id(index),
      order: index,
      source:
        "measure" in value
          ? { measureId: value.measure }
          : {
              field: {
                fieldId: slop_field_id(value.field),
                aggregation: SLOP_AGGREGATIONS[value.aggregation],
                ...(value.showValuesAs && { shownAs: slop_shown_as(value.showValuesAs) }),
              },
            },
      ...slop_given("caption", value.name),
      ...slop_given("numberFormat", value.numberFormat),
    })),
    ...slop_given("form", pivot.layout),
    ...(subtotals !== true && { subtotals: subtotals === false ? "none" : subtotals }),
    ...slop_flag("repeatsLabels", pivot.repeatLabels === true),
    ...slop_flag("blankLineAfterItems", pivot.blankRows === true),
    ...slop_given("indent", pivot.compactIndent),
    ...slop_flag("valuesOnRows", pivot.valuesOnRows === true),
    ...slop_given("valuesPosition", pivot.valuesPosition),
    ...slop_flag("hidesGrandTotalRow", pivot.rowTotals === false),
    ...slop_flag("hidesGrandTotalColumn", pivot.columnTotals === false),
    ...slop_flag("hidesFieldHeaders", pivot.showFieldHeaders === false),
    ...slop_flag("hidesExpandButtons", pivot.showExpandButtons === false),
    ...slop_given("rowHeader", pivot.rowHeaderCaption),
    ...slop_given("columnHeader", pivot.columnHeaderCaption),
    ...slop_given("emptyText", pivot.emptyCellText),
    ...slop_given("errorText", pivot.errorText),
    ...slop_flag("keepsColumnWidths", pivot.autofitColumns === false),
    ...slop_flag("resetsFormats", pivot.preserveFormatting === false),
    ...slop_flag("hidesDetails", pivot.enableShowDetails === false),
    ...(style && {
      style: {
        ...slop_given("name", style.name),
        ...slop_flag("plainRowHeaders", style.rowHeaders === false),
        ...slop_flag("plainColumnHeaders", style.columnHeaders === false),
        ...slop_flag("bandedRows", style.bandedRows === true),
        ...slop_flag("bandedColumns", style.bandedColumns === true),
      },
    }),
  };
}
