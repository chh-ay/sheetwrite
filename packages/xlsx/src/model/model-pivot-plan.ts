/*
 * Which model pivots export writes as native OLAP pivots, and the implicit
 * measures they need. A pivot uses features an OLAP pivot written without
 * items cannot carry, it stays in Sheetwrite metadata with its current
 * output as cells, as before, and the export says why.
 */

import type { CellScalar, PivotDefinition, WorkbookSnapshot } from "@sheetwrite/core";

import {
  heldValues,
  type ModelAggregation,
  type ModelImplicitMeasure,
  type ModelNames,
} from "./item-data.js";
import type { ModelPivot, ModelPivotField, ModelPivotValue } from "./model-pivot.js";

/** Definition properties an OLAP model pivot writes; any other one keeps the pivot in metadata. */
const WRITTEN_PROPERTIES = new Set([
  "id",
  "name",
  "source",
  "anchor",
  "rows",
  "columns",
  "values",
  "filters",
  "style",
  "rowTotals",
  "columnTotals",
  "valuesOnRows",
  "savedOutput",
  // Only as false: an OLAP pivot written without items shows no subtotals.
  "subtotals",
]);

/**
 * The implicit measure each pivot summary makes, with Excel's caption prefix
 * and the `subtotal` Excel writes on its data field (none for a sum).
 */
export const IMPLICIT_MEASURES: Readonly<
  Partial<Record<string, { aggregation: ModelAggregation; prefix: string; subtotal?: string }>>
> = {
  SUM: { aggregation: "Sum", prefix: "Sum of" },
  AVERAGE: { aggregation: "Average", prefix: "Average of", subtotal: "average" },
  MIN: { aggregation: "Min", prefix: "Min of", subtotal: "min" },
  MAX: { aggregation: "Max", prefix: "Max of", subtotal: "max" },
  // A pivot's Count counts the cells that are not blank, which DAX's COUNTA does.
  COUNTA: { aggregation: "Count", prefix: "Count of", subtotal: "count" },
};

/** The model pivots of a workbook and the implicit measures they add to the model. */
export interface ModelPivotPlan {
  readonly implicitMeasures: readonly ModelImplicitMeasure[];
  /** Each model pivot by ID: resolved, or why it stays in metadata. */
  readonly pivots: ReadonlyMap<string, ModelPivot | string>;
}

/** Keys compare as the model compares them: text without case. */
function key_of(value: CellScalar): string {
  if (value === null) return "blank";
  return typeof value === "string" ? `s${value.toLowerCase()}` : `${typeof value}${String(value)}`;
}

/** Resolves one model pivot against the model, collecting the implicit measures it needs. */
class PivotResolver {
  readonly implicit: ModelImplicitMeasure[] = [];
  private readonly taken = new Set<string>();

  constructor(
    private readonly model: ModelNames,
    private readonly positions: ReadonlyMap<string, number>,
    private readonly measureNames: ReadonlyMap<string, string>,
  ) {
    for (const measure of model.measures) this.taken.add(measure.name.toLowerCase());
    for (const table of model.tables) {
      for (const column of table.columns) this.taken.add(column.name.toLowerCase());
    }
  }

  /** A field by stable table and column IDs: a worksheet table column or a calculated column. */
  private field(reference: { table: string; column: string }): ModelPivotField | string {
    const table = this.positions.get(reference.table);
    const column =
      table === undefined
        ? -1
        : (this.model.tables[table]?.columns.findIndex((entry) => entry.id === reference.column) ??
          -1);
    if (table === undefined || column < 0) return "it names a column outside the data model";
    return { table, column };
  }

  /** The implicit measure for a summary of `field`, made once per column and summary. */
  private implicit_measure(field: ModelPivotField, aggregation: string): string | undefined {
    const kind = IMPLICIT_MEASURES[aggregation];
    const column = this.model.tables[field.table]?.columns[field.column];
    if (kind === undefined || column === undefined) return undefined;
    const numeric = column.type === "wholeNumber" || column.type === "decimalNumber";
    const dated =
      column.type === "date" && (kind.aggregation === "Min" || kind.aggregation === "Max");
    if (!numeric && !dated && kind.aggregation !== "Count") return undefined;
    const same = (measure: ModelImplicitMeasure) =>
      measure.table === field.table &&
      measure.column === field.column &&
      measure.aggregation === kind.aggregation;
    const existing = this.implicit.find(same);
    if (existing) return existing.name;
    if (this.model.implicitMeasures) {
      const in_model = this.model.implicitMeasures.find(same);
      if (in_model) this.implicit.push(in_model);
      return in_model?.name;
    }
    // Excel numbers a caption another name already has: Sum of Amount 2.
    let name = `${kind.prefix} ${column.name}`;
    for (let suffix = 2; this.taken.has(name.toLowerCase()); suffix++) {
      name = `${kind.prefix} ${column.name} ${suffix}`;
    }
    this.taken.add(name.toLowerCase());
    this.implicit.push({
      name,
      table: field.table,
      column: field.column,
      aggregation: kind.aggregation,
    });
    return name;
  }

