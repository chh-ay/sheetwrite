// What Excel's Group, Ungroup, Insert Calculated Field and Sort commands do
// to a pivot's definition, as plain data: each takes a definition and returns
// the next one, which the caller commits with ONE `setPivot`.
// https://support.microsoft.com/en-us/office/group-or-ungroup-data-in-a-pivottable-c9d1ddd0-6580-47d1-82bc-c84a5a340725

import { PIVOT_CALCULATED_FIELD_BASE, PIVOT_GROUP_FIELD_BASE } from "../pivot-calculations.js";
import type { CellScalar } from "../types/cell.js";
import type {
  PivotDateGroupBy,
  PivotDefinition,
  PivotFieldGroup,
  PivotSort,
  PivotValueField,
} from "../types/pivot.js";

/** The Grouping dialog's date parts, largest first: the order the grouped fields take on an axis. */
export const DATE_PARTS: readonly (readonly [PivotDateGroupBy, string])[] = [
  ["seconds", "Seconds"],
  ["minutes", "Minutes"],
  ["hours", "Hours"],
  ["days", "Days"],
  ["months", "Months"],
  ["quarters", "Quarters"],
  ["years", "Years"],
];

/** Largest unit first, as Excel stacks Years above Quarters above Months. */
const PART_ORDER: readonly PivotDateGroupBy[] = [
  "years",
  "quarters",
  "months",
  "days",
  "hours",
  "minutes",
  "seconds",
];

/** The group `field` names, or undefined for a source or calculated field. */
export function groupOf(pivot: PivotDefinition, field: number): PivotFieldGroup | undefined {
  if (field < PIVOT_GROUP_FIELD_BASE || field >= PIVOT_CALCULATED_FIELD_BASE) return undefined;
  return pivot.groups?.[field - PIVOT_GROUP_FIELD_BASE];
}

/** The source field `field` stands for: its own number, or the field its group groups. */
export function sourceFieldOf(pivot: PivotDefinition, field: number): number {
  return groupOf(pivot, field)?.field ?? field;
}

/** Whether `group` is a date or number grouping, which Group Field makes. */
const ranges = (group: PivotFieldGroup): boolean => !("items" in group);

/**
 * The pivot with each field reference passed through `map`. References whose
 * meaning is a list of items (keep-lists, label and value filters, item
 * names, collapsed items) take `items`, so a field that now shows other
 * items drops them. A null drops the reference.
 */
function remap(
  pivot: PivotDefinition,
  map: (field: number) => number | null,
  items: (field: number) => number | null,
): PivotDefinition {
  const list = (fields: readonly number[]): number[] => {
    const out: number[] = [];
    for (const field of fields) {
      const next = map(field);
      if (next !== null && !out.includes(next)) out.push(next);
    }
    return out;
  };
  const keep = <T extends { field: number }>(entries: readonly T[] | undefined, by = map) =>
    entries?.flatMap((entry): T[] => {
      const field = by(entry.field);
      return field === null ? [] : [{ ...entry, field }];
    });
  const next: PivotDefinition = {
    ...pivot,
    rows: list(pivot.rows),
    columns: list(pivot.columns),
    values: pivot.values.map((value): PivotValueField => {
      if (!("field" in value) || value.showValuesAs?.baseField === undefined) return value;
      const base = map(value.showValuesAs.baseField);
      if (base !== null)
        return { ...value, showValuesAs: { ...value.showValuesAs, baseField: base } };
      const { showValuesAs: _shown, ...plain } = value;
      return plain;
    }),
  };
  type Listed =
    | "filters"
    | "labelFilters"
    | "valueFilters"
    | "itemNames"
    | "collapsed"
    | "fields"
    | "sort";
  const set = <K extends Listed>(key: K, value: PivotDefinition[K] | undefined) => {
    if (value === undefined || value.length === 0) delete next[key];
    else next[key] = value;
  };
  set("filters", keep(pivot.filters, items));
  set("labelFilters", keep(pivot.labelFilters, items));
  set("valueFilters", keep(pivot.valueFilters, items));
  set("itemNames", keep(pivot.itemNames, items));
  set("collapsed", keep(pivot.collapsed, items));
  set("fields", keep(pivot.fields));
  set("sort", keep(pivot.sort));
  return next;
}

