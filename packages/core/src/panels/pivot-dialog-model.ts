// The edits the PivotTable Analyze and Design tabs and the pivot dialogs make,
// as plain data: each takes a definition and returns the next one, which
// the caller commits with ONE `setPivot` (see pivot-update.ts).

import type { CellScalar } from "../types/cell.js";
import type { Range, SheetId } from "../types/coordinates.js";
import type {
  PivotAggregation,
  PivotDefinition,
  PivotResultView,
  PivotSource,
  PivotValueField,
} from "../types/pivot.js";
import { AGGREGATION_LABELS } from "./pivot-model.js";

/** Excel's refusal of a custom name that a source field or another field of the pivot has. */
export const FIELD_NAME_TAKEN = "PivotTable field name already exists.";

/** Excel's refusal of a blank field name, or of a source whose header row has a blank. */
export const BAD_FIELD_NAME =
  "The PivotTable field name is not valid. To create a PivotTable report, you must use data that is organized as a list with labeled columns. If you are changing the name of a PivotTable field, you must type a new name for the field.";

/** Excel keeps PivotTable names, and the names its dialogs take, to 255 characters. */
export const MAX_PIVOT_NAME = 255;

/**
 * Excel's check of a new name for pivot `id`: null when it may take `name`,
 * else Excel's message. A name has one character or more, and no other
 * PivotTable on the same sheet, among `sheetPivots`, has it.
 */
export function pivotNameProblem(
  sheetPivots: readonly PivotDefinition[],
  id: string,
  name: string,
): string | null {
  if (name.trim() === "" || name.length > MAX_PIVOT_NAME) return "PivotTable name is not valid.";
  const wanted = name.toLowerCase();
  return sheetPivots.some((pivot) => pivot.id !== id && pivot.name.toLowerCase() === wanted)
    ? "A PivotTable report with that name already exists on the destination sheet."
    : null;
}

/** Excel's caption of value field `value`: its custom name, else "Sum of Revenue". */
export function valueCaption(
  value: PivotValueField,
  headers: readonly string[],
  measureName: (id: string) => string,
): string {
  if (value.name !== undefined) return value.name;
  if ("measure" in value) return measureName(value.measure);
  const label = AGGREGATION_LABELS.find(([key]) => key === value.aggregation)?.[1] ?? "";
  return `${label} of ${headers[value.field] ?? ""}`;
}

/**
 * Excel's check of a custom name for value field `index`: null when it may
 * take `name`, else the message. Excel compares without case, and refuses
 * the name of any source field and the caption of any other value field.
 */
export function valueNameProblem(
  pivot: PivotDefinition,
  index: number,
  name: string,
  headers: readonly string[],
  measureName: (id: string) => string,
): string | null {
  const wanted = name.toLowerCase();
  const taken = [
    ...headers,
    ...pivot.values
      .filter((_, position) => position !== index)
      .map((value) => valueCaption(value, headers, measureName)),
  ];
  return taken.some((other) => other.toLowerCase() === wanted) ? FIELD_NAME_TAKEN : null;
}

/** What Value Field Settings sets: absent `name` and `numberFormat` restore Excel's defaults. */
export interface ValueFieldSettings {
  readonly name?: string;
  readonly numberFormat?: string;
  /** Ignored for a measure, which has its own formula. */
  readonly aggregation?: PivotAggregation;
}

/** The pivot with value field `index` set to `settings`; its other members stay. */
export function withValueSettings(
  pivot: PivotDefinition,
  index: number,
  settings: ValueFieldSettings,
): PivotDefinition {
  return {
    ...pivot,
    values: pivot.values.map((value, position) => {
      if (position !== index) return value;
      const { name: _name, numberFormat: _format, ...rest } = value;
      const summarized: PivotValueField =
        "field" in rest ? { ...rest, aggregation: settings.aggregation ?? rest.aggregation } : rest;
      return {
        ...summarized,
        ...(settings.name === undefined ? {} : { name: settings.name }),
        ...(settings.numberFormat === undefined ? {} : { numberFormat: settings.numberFormat }),
      };
    }),
  };
}

/** Design › Grand Totals, by Excel's menu: which totals show. */
export type GrandTotals = "off" | "on" | "rows" | "columns";

/**
 * The pivot with Excel's Grand Totals choice. Excel's totals "for rows" are
 * the total of each row, the Grand Total column (`columnTotals`); its totals
 * "for columns" are the Grand Total row (`rowTotals`).
 */
