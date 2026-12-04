// Excel's PivotTable field buttons in a pivot's header cells: "Row Labels"
// and "Column Labels" in a compact layout, each field's caption in a tabular
// one. The engine lays the captions out (`header_cell` in `pivot.rs`); this
// finds the same cells. Their dropdown is `pivot-dropdown.ts`.

import type { PivotStatusRecord } from "./store/pivot-status.js";
import type { PivotDefinition } from "./types/pivot.js";

/** One field button of a pivot's header. */
export interface PivotFieldButton {
  /** The pivot's ID. */
  readonly pivot: string;
  /** The header cell, in sheet rows and columns of the pivot's sheet. */
  readonly row: number;
  readonly col: number;
  readonly axis: "rows" | "columns";
  /**
   * The source fields the dropdown offers, outermost first: every field of
   * its axis for a compact "Row Labels" or "Column Labels", else its one.
   */
  readonly fields: readonly number[];
  /** Whether a filter of one of `fields` hides items, which the button's glyph shows. */
  readonly filtered: boolean;
}

/** Whether a keep-list, date, label or value filter of `pivot` names `field`. */
export function pivotFieldFiltered(pivot: PivotDefinition, field: number): boolean {
  return (
    (pivot.filters?.some((filter) => filter.field === field) ?? false) ||
    (pivot.labelFilters?.some((filter) => filter.field === field) ?? false) ||
    (pivot.dateFilters?.some((filter) => filter.field === field) ?? false) ||
    (pivot.valueFilters?.some((filter) => filter.field === field) ?? false)
  );
}

/**
 * The field buttons of each computed pivot: `status(index)` is the engine's
 * record of `pivots[index]`. Row buttons sit in the last header row above
 * the label columns; column buttons in the first header row from the first
 * value column. A pivot that shows an error, or no computed header, has none.
 */
export function pivotFieldButtons(
  pivots: readonly PivotDefinition[],
  status: (index: number) => PivotStatusRecord | null,
): PivotFieldButton[] {
  const buttons: PivotFieldButton[] = [];
  for (const [index, pivot] of pivots.entries()) {
    const record = status(index);
    if (!record || record.error !== 0 || record.headerRows === 0) continue;
    const tabular = pivot.layout === "tabular";
    const button = (
      axis: "rows" | "columns",
      row: number,
      col: number,
      fields: readonly number[],
    ): void => {
      if (col >= record.col + record.cols) return;
      const filtered = fields.some((field) => pivotFieldFiltered(pivot, field));
      buttons.push({ pivot: pivot.id, row, col, axis, fields, filtered });
    };

    const last_header = record.row + record.headerRows - 1;
    if (pivot.rows.length > 0 && record.labelCols > 0) {
      if (tabular) {
        for (const [level, field] of pivot.rows.entries()) {
          button("rows", last_header, record.col + level, [field]);
        }
      } else {
        button("rows", last_header, record.col, pivot.rows);
      }
    }
    const first_value = record.col + record.labelCols;
    if (tabular) {
      for (const [level, field] of pivot.columns.entries()) {
        button("columns", record.row, first_value + level, [field]);
      }
    } else if (pivot.columns.length > 0) {
      button("columns", record.row, first_value, pivot.columns);
    }
  }
  return buttons;
}
