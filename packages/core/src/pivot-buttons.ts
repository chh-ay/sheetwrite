// Excel's PivotTable field buttons in a pivot's header cells: "Row Labels"
// and "Column Labels" in a compact layout, each field's caption in an outline
// or tabular one, and each report filter's selection. The engine lays the
// captions out (`header_cell` in `pivot/layout.rs`); this finds the same
// cells. Their dropdown is `pivot-dropdown.ts`. Excel's +/- buttons sit
// before an outer item's label, at the label's compact indent.

import type { PivotStatusRecord } from "./store/pivot-status.js";
import type { PivotDefinition, PivotLayout } from "./types/pivot.js";

/**
 * One of Excel's +/- buttons: before the label of an item whose field has
 * inner fields, which expands or collapses the item.
 */
export interface PivotExpandButton {
  /** The pivot's ID. */
  readonly pivot: string;
  /** The label cell, in sheet rows and columns of the pivot's sheet. */
  readonly row: number;
  readonly col: number;
  /** Whether the item's inner items are hidden: the button shows +. */
  readonly collapsed: boolean;
  /** The label's indent, in levels: where the button starts in its cell. */
  readonly indent: number;
}

/** One field button of a pivot's header. */
export interface PivotFieldButton {
  /** The pivot's ID. */
  readonly pivot: string;
  /** The header cell, in sheet rows and columns of the pivot's sheet. */
  readonly row: number;
  readonly col: number;
  /** The report filter rows' buttons are `"filters"`: each lists its field's items. */
  readonly axis: "rows" | "columns" | "filters";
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

/** The caption of a report filter that leaves every row in, as the engine writes it. */
const ALL_ITEMS = "(All)";

/**
 * The field buttons of each computed pivot: `status(index)` is the engine's
 * record of `pivots[index]`, and `cell` reads an output cell's value. Each
 * report filter row has a button on its selection, Excel's page field
 * dropdown, which shows the filter glyph only when the selection is not
 * "(All)". Row buttons sit in the last header row above the label columns;
 * column buttons in the first header row below the report filters, from
 * the first value column. Hidden field headers hide the row and column
 * buttons, as Excel's Field Headers toggle does. A pivot that shows an
 * error, or no computed header, has none.
 */
export function pivotFieldButtons(
  pivots: readonly PivotDefinition[],
  status: (index: number) => PivotStatusRecord | null,
  cell: (row: number, col: number) => unknown,
): PivotFieldButton[] {
  const buttons: PivotFieldButton[] = [];
  for (const [index, pivot] of pivots.entries()) {
    const record = status(index);
    if (!record || record.error !== 0 || record.headerRows === 0) continue;
    const button = (
      axis: PivotFieldButton["axis"],
      row: number,
      col: number,
      fields: readonly number[],
    ): void => {
      if (col >= record.col + record.cols) return;
      const filtered =
        axis === "filters"
          ? cell(row, col) !== ALL_ITEMS
          : fields.some((field) => pivotFieldFiltered(pivot, field));
      buttons.push({ pivot: pivot.id, row, col, axis, fields, filtered });
    };

    const pages = (pivot.filters ?? []).filter(
      (filter) => !pivot.rows.includes(filter.field) && !pivot.columns.includes(filter.field),
    );
    for (const [page, filter] of pages.entries()) {
      button("filters", record.row + page, record.col + 1, [filter.field]);
    }
    if (pivot.showFieldHeaders === false) continue;

    // Outline and tabular form give each field its own column and caption.
    const compact = (pivot.layout ?? "compact") === "compact";
    const last_header = record.row + record.headerRows - 1;
    if (pivot.rows.length > 0 && record.labelCols > 0) {
      if (compact) {
        button("rows", last_header, record.col, pivot.rows);
      } else {
        for (const [level, field] of pivot.rows.entries()) {
          button("rows", last_header, record.col + level, [field]);
        }
      }
    }
    const first_value = record.col + record.labelCols;
    const caption_row = record.row + record.pageRows;
    if (!compact) {
      for (const [level, field] of pivot.columns.entries()) {
        button("columns", caption_row, first_value + level, [field]);
      }
    } else if (pivot.columns.length > 0) {
      button("columns", caption_row, first_value, pivot.columns);
    }
  }
  return buttons;
}

/**
 * The label column and compact indent level of row field `depth` (from 1):
 * a field follows a compact field in its column, one level further in.
 */
export function pivotLabelPlace(
  pivot: PivotDefinition,
  depth: number,
): { column: number; level: number } {
  let column = 0;
  let level = 0;
  for (let index = 1; index < depth; index += 1) {
    if (pivotRowForm(pivot, index - 1) === "compact") level += 1;
    else {
      column += 1;
      level = 0;
    }
  }
  return { column, level };
}

/** The form of row field `index`: its own, else the pivot's, else compact. */
export function pivotRowForm(pivot: PivotDefinition, index: number): PivotLayout {
  return (
    pivot.fields?.find((entry) => entry.field === pivot.rows[index])?.layout ??
    pivot.layout ??
    "compact"
  );
}

/**
 * The compact indent, in levels, before the label of an item of row field
 * `depth` (from 1): where its +/- button starts.
 */
export function pivotLabelIndent(pivot: PivotDefinition, depth: number): number {
  return pivotLabelPlace(pivot, depth).level * (pivot.compactIndent ?? 1);
}
