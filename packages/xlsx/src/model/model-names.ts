/** The names and types of a data model, by which a pivot over it names what it shows. */

/** The types that make a difference for a pivot. */
export type ModelColumnType = "text" | "wholeNumber" | "decimalNumber" | "date" | "boolean";

export interface ModelNameColumn {
  readonly name: string;
  /** The stable ID of its table column or calculated column. Absent if only Excel's model has it. */
  readonly id?: string;
  readonly type: ModelColumnType;
}

/** How an implicit measure aggregates its column, as Excel's annotation names it. */
export type ModelAggregation = "Sum" | "Count" | "Average" | "Min" | "Max";

/**
 * A measure Excel creates when a pivot over the model summarizes a column,
 * such as Sum of Amount: hidden from the field list, marked implicit.
 */
export interface ModelImplicitMeasure {
  readonly name: string;
  readonly table: number;
  readonly column: number;
  readonly aggregation: ModelAggregation;
}

/** Tables and columns are named by their positions. */
export interface ModelNames {
  readonly tables: readonly {
    readonly name: string;
    readonly columns: readonly ModelNameColumn[];
  }[];
  readonly relationships: readonly {
    /** Many side. */
    readonly fromTable: number;
    readonly toTable: number;
    /** Whether filters follow it. */
    readonly active: boolean;
  }[];
  readonly measures: readonly { readonly name: string; readonly table: number }[];
  /** In Excel's own model, all it has: a pivot can name others only if `takesMeasures` is set. */
  readonly implicitMeasures?: readonly ModelImplicitMeasure[];
  readonly takesMeasures?: boolean;
}

/** The DAX function of each implicit aggregation. */
export const AGGREGATION_FUNCTIONS: Readonly<Record<ModelAggregation, string>> = {
  Sum: "SUM",
  Count: "COUNTA",
  Average: "AVERAGE",
  Min: "MIN",
  Max: "MAX",
};