  resolve(pivot: PivotDefinition): ModelPivot | string {
    if (!("model" in pivot.source) || pivot.source.invalid) return "its source is missing";
    for (const key of Object.keys(pivot)) {
      if (!WRITTEN_PROPERTIES.has(key))
        return `an Excel data model pivot does not carry its ${key}`;
    }
    if (pivot.subtotals !== undefined && pivot.subtotals !== false) {
      return "an Excel data model pivot does not carry its subtotals";
    }
    const fields: ModelPivotField[] = [];
    for (const reference of pivot.source.model.fields) {
      const field = this.field(reference);
      if (typeof field === "string") return field;
      fields.push(field);
    }
    const values: ModelPivotValue[] = [];
    for (const value of pivot.values) {
      if (value.numberFormat !== undefined) return "a value has its own number format";
      if ("measure" in value) {
        const name = this.measureNames.get(value.measure);
        if (name === undefined) return "a value names a measure the data model lacks";
        values.push({
          measure: name,
          implicit: false,
          captions: [value.name || name],
          ...(value.name ? { caption: value.name } : {}),
        });
        continue;
      }
      if (value.showValuesAs !== undefined) return "a value shows its values as a calculation";
      const field = fields[value.field];
      const measure = field && this.implicit_measure(field, value.aggregation);
      const column = field && this.model.tables[field.table]?.columns[field.column];
      if (measure === undefined || !column) {
        return this.model.implicitMeasures && column
          ? `Excel's data model has no ${value.aggregation} of ${column.name}`
          : `a value summarizes a column by ${value.aggregation}`;
      }
      // Sheetwrite and Excel caption a summary alike: Sum of Amount. Sheetwrite's
      // GETPIVOTDATA also takes the column's name.
      const kind = IMPLICIT_MEASURES[value.aggregation];
      const caption = value.name || `${kind?.prefix ?? ""} ${column.name}`;
      values.push({
        measure,
        implicit: true,
        caption,
        captions: [caption, column.name],
        ...(kind?.subtotal === undefined ? {} : { subtotal: kind.subtotal }),
      });
    }
    const filters = this.filters(pivot, fields);
    if (typeof filters === "string") return filters;
    return { pivot, fields, values, ...filters };
  }

  /**
   * The filters as an OLAP pivot names them. A report filter (a field
   * outside the rows and columns) that keeps every item shows all, else the
   * items it keeps; a row or column field keeps its items by a manual
   * filter. Excel names an item as a member by its text or number.
   */
  private filters(
    pivot: PivotDefinition,
    fields: readonly ModelPivotField[],
  ): Pick<ModelPivot, "pages" | "kept"> | string {
    const pages = new Map<number, readonly (string | number)[] | undefined>();
    const kept = new Map<number, readonly (string | number)[]>();
    for (const filter of pivot.filters ?? []) {
      const field = fields[filter.field];
      const column = field && this.model.tables[field.table]?.columns[field.column];
      if (!column) return "a filter names a column outside the data model";
      const on_axis = pivot.rows.includes(filter.field) || pivot.columns.includes(filter.field);
      const all = new Set(heldValues(column).map(key_of));
      const keys = new Set(filter.values.map(key_of));
      if (keys.size === all.size && [...all].every((key) => keys.has(key))) {
        if (!on_axis) pages.set(filter.field, undefined);
        continue;
      }
      const items: (string | number)[] = [];
      for (const value of filter.values) {
        if (column.type === "date" || (typeof value !== "string" && typeof value !== "number")) {
          return "a filter keeps an item Excel's data model pivot cannot name";
        }
        items.push(value);
      }
      if (on_axis) kept.set(filter.field, items);
      else pages.set(filter.field, items);
    }
    return { pages, kept };
  }
}

/** The model pivots of `snapshot` against `model`. */
export function planModelPivots(
  snapshot: WorkbookSnapshot,
  model: ModelNames,
  positions: ReadonlyMap<string, number>,
): ModelPivotPlan {
  const measure_names = new Map(
    (snapshot.workbook.dataModel?.measures ?? []).map((measure) => [measure.id, measure.name]),
  );
  const resolver = new PivotResolver(model, positions, measure_names);
  const pivots = new Map<string, ModelPivot | string>();
  for (const sheet of snapshot.sheets) {
    if (sheet.kind === "dashboard") continue;
    for (const pivot of sheet.pivots ?? []) {
      if ("model" in pivot.source) pivots.set(pivot.id, resolver.resolve(pivot));
    }
  }
  return { implicitMeasures: resolver.implicit, pivots };
}