/** Sort keys may only name fields that group their axis. */
function prune_sort(pivot: PivotDefinition): PivotDefinition {
  if (pivot.sort === undefined) return pivot;
  const sort = pivot.sort.filter((entry) =>
    (entry.axis === "rows" ? pivot.rows : pivot.columns).includes(entry.field),
  );
  const next: PivotDefinition = { ...pivot, sort };
  if (sort.length === 0) delete next.sort;
  return next;
}

/**
 * The pivot without the groups at `removed` and with `added` appended, every
 * reference renumbered. `replace` gives a removed group's references their
 * new field (or null). With `replaced`, references to the source field
 * `replaced.source` move to field `replaced.by`, as a grouping that takes
 * the field's place on its axis. A field past the groups, such as a
 * placeholder the caller swaps afterwards, is kept as it is.
 */
function regroup(
  pivot: PivotDefinition,
  removed: ReadonlySet<number>,
  added: readonly PivotFieldGroup[],
  replace: (index: number) => number | null,
  replaced: { source: number; by: number } | null,
): PivotDefinition {
  const groups = pivot.groups ?? [];
  const renumbered: (number | null)[] = [];
  let kept = 0;
  for (const index of groups.keys()) renumbered.push(removed.has(index) ? null : kept++);
  const map_group = (field: number): number | null => {
    const group = field - PIVOT_GROUP_FIELD_BASE;
    if (field < PIVOT_GROUP_FIELD_BASE || field >= PIVOT_CALCULATED_FIELD_BASE) return field;
    if (group >= groups.length) return field;
    const index = renumbered[group];
    return index === null || index === undefined ? replace(group) : PIVOT_GROUP_FIELD_BASE + index;
  };
  const map = (field: number): number | null =>
    replaced !== null && field === replaced.source ? replaced.by : map_group(field);
  const items = (field: number): number | null => {
    if (replaced !== null && field === replaced.source) return null;
    const group = field - PIVOT_GROUP_FIELD_BASE;
    if (group >= 0 && removed.has(group)) return null;
    return map_group(field);
  };
  const next = remap(
    { ...pivot, groups: [...groups.filter((_, index) => !removed.has(index)), ...added] },
    map,
    items,
  );
  if (next.groups?.length === 0) delete next.groups;
  return next;
}

/** The axis holding `fields`' first one, and where, or null when neither axis does. */
function axis_of(
  pivot: PivotDefinition,
  fields: ReadonlySet<number>,
): { axis: "rows" | "columns"; at: number } | null {
  for (const axis of ["rows", "columns"] as const) {
    const at = pivot[axis].findIndex((field) => fields.has(field));
    if (at >= 0) return { axis, at };
  }
  return null;
}

/** `pivot` with `fields` in place of every field of `old` on its axis, where the first one stood. */
function replace_on_axis(
  pivot: PivotDefinition,
  old: ReadonlySet<number>,
  fields: readonly number[],
): PivotDefinition {
  const place = axis_of(pivot, old);
  if (place === null) return pivot;
  const axis = pivot[place.axis];
  const next = [
    ...axis.slice(0, place.at).filter((field) => !old.has(field)),
    ...fields,
    ...axis.slice(place.at).filter((field) => !old.has(field)),
  ];
  return { ...pivot, [place.axis]: next };
}

/** What the Grouping dialog sets for a date field. */
export interface DateGrouping {
  /** The checked parts of By; at least one. */
  readonly parts: readonly PivotDateGroupBy[];
  /** Number of days, when Days is the only part. */
  readonly days?: number;
  /** Starting at and Ending at, as date serials; absent is Auto. */
  readonly start?: number;
  readonly end?: number;
}

/** The date and number groupings of source field `source`, by index into `groups`. */
function range_groups(pivot: PivotDefinition, source: number): Set<number> {
  const found = new Set<number>();
  for (const [index, group] of (pivot.groups ?? []).entries()) {
    if (group.field === source && ranges(group)) found.add(index);
  }
  return found;
}

/**
 * The fields a grouping of `source` replaces on the axis: the field itself
 * and its date and number groupings.
 */
function grouped_fields(source: number, old: ReadonlySet<number>): Set<number> {
  return new Set([source, ...[...old].map((index) => PIVOT_GROUP_FIELD_BASE + index)]);
}

/**
 * Excel's Grouping dialog on a date field: one grouped field per checked
 * part, largest first, in place of the field on its axis. As Excel names
 * them, the smallest part keeps the field's name and the others are
 * "Years", "Quarters", and so on, unless a field already has that name.
 * A new grouping replaces the field's earlier date grouping.
 */
