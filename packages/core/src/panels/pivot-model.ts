// Field-list edits of a pivot definition, as plain data. Each function returns
// the next definition, which the field list commits with ONE `setPivot`.

import type { ModelTableColumns } from "../data-model.js";
import { PIVOT_CALCULATED_FIELD_BASE, PIVOT_GROUP_FIELD_BASE } from "../pivot-calculations.js";
import type { CellScalar } from "../types/cell.js";
import type { TableColumnRef, TableRelationship } from "../types/data-model.js";
import type {
  PivotAggregation,
  PivotDefinition,
  PivotFieldType,
  PivotSource,
} from "../types/pivot.js";

/** The four areas of the field list, in the order Excel shows them. */
export type PivotArea = "filters" | "columns" | "rows" | "values";

export const PIVOT_AREAS: readonly (readonly [PivotArea, string])[] = [
  ["filters", "Filters"],
  ["columns", "Columns"],
  ["rows", "Rows"],
  ["values", "Values"],
];

/** Excel's names for the areas in its Add to and Move to menu entries, in its menu order. */
export const AREA_MENU_NAMES: readonly (readonly [PivotArea, string])[] = [
  ["filters", "Report Filter"],
  ["rows", "Row Labels"],
  ["columns", "Column Labels"],
  ["values", "Values"],
];

/**
 * What the field list knows of a source field: the engine's type, or `date`
 * for a number field whose column holds dates.
 */
export type PivotFieldKind = PivotFieldType | "date";

/** One entry of an area, by its position in that area's list. */
export interface PivotPlacement {
  readonly area: PivotArea;
  readonly index: number;
}

/** Most keep-list values a filter may hold; the pivot validator's bound. */
export const MAX_FILTER_VALUES = 10_000;

/**
 * The caption of field `field` of `pivot`, as Excel names it in the field
 * list: `header` names a source field; a grouped field takes its own name,
 * else Excel's default ("Months (Date)", the field's own name for number
 * ranges, "Region2" for a Group Selection); a calculated field its name.
 */
export function pivotFieldCaption(
  pivot: PivotDefinition,
  field: number,
  header: (source: number) => string,
): string {
  if (field >= PIVOT_CALCULATED_FIELD_BASE) {
    return pivot.calculatedFields?.[field - PIVOT_CALCULATED_FIELD_BASE]?.name ?? header(field);
  }
  const group = pivot.groups?.[field - PIVOT_GROUP_FIELD_BASE];
  if (field < PIVOT_GROUP_FIELD_BASE || group === undefined) return header(field);
  if (group.name !== undefined) return group.name;
  const base = header(group.field);
  if ("dates" in group) {
    const part = group.dates.by;
    return `${part.charAt(0).toUpperCase()}${part.slice(1)} (${base})`;
  }
  return "numbers" in group ? base : `${base}2`;
}

/** One field of the field list: the field it ticks and places, and the source field it reads. */
export interface ListedField {
  readonly field: number;
  readonly source: number;
}

/**
 * The fields Excel's field list shows for `pivot`: each of `sources`, then
 * each grouped field, such as `Months (Date)`, in the order the cache holds
 * them. A date or number grouping captioned as its source field, which is off
 * every area, is written onto that field's own cache field (Group Field on
 * numbers), so Excel lists one field and the source's entry stands for both.
 */
export function listedFields(
  pivot: PivotDefinition,
  sources: readonly number[],
  header: (source: number) => string,
): ListedField[] {
  const placed = new Set(PIVOT_AREAS.flatMap(([area]) => areaFields(pivot, area)));
  const own = new Map<number, number>();
  const grouped: ListedField[] = [];
  for (const [index, group] of (pivot.groups ?? []).entries()) {
    const field = PIVOT_GROUP_FIELD_BASE + index;
    const is_own =
      !("items" in group) &&
      !placed.has(group.field) &&
      !own.has(group.field) &&
      pivotFieldCaption(pivot, field, header) === header(group.field);
    if (is_own) own.set(group.field, field);
    else grouped.push({ field, source: group.field });
  }
  return [...sources.map((source) => ({ field: own.get(source) ?? source, source })), ...grouped];
}

/** The source fields of one area, in area order; a measure value shows as `-1`. */
export function areaFields(pivot: PivotDefinition, area: PivotArea): number[] {
  switch (area) {
    case "rows":
      return [...pivot.rows];
    case "columns":
      return [...pivot.columns];
    case "values":
      return pivot.values.map((value) => ("field" in value ? value.field : -1));
    case "filters":
      return (pivot.filters ?? []).map((filter) => filter.field);
  }
}

/** Excel's default: numbers are summed, everything else (dates too) is counted. */
export function defaultAggregation(kind: PivotFieldKind | undefined): PivotAggregation {
  return kind === "number" ? "SUM" : "COUNTA";
}

