// Which pivot a PivotChart in a workbook shows, and which of the pivot's items
// each of its series stands for. This works on names and values, not on XML,
// so it stays with the pivots when the XML readers change.

import type { CellScalar, ChartPivotSeries, PivotDefinition } from "@sheetwrite/core";

/** The items of the column fields, outermost first, and the value field that one series shows. */
export type PivotSeriesKey = Required<Pick<ChartPivotSeries, "items" | "value">>;

/** A pivot of the workbook that a PivotChart can show. */
export interface ChartedPivot {
  /** The name of the pivot's sheet. */
  readonly sheet: string;
  readonly pivot: PivotDefinition;
  /**
   * The pivot's data columns without totals as the file lays them out, which
   * are the series of its PivotChart in order; undefined for a column whose
   * items the file does not say.
   */
  readonly series: readonly (PivotSeriesKey | undefined)[];
}

/** One entry of a PivotTable's column items, with positions into its fields' items. */
export interface ColumnItem {
  /** How many leading positions the entry takes from the entry before it. */
  readonly repeated: number;
  readonly positions: readonly number[];
  /** The entry's value field. */
  readonly value: number;
  /** A subtotal, grand total or blank column. */
  readonly total: boolean;
}

/**
 * The series that `entries` stand for. `fields` are the fields on the column
 * axis, with `null` at the place of Σ Values, and `item_at` gives a field's
 * item at a position.
 */
export function pivotSeriesKeys(
  entries: readonly ColumnItem[],
  fields: readonly (number | null)[],
  item_at: (field: number, position: number) => CellScalar | undefined,
): (PivotSeriesKey | undefined)[] {
  const keys: (PivotSeriesKey | undefined)[] = [];
  let positions: number[] = [];

  for (const entry of entries) {
    positions = [...positions.slice(0, entry.repeated), ...entry.positions];
    if (entry.total) continue;

    const items: CellScalar[] = [];
    let known = true;
    for (const [index, field] of fields.entries()) {
      if (field === null) continue;
      const item = item_at(field, positions[index] ?? 0);
      if (item === undefined) known = false;
      else items.push(item);
    }
    keys.push(known ? { items, value: entry.value } : undefined);
  }

  return keys;
}

/**
 * The pivot that `name`, a PivotChart's source such as
 * `[Sales.xlsx]Report!PivotTable1`, names. Excel writes the workbook's own file
 * name in the brackets and keeps an old one after a rename, so the brackets say
 * nothing about where the pivot is. Names compare without case, as in Excel.
 */
export function chartedPivot(
  name: string,
  pivots: readonly ChartedPivot[],
): ChartedPivot | undefined {
  // Sheet names may hold "!", so the whole text is compared instead of split.
  const wanted = name.toLowerCase();
  return pivots.find(({ sheet, pivot }) => {
    const own = `${sheet}!${pivot.name}`.toLowerCase();
    return wanted === own || (wanted.startsWith("[") && wanted.endsWith(`]${own}`));
  });
}