export function withDateGroups(
  pivot: PivotDefinition,
  field: number,
  grouping: DateGrouping,
  headers: readonly string[],
): PivotDefinition {
  const source = sourceFieldOf(pivot, field);
  const parts = PART_ORDER.filter((part) => grouping.parts.includes(part));
  if (parts.length === 0) return pivot;
  const old = range_groups(pivot, source);
  const taken = new Set(headers.map((header) => header.toLowerCase()));
  const finest = parts.length - 1;
  const added = parts.map((by, at): PivotFieldGroup => {
    const label = DATE_PARTS.find(([part]) => part === by)?.[1] ?? by;
    const name =
      at === finest
        ? (headers[source] ?? label)
        : taken.has(label.toLowerCase())
          ? undefined
          : label;
    return {
      field: source,
      ...(name === undefined ? {} : { name }),
      dates: {
        by,
        ...(by === "days" && parts.length === 1 && (grouping.days ?? 1) > 1
          ? { days: grouping.days }
          : {}),
        ...(grouping.start === undefined ? {} : { start: grouping.start }),
        ...(grouping.end === undefined ? {} : { end: grouping.end }),
      },
    };
  });
  return with_range_groups(pivot, source, old, added);
}

/**
 * Excel's automatic grouping of a date field that the field list puts on an
 * axis: one grouped field per part of `parts`, largest first and with
 * Excel's default caption ("Months (Date)"), just before the field, which
 * stays below them. Each grouped field starts with every item collapsed
 * (verified in Excel 16.0.20625). The bounds stay Auto, so a refresh keeps
 * the grouping over the new dates. A field already grouped by dates or
 * numbers, or on neither axis, is left as it is.
 */
export function withAutomaticDateGroups(
  pivot: PivotDefinition,
  field: number,
  parts: readonly PivotDateGroupBy[],
): PivotDefinition {
  const place = axis_of(pivot, new Set([field]));
  if (place === null || parts.length === 0 || range_groups(pivot, field).size > 0) return pivot;
  const groups = pivot.groups ?? [];
  const added = PART_ORDER.filter((part) => parts.includes(part)).map((by): PivotFieldGroup => ({
    field,
    dates: { by },
  }));
  const new_fields = added.map((_, at) => PIVOT_GROUP_FIELD_BASE + groups.length + at);
  const axis = pivot[place.axis];
  return {
    ...pivot,
    groups: [...groups, ...added],
    [place.axis]: [...axis.slice(0, place.at), ...new_fields, ...axis.slice(place.at)],
    collapsed: [
      ...(pivot.collapsed ?? []),
      ...new_fields.map((grouped) => ({ field: grouped, all: true as const })),
    ],
  };
}

/** What the Grouping dialog sets for a number field. */
export interface NumberGrouping {
  readonly by: number;
  readonly start?: number;
  readonly end?: number;
}

/** Excel's Grouping dialog on a number field: ranges `by` wide, in the field's place. */
export function withNumberGroups(
  pivot: PivotDefinition,
  field: number,
  grouping: NumberGrouping,
): PivotDefinition {
  const source = sourceFieldOf(pivot, field);
  const old = range_groups(pivot, source);
  const added: PivotFieldGroup = {
    field: source,
    numbers: {
      by: grouping.by,
      ...(grouping.start === undefined ? {} : { start: grouping.start }),
      ...(grouping.end === undefined ? {} : { end: grouping.end }),
    },
  };
  return with_range_groups(pivot, source, old, [added]);
}

function with_range_groups(
  pivot: PivotDefinition,
  source: number,
  old: ReadonlySet<number>,
  added: readonly PivotFieldGroup[],
): PivotDefinition {
  const kept = (pivot.groups?.length ?? 0) - old.size;
  const first = PIVOT_GROUP_FIELD_BASE + kept;
  const finest = first + added.length - 1;
  const new_fields = added.map((_, at) => first + at);
  // The new fields take the place of the old ones on the axis before renumbering.
  const placeholders = new_fields.map((_, at) => PIVOT_CALCULATED_FIELD_BASE - 1 - at);
  const placed = replace_on_axis(pivot, grouped_fields(source, old), placeholders);
  const next = regroup(placed, old, added, () => finest, { source, by: finest });
  const swap = (fields: readonly number[]) =>
    fields.map((field) => {
      const at = placeholders.indexOf(field);
      return at < 0 ? field : (new_fields[at] ?? field);
    });
  return prune_sort({ ...next, rows: swap(next.rows), columns: swap(next.columns) });
}