/** Where Excel puts a ticked field: numbers in Values, text, dates and the rest in Rows. */
export function defaultArea(kind: PivotFieldKind | undefined): "rows" | "values" {
  return kind === "number" ? "values" : "rows";
}

function insert_at<T>(list: readonly T[], at: number | undefined, entry: T): T[] {
  const next = [...list];
  next.splice(at === undefined ? next.length : Math.max(0, Math.min(at, next.length)), 0, entry);
  return next;
}

function without_index<T>(list: readonly T[], index: number): T[] {
  return list.filter((_, position) => position !== index);
}

/** Sort keys may only name fields that group their axis. */
function prune_sort(pivot: PivotDefinition): PivotDefinition {
  if (pivot.sort === undefined) return pivot;
  const sort = pivot.sort.filter((entry) =>
    (entry.axis === "rows" ? pivot.rows : pivot.columns).includes(entry.field),
  );
  return { ...pivot, sort };
}

/**
 * What a moved field brings to its new area: a value field keeps its
 * settings, a filter its keep-list. A measure value has no source field, so
 * its `field` is -1 and it can only move inside Values.
 */
interface MovedField {
  readonly field: number;
  readonly value?: PivotDefinition["values"][number];
  readonly filterValues?: CellScalar[];
}

function remove_placement(
  pivot: PivotDefinition,
  { area, index }: PivotPlacement,
): [PivotDefinition, MovedField | null] {
  switch (area) {
    case "rows": {
      const field = pivot.rows[index];
      if (field === undefined) return [pivot, null];
      return [{ ...pivot, rows: without_index(pivot.rows, index) }, { field }];
    }
    case "columns": {
      const field = pivot.columns[index];
      if (field === undefined) return [pivot, null];
      return [{ ...pivot, columns: without_index(pivot.columns, index) }, { field }];
    }
    case "values": {
      const value = pivot.values[index];
      if (value === undefined) return [pivot, null];
      return [
        { ...pivot, values: without_index(pivot.values, index) },
        { field: "field" in value ? value.field : -1, value },
      ];
    }
    case "filters": {
      const filters = pivot.filters ?? [];
      const filter = filters[index];
      if (filter === undefined) return [pivot, null];
      return [
        { ...pivot, filters: without_index(filters, index) },
        { field: filter.field, filterValues: filter.values },
      ];
    }
  }
}

/** The facts about the moved field that a new placement needs. */
export interface FieldFacts {
  /** Kind of the field, which picks the default aggregation. */
  readonly type: PivotFieldKind | undefined;
  /** Distinct values of the field, for a new filter that keeps every row. */
  readonly distinctValues: () => CellScalar[];
}

/**
 * Put `field` into `to` at index `at` (the end when omitted). With `from`, the
 * entry leaves its old place first, so a move inside one area reorders it.
 * A field groups at most one axis, so a field moved to Rows leaves Columns
 * and the other way around. A field has at most one filter. A measure value
 * stays in Values: moving it elsewhere returns `pivot` unchanged.
 */
export function placeField(
  pivot: PivotDefinition,
  field: number,
  to: PivotArea,
  facts: FieldFacts,
  from: PivotPlacement | null = null,
  at?: number,
): PivotDefinition {
  let next = pivot;
  let moved: MovedField = { field };
  if (from !== null) {
    const [removed, entry] = remove_placement(pivot, from);
    if (entry === null || (entry.field < 0 && to !== "values")) return pivot;
    next = removed;
    moved = entry;
  }

  switch (to) {
    case "rows":
    case "columns": {
      const rows = next.rows.filter((candidate) => candidate !== field);
      const columns = next.columns.filter((candidate) => candidate !== field);
      next =
        to === "rows"
          ? { ...next, rows: insert_at(rows, at, field), columns }
          : { ...next, rows, columns: insert_at(columns, at, field) };
      break;
    }
    case "values": {
      const value = moved.value ?? { field, aggregation: defaultAggregation(facts.type) };
      next = { ...next, values: insert_at(next.values, at, value) };
      break;
    }
    case "filters": {
      const filters = (next.filters ?? []).filter((filter) => filter.field !== field);
      const values = moved.filterValues ?? facts.distinctValues();
      next = { ...next, filters: insert_at(filters, at, { field, values }) };
      break;
    }
  }
  return prune_sort(next);
}

/** Remove one entry from its area, and the sort keys that named it. */
export function removeField(pivot: PivotDefinition, placement: PivotPlacement): PivotDefinition {
  const [next, entry] = remove_placement(pivot, placement);
  return entry === null ? pivot : prune_sort(next);
}

