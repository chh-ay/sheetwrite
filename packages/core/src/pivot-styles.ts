/**
 * Excel's default PivotTable style, PivotStyleLight16, drawn from the grid's
 * theme. Excel gives every new PivotTable this style so a pivot is easy to
 * spot: an Accent 1 "Lighter 80%" header row with a line under it, bold
 * subtotal rows, a bold Grand Total row with the same fill and a line over
 * it, and a bold Grand Total column. The PivotTable Style Options turn the
 * row and column headers off and the bands on
 * (https://support.microsoft.com/en-us/office/design-the-layout-and-format-of-a-pivottable-a9600265-95bf-4900-868e-641133c05a80).
 * Compact form indents each row field one level more than the one before
 * it in their shared column, Excel's "Indent row labels when in compact
 * form" (`compactIndent` characters a level, one by default); outline and
 * tabular fields start a column of their own. Report filter rows stay plain
 * (https://support.microsoft.com/en-us/office/pivottable-options-27c02eb7-27de-4b3f-9677-c48e3fe7637b).
 */

import { OFFICE_ACCENT_1, type StyledRegion, themeTint } from "./region-styles.js";
import type { PivotStyleLayout } from "./store/pivot-status.js";
import type { CellStyle } from "./types/cell.js";
import type { SheetId } from "./types/coordinates.js";
import type { PivotDefinition } from "./types/pivot.js";
import type { Theme } from "./types/render.js";

/** The tints of Accent 1 that PivotStyleLight16 draws in: Lighter 80% fills, Lighter 40% lines. */
const FILL_TINT = 0.8;
const LINE_TINT = 0.4;

/** One cell's place in a pivot, as bits, so equal places share one style. */
const HEADER = 1;
const HEADER_EDGE = 2;
const GRAND_TOTAL_ROW = 4;
const SUBTOTAL_ROW = 8;
const GRAND_TOTAL_COLUMN = 16;
const BAND = 32;
/** The compact indent level sits above the place bits. */
const INDENT_SHIFT = 6;

/** Where a pivot's output is and how many header rows and label columns it has. */
export interface PivotOutputShape {
  readonly rows: number;
  readonly cols: number;
  readonly headerRows: number;
  readonly labelCols: number;
  /** The report filter rows above the header, and the blank row below them. */
  readonly pageRows: number;
}

/**
 * The label column and compact indent level of row field `depth` (from 1):
 * a field follows a compact field in its column, one level further in.
 */
function label_place(pivot: PivotDefinition, depth: number): { column: number; level: number } {
  const form = (index: number) =>
    pivot.fields?.find((entry) => entry.field === pivot.rows[index])?.layout ??
    pivot.layout ??
    "compact";
  let column = 0;
  let level = 0;
  for (let index = 1; index < depth; index += 1) {
    if (form(index - 1) === "compact") level += 1;
    else {
      column += 1;
      level = 0;
    }
  }
  return { column, level };
}

/**
 * The compact indent, in levels, before the label of an item of row field
 * `depth` (from 1): where its +/- button starts.
 */
export function pivotLabelIndent(pivot: PivotDefinition, depth: number): number {
  return label_place(pivot, depth).level * (pivot.compactIndent ?? 1);
}

/**
 * The place of output cell (`row`, `col`) of `pivot`, as bits with the
 * compact indent level above `INDENT_SHIFT`. `depth` is the axis depth of
 * the cell's data row, as `pivotRowDepths` reports it: 0 for the Grand Total
 * row, `n` for a group of the `n`th row field. With `button` true the cell
 * shows a +/- button before its label, which moves the label one level in,
 * as Excel's does, so an inner item's label starts where its outer item's
 * does. Excel's None style (a style without a name) keeps only the indent.
 */