export function withGrandTotals(pivot: PivotDefinition, choice: GrandTotals): PivotDefinition {
  return {
    ...pivot,
    columnTotals: choice === "on" || choice === "rows",
    rowTotals: choice === "on" || choice === "columns",
  };
}

/** Analyze › Clear › Clear All: every field leaves the pivot; its name, place and options stay. */
export function clearedPivot(pivot: PivotDefinition): PivotDefinition {
  const { filters: _filters, sort: _sort, ...rest } = pivot;
  return { ...rest, rows: [], columns: [], values: [] };
}

/**
 * Analyze › Clear › Clear Filters: the filters of the row and column fields
 * go, and each field in the Filters area stays there showing (All).
 */
export function withoutFilters(
  pivot: PivotDefinition,
  distinctValues: (field: number) => CellScalar[],
): PivotDefinition {
  const axis = new Set([...pivot.rows, ...pivot.columns]);
  const filters = (pivot.filters ?? [])
    .filter((filter) => !axis.has(filter.field))
    .map((filter) => ({ field: filter.field, values: distinctValues(filter.field) }));
  const { filters: _filters, ...rest } = pivot;
  return filters.length === 0 ? rest : { ...rest, filters };
}

/**
 * The pivot over `source`, whose fields are named `headers`, keeping each
 * field by its name as Excel's Change Data Source does: a field whose name
 * the new source lacks leaves the pivot, with its sort and filter.
 */
export function withSource(
  pivot: PivotDefinition,
  source: PivotSource,
  oldHeaders: readonly string[],
  headers: readonly string[],
): PivotDefinition {
  const index_of = new Map<string, number>();
  headers.forEach((header, index) => {
    const key = header.toLowerCase();
    if (!index_of.has(key)) index_of.set(key, index);
  });
  const moved = (field: number): number | undefined => {
    const header = oldHeaders[field];
    return header === undefined ? undefined : index_of.get(header.toLowerCase());
  };
  const kept = (fields: readonly number[]): number[] =>
    fields.flatMap((field) => {
      const next = moved(field);
      return next === undefined ? [] : [next];
    });

  const values = pivot.values.flatMap((value): PivotValueField[] => {
    if (!("field" in value)) return [value];
    const field = moved(value.field);
    return field === undefined ? [] : [{ ...value, field }];
  });
  const filters = (pivot.filters ?? []).flatMap((filter) => {
    const field = moved(filter.field);
    return field === undefined ? [] : [{ ...filter, field }];
  });
  const sort = (pivot.sort ?? []).flatMap((entry) => {
    const field = moved(entry.field);
    return field === undefined ? [] : [{ ...entry, field }];
  });
  const { filters: _filters, sort: _sort, ...rest } = pivot;
  return {
    ...rest,
    source,
    rows: kept(pivot.rows),
    columns: kept(pivot.columns),
    values,
    ...(filters.length > 0 ? { filters } : {}),
    ...(sort.length > 0 ? { sort } : {}),
  };
}

/** Analyze › Select: the parts of a pivot's output Excel's menu selects. */
export type PivotPart = "labelsAndValues" | "values" | "labels" | "entire";

/**
 * The ranges of `part` of an output laid out as `result` shows it on
 * `sheet`; empty when the output has no such cells.
 */
export function pivotPartRanges(
  result: PivotResultView,
  sheet: SheetId,
  part: PivotPart,
): Range[] {
  const top = result.anchor.row;
  const left = result.anchor.col;
  const bottom = top + result.rows - 1;
  const right = left + result.cols - 1;
  const body_top = top + result.headerRows;
  const body_left = left + result.labelCols;
  const rect = (r0: number, c0: number, r1: number, c1: number): Range[] =>
    r0 > r1 || c0 > c1 ? [] : [{ sheet, start: { row: r0, col: c0 }, end: { row: r1, col: c1 } }];

  switch (part) {
    // Without report filter cells above the pivot, Labels and Values is the whole output.
    case "entire":
    case "labelsAndValues":
      return rect(top, left, bottom, right);
    case "values":
      return rect(body_top, body_left, bottom, right);
    case "labels":
      return [
        ...rect(top, body_left, body_top - 1, right),
        ...rect(body_top, left, bottom, body_left - 1),
      ];
  }
}