/** Remove `field` from every area, as unticking it in Excel's field list does. */
export function removeFieldEverywhere(pivot: PivotDefinition, field: number): PivotDefinition {
  return prune_sort({
    ...pivot,
    rows: pivot.rows.filter((candidate) => candidate !== field),
    columns: pivot.columns.filter((candidate) => candidate !== field),
    values: pivot.values.filter((value) => !("field" in value) || value.field !== field),
    filters: (pivot.filters ?? []).filter((filter) => filter.field !== field),
  });
}

/** `pivot` with value field `index` captioned `name`; undefined restores the default caption. */
export function setValueName(
  pivot: PivotDefinition,
  index: number,
  name: string | undefined,
): PivotDefinition {
  return {
    ...pivot,
    values: pivot.values.map((value, position) => {
      if (position !== index) return value;
      const next = { ...value };
      if (name === undefined) delete next.name;
      else next.name = name;
      return next;
    }),
  };
}

export function setAggregation(
  pivot: PivotDefinition,
  index: number,
  aggregation: PivotAggregation,
): PivotDefinition {
  return {
    ...pivot,
    values: pivot.values.map((value, position) =>
      position === index && "field" in value ? { ...value, aggregation } : value,
    ),
  };
}

/** Ascending order is the default, so only a descending field keeps a sort key. */
export function setSortOrder(
  pivot: PivotDefinition,
  axis: "rows" | "columns",
  field: number,
  descending: boolean,
): PivotDefinition {
  const sort = (pivot.sort ?? []).filter((entry) => entry.axis !== axis || entry.field !== field);
  if (descending) sort.push({ axis, field, descending });
  return { ...pivot, sort };
}

export function isDescending(
  pivot: PivotDefinition,
  axis: "rows" | "columns",
  field: number,
): boolean {
  return (pivot.sort ?? []).some(
    (entry) => entry.axis === axis && entry.field === field && entry.descending,
  );
}

/** Replace the keep-list of the filter at `index`. */
export function setFilterValues(
  pivot: PivotDefinition,
  index: number,
  values: CellScalar[],
): PivotDefinition {
  return {
    ...pivot,
    filters: (pivot.filters ?? []).map((filter, position) =>
      position === index ? { ...filter, values } : filter,
    ),
  };
}

/** The base table of a table or model source; a range source has none. */
export function baseTable(source: PivotSource): string | undefined {
  if (source.invalid || "range" in source) return undefined;
  return "model" in source ? source.model.table : source.table;
}

/**
 * Tables that `base` reaches by following relationships from the many side
 * to the one side, nearest first; the tables a model pivot can read beside
 * its base table.
 */
export function relatedTables<T extends ModelTableColumns>(
  base: string,
  tables: readonly T[],
  relationships: readonly TableRelationship[],
): T[] {
  const reached = [base];
  for (let next = 0; next < reached.length; next++) {
    for (const relationship of relationships) {
      const to = relationship.to.table;
      if (relationship.from.table === reached[next] && !reached.includes(to)) reached.push(to);
    }
  }
  return reached.slice(1).flatMap((id) => tables.filter((table) => table.id === id));
}

/**
 * The model source of `pivot`: its own, or one over its table with the
 * table's columns as fields in order, so field indices stay the same. Null
 * for a range source.
 */
function model_source_of(
  pivot: PivotDefinition,
  tables: readonly ModelTableColumns[],
): { table: string; fields: TableColumnRef[] } | null {
  const source = pivot.source;
  if (source.invalid || "range" in source) return null;
  if ("model" in source) {
    return {
      table: source.model.table,
      fields: source.model.fields.map((field) => ({ ...field })),
    };
  }
  const base = tables.find((candidate) => candidate.id === source.table);
  if (base === undefined) return null;
  return {
    table: base.id,
    fields: base.columns.map((entry) => ({ table: base.id, column: entry.id })),
  };
}

/**
 * `pivot` reading `column` of `table`, and that column's field index. A
 * table source becomes a model source whose first fields are the base
 * table's columns in order, so every field index in use keeps its meaning.
 */
export function withModelField(
  pivot: PivotDefinition,
  tables: readonly ModelTableColumns[],
  column: TableColumnRef,
): { pivot: PivotDefinition; field: number } | null {
  const model = model_source_of(pivot, tables);
  if (model === null) return null;
  const fields = model.fields;

  const found = fields.findIndex(
    (field) => field.table === column.table && field.column === column.column,
  );
  if (found < 0) fields.push({ ...column });
  return {
    pivot: { ...pivot, source: { model: { table: model.table, fields } } },
    field: found < 0 ? fields.length - 1 : found,
  };
}

/**
 * The field indices of `levels` in `pivot`'s source, outermost first, or
 * null while one is not a field of it.
 */