export function pivotCellPlace(
  pivot: PivotDefinition,
  shape: PivotOutputShape,
  row: number,
  col: number,
  depth: number | undefined,
  button = false,
): number {
  const { style } = pivot;
  const styled = style === undefined || style.name !== undefined;
  const data_row = row - shape.headerRows;
  let place = button ? 1 << INDENT_SHIFT : 0;

  if (data_row < 0) {
    if (row >= shape.pageRows && styled && style?.columnHeaders !== false) {
      place |= HEADER;
      if (data_row === -1) place |= HEADER_EDGE;
    }
    return place;
  }

  if (col < shape.labelCols && depth !== undefined && depth > 1) {
    const { column, level } = label_place(pivot, depth);
    if (col === column) place += (level * (pivot.compactIndent ?? 1)) << INDENT_SHIFT;
  }
  if (!styled) return place;

  if (depth === 0) place |= GRAND_TOTAL_ROW;
  else if (depth !== undefined && depth < pivot.rows.length && style?.rowHeaders !== false) {
    place |= SUBTOTAL_ROW;
  }

  const value_col = col - shape.labelCols;
  const value_slots = Math.max(1, pivot.values.length);
  if (
    value_col >= 0 &&
    pivot.columns.length > 0 &&
    pivot.columnTotals !== false &&
    col >= shape.cols - value_slots
  ) {
    place |= GRAND_TOTAL_COLUMN;
  }

  const banded =
    depth !== 0 &&
    ((style?.bandedRows === true && data_row % 2 === 0) ||
      (style?.bandedColumns === true && value_col >= 0 && value_col % 2 === 0));
  if (banded) place |= BAND;
  return place;
}

/** The style of a cell at `place` in `theme`, or null for a plain cell. */
function place_style(place: number, theme: Theme): CellStyle | null {
  if (place === 0) return null;

  const style: CellStyle = {};
  const fill = themeTint(OFFICE_ACCENT_1, theme, FILL_TINT);
  const line = { color: themeTint(OFFICE_ACCENT_1, theme, LINE_TINT) };
  if (place & BAND) style.backgroundColor = fill;
  if (place & (HEADER | GRAND_TOTAL_ROW)) {
    style.backgroundColor = fill;
    style.bold = true;
  }
  if (place & (SUBTOTAL_ROW | GRAND_TOTAL_COLUMN)) style.bold = true;
  if (place & HEADER_EDGE) style.border = { bottom: line };
  if (place & GRAND_TOTAL_ROW) style.border = { top: line };

  const indent = place >> INDENT_SHIFT;
  if (indent > 0) style.indent = indent;
  return style;
}

/** The region `layout` draws in `theme`. */
export function pivotRegion(sheet: SheetId, layout: PivotStyleLayout, theme: Theme): StyledRegion {
  const { pivot, shape } = layout;
  const styles = new Map<number, CellStyle | null>();
  return {
    range: {
      sheet,
      start: { row: layout.row, col: layout.col },
      end: { row: layout.row + shape.rows - 1, col: layout.col + shape.cols - 1 },
    },
    styleAt(row, col) {
      const depth = row < shape.headerRows ? undefined : layout.depthAt(row - shape.headerRows);
      const place = pivotCellPlace(pivot, shape, row, col, depth, layout.buttonAt(row, col));
      let style = styles.get(place);
      if (style === undefined) {
        style = place_style(place, theme);
        styles.set(place, style);
      }
      return style;
    },
  };
}

/** The class names of a cell at `place` in a dashboard's pivot table, in the same style. */
export function pivotPlaceClasses(place: number): string[] {
  const classes: string[] = [];
  if (place & HEADER) classes.push("sheetwrite-pivot-header");
  if (place & HEADER_EDGE) classes.push("sheetwrite-pivot-header-edge");
  if (place & GRAND_TOTAL_ROW) classes.push("sheetwrite-pivot-grand-total");
  if (place & (SUBTOTAL_ROW | GRAND_TOTAL_COLUMN)) classes.push("sheetwrite-pivot-total");
  if (place & BAND) classes.push("sheetwrite-pivot-band");
  return classes;
}

/** The compact indent level of a cell at `place`. */
export function pivotPlaceIndent(place: number): number {
  return place >> INDENT_SHIFT;
}