/**
 * Ungroup on a field, as Excel: a date or number grouping gives its field
 * back in its place; on a Group Selection's group name the group goes, and
 * the grouped field with its last group; elsewhere on a Group Selection's
 * field the whole field goes.
 */
export function withoutGroup(
  pivot: PivotDefinition,
  field: number,
  item?: CellScalar,
): PivotDefinition {
  const group = groupOf(pivot, field);
  const index = field - PIVOT_GROUP_FIELD_BASE;
  if (group !== undefined && "items" in group) {
    const left = group.items.filter((named) => named.name !== item);
    if (left.length > 0 && left.length < group.items.length) {
      const groups = [...(pivot.groups ?? [])];
      groups[index] = { ...group, items: left };
      return { ...pivot, groups };
    }
    return prune_sort(regroup(pivot, new Set([index]), [], () => null, null));
  }
  const source = sourceFieldOf(pivot, field);
  const old = range_groups(pivot, source);
  if (old.size === 0) return pivot;
  const placeholder = PIVOT_CALCULATED_FIELD_BASE - 1;
  const placed = replace_on_axis(pivot, grouped_fields(source, old), [placeholder]);
  const next = regroup(placed, old, [], () => source, null);
  const swap = (fields: readonly number[]) =>
    fields.map((entry) => (entry === placeholder ? source : entry));
  return prune_sort({ ...next, rows: swap(next.rows), columns: swap(next.columns) });
}

/** Whether Ungroup has anything to undo on `field`. */
export function canUngroup(pivot: PivotDefinition, field: number): boolean {
  const group = groupOf(pivot, field);
  if (group !== undefined) return true;
  return range_groups(pivot, field).size > 0;
}

/** A name no field and no other group of `names` has: `base`, else `base2`, `base3`, … */
function next_name(base: string, start: number, names: readonly string[]): string {
  const taken = new Set(names.map((name) => name.toLowerCase()));
  for (let n = start; ; n++) {
    const name = n === 0 ? base : `${base}${n}`;
    if (!taken.has(name.toLowerCase())) return name;
  }
}

/**
 * Group Selection on items of field `field`, as Excel: the selected items
 * become "Group1" (then "Group2", …) of a grouped field named "Region2"
 * that sits just outside the field; the other items stay themselves. A
 * second Group Selection on the field adds a group to the same grouped field.
 */
export function withGroupSelection(
  pivot: PivotDefinition,
  field: number,
  items: readonly CellScalar[],
  headers: readonly string[],
): PivotDefinition {
  if (items.length === 0 || groupOf(pivot, field) !== undefined) return pivot;
  const groups = [...(pivot.groups ?? [])];
  const existing = groups.findIndex((group) => group.field === field && "items" in group);
  const selected = new Set(items);
  if (existing >= 0) {
    const group = groups[existing];
    if (group === undefined || !("items" in group)) return pivot;
    const named = group.items
      .map((entry) => ({ ...entry, items: entry.items.filter((item) => !selected.has(item)) }))
      .filter((entry) => entry.items.length > 0);
    const name = next_name(
      "Group",
      1,
      named.map((entry) => entry.name),
    );
    groups[existing] = { ...group, items: [...named, { name, items: [...items] }] };
    return { ...pivot, groups };
  }
  const caption = headers[field] ?? "";
  const names = [...headers, ...groups.flatMap((group) => (group.name ? [group.name] : []))];
  const added: PivotFieldGroup = {
    field,
    name: next_name(caption, 2, names),
    items: [{ name: "Group1", items: [...items] }],
  };
  const grouped = PIVOT_GROUP_FIELD_BASE + groups.length;
  const place = axis_of(pivot, new Set([field]));
  const next: PivotDefinition = { ...pivot, groups: [...groups, added] };
  if (place === null) return next;
  const axis = [...pivot[place.axis]];
  axis.splice(place.at, 0, grouped);
  return { ...next, [place.axis]: axis };
}

/** Excel's refusal of a calculated field's name that another field has. */
export const CALCULATED_NAME_TAKEN = "PivotTable field name already exists.";

/**
 * Insert Calculated Field › Add or Modify: a calculated field named `name`
 * with `formula`. A new one is also added to the values, summed, as Excel
 * adds "Sum of Field1"; an existing one (same name, any case) takes the
 * new formula.
 */