function level_fields(
  pivot: PivotDefinition,
  tables: readonly ModelTableColumns[],
  levels: readonly TableColumnRef[],
): number[] | null {
  const model = model_source_of(pivot, tables);
  if (model === null) return null;
  const fields: number[] = [];
  for (const level of levels) {
    const field = model.fields.findIndex(
      (candidate) => candidate.table === level.table && candidate.column === level.column,
    );
    if (field < 0) return null;
    fields.push(field);
  }
  return fields;
}

/**
 * The axis whose fields hold `levels` side by side in their order, as a
 * hierarchy's levels sit once it is added; null when no axis does.
 */
export function hierarchyAxis(
  pivot: PivotDefinition,
  tables: readonly ModelTableColumns[],
  levels: readonly TableColumnRef[],
): "rows" | "columns" | null {
  const fields = level_fields(pivot, tables, levels);
  if (fields === null || fields.length === 0) return null;
  for (const axis of ["rows", "columns"] as const) {
    const placed = pivot[axis];
    const start = placed.indexOf(fields[0] ?? -1);
    if (start >= 0 && fields.every((field, index) => placed[start + index] === field)) return axis;
  }
  return null;
}

/**
 * `pivot` with a hierarchy's `levels` as the last fields of `axis`,
 * outermost first, each placed as a ticked field is. A table source becomes
 * a model source in the same change. Null for a range source.
 */
export function withHierarchyLevels(
  pivot: PivotDefinition,
  tables: readonly ModelTableColumns[],
  levels: readonly TableColumnRef[],
  axis: "rows" | "columns",
): PivotDefinition | null {
  let next = pivot;
  for (const level of levels) {
    const added = withModelField(next, tables, level);
    if (added === null) return null;
    // An axis reads neither facts: they serve Values and Filters.
    next = placeField(added.pivot, added.field, axis, { type: "text", distinctValues: () => [] });
  }
  return next;
}

/** `pivot` without the fields of a hierarchy's `levels` anywhere. */
export function withoutHierarchyLevels(
  pivot: PivotDefinition,
  tables: readonly ModelTableColumns[],
  levels: readonly TableColumnRef[],
): PivotDefinition {
  const fields = level_fields(pivot, tables, levels) ?? [];
  return fields.reduce((next, field) => removeFieldEverywhere(next, field), pivot);
}

/**
 * `pivot` with measure `id` added as its last value field. A table source
 * becomes a model source in the same change, as measures need one. Null for
 * a range source or a measure the pivot already shows.
 */
export function withMeasureValue(
  pivot: PivotDefinition,
  tables: readonly ModelTableColumns[],
  id: string,
): PivotDefinition | null {
  if (pivot.values.some((value) => "measure" in value && value.measure === id)) return null;
  const model = model_source_of(pivot, tables);
  if (model === null) return null;
  return { ...pivot, source: { model }, values: [...pivot.values, { measure: id }] };
}

/** The type the field list shows for a field with these distinct values. */
export function valuesType(values: readonly CellScalar[]): PivotFieldType {
  const kinds = new Set(
    values.filter((value) => value !== null && value !== "").map((value) => typeof value),
  );
  if (kinds.size === 0) return "blank";
  if (kinds.size > 1) return "mixed";
  return kinds.has("number") ? "number" : kinds.has("boolean") ? "boolean" : "text";
}

/** The first `PivotTableN` name and `pivot-N` ID that no pivot in the workbook uses. */
export function nextPivotIdentity(pivots: readonly PivotDefinition[]): {
  id: string;
  name: string;
} {
  const ids = new Set(pivots.map((pivot) => pivot.id));
  const names = new Set(pivots.map((pivot) => pivot.name));
  let number = pivots.length + 1;
  while (ids.has(`pivot-${number}`) || names.has(`PivotTable${number}`)) number += 1;
  return { id: `pivot-${number}`, name: `PivotTable${number}` };
}

/** Sort order of filter values: numbers, then text, then logicals, then blank. */
export function compareScalars(a: CellScalar, b: CellScalar): number {
  const rank = (value: CellScalar): number =>
    typeof value === "number"
      ? 0
      : typeof value === "string"
        ? 1
        : typeof value === "boolean"
          ? 2
          : 3;
  const by_rank = rank(a) - rank(b);
  if (by_rank !== 0) return by_rank;
  if (typeof a === "number" && typeof b === "number") return a - b;
  if (typeof a === "string" && typeof b === "string") return a.localeCompare(b);
  return Number(a) - Number(b);
}

/** The label of a filter or slicer value; a blank shows as "(blank)", as in Excel. */
export function scalarLabel(value: CellScalar): string {
  return value === null || value === "" ? "(blank)" : String(value);
}
