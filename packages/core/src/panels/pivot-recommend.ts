// Excel's Recommended PivotTables, simply: from what each source column
// holds, a few layouts that summarise a number by a category, as Excel's
// dialog offers them ("Sum of Revenue by Region"). A column of text or dates
// with few distinct items is a category; a column of other numbers is a
// measure. Without a measure, the rows of each category are counted.

import type { PivotValueField } from "../types/pivot.js";

/** What a source column holds, read from its data rows. */
export interface RecommendField {
  /** Source field index. */
  readonly index: number;
  readonly header: string;
  readonly kind: "number" | "date" | "text";
  /** Distinct values among its data rows. */
  readonly distinct: number;
}

/** One suggested layout and Excel's caption for it. */
export interface Recommendation {
  readonly title: string;
  readonly rows: number[];
  readonly columns: number[];
  readonly values: PivotValueField[];
}

/** Excel's dialog lists a handful; more is a list to read, not a choice. */
const MAX_RECOMMENDATIONS = 6;
/** A category groups rows: one item per row, or hundreds of them, summarises nothing. */
const MAX_CATEGORY_ITEMS = 100;
/** Categories and measures tried; the most useful come first. */
const MAX_CATEGORIES = 3;
const MAX_MEASURES = 2;

/** The layouts to offer for a source whose columns are `fields`, best first. */
export function recommendPivots(
  fields: readonly RecommendField[],
  dataRows: number,
): Recommendation[] {
  const categories = fields
    .filter(
      (field) =>
        field.kind !== "number" &&
        field.distinct >= 2 &&
        field.distinct <= MAX_CATEGORY_ITEMS &&
        field.distinct < dataRows,
    )
    .sort((left, right) => left.distinct - right.distinct)
    .slice(0, MAX_CATEGORIES);
  const measures = fields.filter((field) => field.kind === "number").slice(0, MAX_MEASURES);

  const found: Recommendation[] = [];
  const sum = (measure: RecommendField): PivotValueField => ({
    field: measure.index,
    aggregation: "SUM",
  });
  for (const measure of measures) {
    for (const category of categories) {
      found.push({
        title: `Sum of ${measure.header} by ${category.header}`,
        rows: [category.index],
        columns: [],
        values: [sum(measure)],
      });
    }
  }
  const [first, second] = categories;
  const [measure] = measures;
  if (first !== undefined && second !== undefined && measure !== undefined) {
    found.push({
      title: `Sum of ${measure.header} by ${first.header} and ${second.header}`,
      rows: [first.index],
      columns: [second.index],
      values: [sum(measure)],
    });
  }
  for (const category of categories) {
    found.push({
      title: `Count of ${category.header} by ${category.header}`,
      rows: [category.index],
      columns: [],
      values: [{ field: category.index, aggregation: "COUNTA" }],
    });
  }
  return found.slice(0, MAX_RECOMMENDATIONS);
}
