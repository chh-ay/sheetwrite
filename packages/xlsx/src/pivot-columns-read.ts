// The data columns of a PivotTable as its file lays them out (`colItems`),
// which are the series of its PivotChart.

import type { CellScalar } from "@sheetwrite/core";

import { type ChartedPivot, type ColumnItem, pivotSeriesKeys } from "./pivot-chart-source.js";
import { type XmlElement, xmlAttribute, xmlChild, xmlChildren } from "./xml.js";

/** The entries of `colItems` from left to right. */
function column_items(table: XmlElement): ColumnItem[] {
  return xmlChildren(xmlChild(table, "colItems") ?? table, "i").map((entry) => ({
    repeated: Number(xmlAttribute(entry, "r") ?? 0),
    positions: xmlChildren(entry, "x").map((position) => Number(xmlAttribute(position, "v") ?? 0)),
    value: Number(xmlAttribute(entry, "i") ?? 0),
    total: (xmlAttribute(entry, "t") ?? "data") !== "data",
  }));
}

/**
 * The series of a PivotChart over `table`, in order. `column_fields` are its
 * `colFields`, where a negative field is Σ Values, and `item_at` gives a
 * field's item at a position.
 */
export function readPivotSeries(
  table: XmlElement,
  column_fields: readonly number[],
  item_at: (field: number, position: number) => CellScalar | undefined,
): ChartedPivot["series"] {
  const fields = column_fields.map((field) => (field < 0 ? null : field));
  return pivotSeriesKeys(column_items(table), fields, item_at);
}
