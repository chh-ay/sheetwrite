// A `pivotArea` names cells of a PivotTable by a value field and items. Excel
// uses it to say what a sort by value sorts by, and which series of a
// PivotChart a format belongs to.

import type { CellScalar, PivotDefinition, PivotSort } from "@sheetwrite/core";

/** Σ Values among the fields of a `pivotArea`: -2 as an unsignedInt. */
export const VALUES_REFERENCE = "4294967294";

/** Where the parts of a definition are in the PivotTable that is written. */
export interface PivotAreaFields {
  /** The data field of a value field; undefined for a measure or a missing one. */
  dataIndex(value: number): number | undefined;
  /** The cache field of a definition's field. */
  cacheOf(field: number): number;
  /** The position of `item` among the items of a definition's field, or -1. */
  position(field: number, item: CellScalar): number;
}

function reference_xml(field: string | number, position: number): string {
  return `<reference field="${field}" count="1" selected="0"><x v="${position}"/></reference>`;
}

/** The references of data field `data` at `items` of `fields`, outermost first. */
export function areaReferencesXml(
  data: number,
  fields: readonly number[],
  items: readonly CellScalar[],
  { cacheOf, position }: PivotAreaFields,
): string {
  const references = [
    reference_xml(VALUES_REFERENCE, data),
    ...items.map((item, at) => {
      const field = fields[at] ?? -1;
      return reference_xml(cacheOf(field), position(field, item));
    }),
  ];
  return `<references count="${references.length}">${references.join("")}</references>`;
}

/** A sort by value names its data field, then the items of the other axis's fields. */
export function sortScopeXml(
  pivot: PivotDefinition,
  sort: PivotSort | undefined,
  areas: PivotAreaFields,
): string {
  if (!sort?.byValue) return "";
  const { value, column = [] } = sort.byValue;
  const other = sort.axis === "rows" ? pivot.columns : pivot.rows;
  const references = areaReferencesXml(areas.dataIndex(value) ?? 0, other, column, areas);
  return `<autoSortScope><pivotArea dataOnly="0" outline="0" fieldPosition="0">${references}</pivotArea></autoSortScope>`;
}