export function withCalculatedField(
  pivot: PivotDefinition,
  name: string,
  formula: string,
): PivotDefinition {
  const fields = [...(pivot.calculatedFields ?? [])];
  const at = fields.findIndex((field) => field.name.toLowerCase() === name.toLowerCase());
  if (at >= 0) {
    fields[at] = { name: fields[at]?.name ?? name, formula };
    return { ...pivot, calculatedFields: fields };
  }
  fields.push({ name, formula });
  return {
    ...pivot,
    calculatedFields: fields,
    values: [
      ...pivot.values,
      { field: PIVOT_CALCULATED_FIELD_BASE + fields.length - 1, aggregation: "SUM" },
    ],
  };
}

/**
 * Insert Calculated Field › Delete: the calculated field named `name` and
 * its value fields leave; later calculated fields, value filters and value
 * sorts are renumbered.
 */
export function withoutCalculatedField(pivot: PivotDefinition, name: string): PivotDefinition {
  const fields = pivot.calculatedFields ?? [];
  const at = fields.findIndex((field) => field.name.toLowerCase() === name.toLowerCase());
  if (at < 0) return pivot;
  const own = PIVOT_CALCULATED_FIELD_BASE + at;
  const value_index: (number | null)[] = [];
  let kept = 0;
  const values = pivot.values.flatMap((value): PivotValueField[] => {
    const gone = "field" in value && value.field === own;
    value_index.push(gone ? null : kept++);
    if (gone) return [];
    return "field" in value && value.field > own ? [{ ...value, field: value.field - 1 }] : [value];
  });
  const next: PivotDefinition = {
    ...pivot,
    values,
    calculatedFields: fields.filter((_, index) => index !== at),
  };
  if (next.calculatedFields?.length === 0) delete next.calculatedFields;
  if (pivot.valueFilters) {
    next.valueFilters = pivot.valueFilters.flatMap((filter) => {
      const value = value_index[filter.valueField];
      return value === null || value === undefined ? [] : [{ ...filter, valueField: value }];
    });
  }
  if (pivot.sort) {
    next.sort = pivot.sort.map((sort): PivotSort => {
      if (!sort.byValue) return sort;
      const value = value_index[sort.byValue.value];
      if (value !== null && value !== undefined) {
        return { ...sort, byValue: { ...sort.byValue, value } };
      }
      const { byValue: _gone, ...by_label } = sort;
      return by_label;
    });
  }
  return next;
}

/** A field name as a calculated field's formula writes it: bare when one word, else quoted. */
export function formulaFieldName(name: string): string {
  return /^[A-Za-z_][A-Za-z0-9_.]*$/.test(name) ? name : `'${name.replaceAll("'", "''")}'`;
}

/** What the Sort (field) dialog sets: Manual, or Ascending or Descending by the labels or a value field. */
export type FieldSort =
  | { readonly order: "manual" }
  | { readonly order: "ascending" | "descending"; readonly by: "labels" | number };

/** The sort a field has now, as the Sort (field) dialog shows it. */
export function fieldSortOf(
  pivot: PivotDefinition,
  axis: "rows" | "columns",
  field: number,
): FieldSort {
  const sort = pivot.sort?.find((entry) => entry.axis === axis && entry.field === field);
  if (sort === undefined) return { order: "ascending", by: "labels" };
  return {
    order: sort.descending ? "descending" : "ascending",
    by: sort.byValue ? sort.byValue.value : "labels",
  };
}

/**
 * The pivot with field `field`'s sort set as the Sort (field) dialog or a
 * value cell's Sort command chooses. `column` names the other axis's items
 * whose values sort the field; absent sorts by the Grand Total.
 */
export function withFieldSort(
  pivot: PivotDefinition,
  axis: "rows" | "columns",
  field: number,
  choice: FieldSort,
  column?: readonly CellScalar[],
): PivotDefinition {
  const sort = (pivot.sort ?? []).filter((entry) => entry.axis !== axis || entry.field !== field);
  if (choice.order !== "manual") {
    const descending = choice.order === "descending";
    if (choice.by === "labels") {
      if (descending) sort.push({ axis, field, descending });
    } else {
      sort.push({
        axis,
        field,
        descending,
        byValue: {
          value: choice.by,
          ...(column === undefined || column.length === 0 ? {} : { column: [...column] }),
        },
      });
    }
  }
  const next: PivotDefinition = { ...pivot, sort };
  if (sort.length === 0) delete next.sort;
  return next;
}
