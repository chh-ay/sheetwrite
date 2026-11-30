// Chart definitions that Insert › Chart and the Chart panel build, as plain
// data, so the rules are tested without a DOM.

import { MAX_CHART_POINTS, MAX_CHART_SERIES } from "../chart-definition.js";
import { scanColumnValues, scanRowValues } from "../data-window-reads.js";
import { numberFormatDateKind } from "../general-entry.js";
import { cellRange, normalizedRange } from "../store/ranges.js";
import type { CellScalar } from "../types/cell.js";
import type { ChartAnchor, ChartDefinition, ChartKind, ChartSeries } from "../types/chart.js";
import type { Range, Selection, SheetId } from "../types/coordinates.js";
import type { Sheet } from "../types/document.js";
import type { PivotValueField } from "../types/pivot.js";
import type { Store } from "../types/store.js";
import { AGGREGATION_LABELS } from "./pivot-model.js";

/** Size of a new chart in CSS pixels; Excel's default chart is 5 by 3 inches. */
export const DEFAULT_CHART_WIDTH = 480;
export const DEFAULT_CHART_HEIGHT = 288;

/** The sheet facts a selection resolves against. */
interface SheetSize {
  readonly id: SheetId;
  readonly rowCount: number;
  readonly columns: { readonly length: number };
}

/**
 * The rectangle a command acts on: a cell, a range, a whole row or column
 * clipped to the sheet, or the first rectangle of a multi-range selection.
 */
export function selectionRange(
  selection: Selection | null,
  sheets: readonly SheetSize[],
): Range | null {
  if (selection === null) return null;
  switch (selection.kind) {
    case "cell":
      return cellRange(selection.addr);
    case "range":
      return normalizedRange(selection.range);
    case "multi": {
      const first = selection.ranges[0];
      return first === undefined ? null : selectionRange({ kind: "range", range: first }, sheets);
    }
    case "row":
    case "column": {
      const sheet = sheets.find((candidate) => candidate.id === selection.sheet);
      if (sheet === undefined || sheet.rowCount === 0 || sheet.columns.length === 0) return null;
      return selection.kind === "row"
        ? {
            sheet: sheet.id,
            start: { row: selection.row, col: 0 },
            end: { row: selection.row, col: sheet.columns.length - 1 },
          }
        : {
            sheet: sheet.id,
            start: { row: 0, col: selection.col },
            end: { row: sheet.rowCount - 1, col: selection.col },
          };
    }
  }
}

/** The first `chart-N` ID that no chart on the sheet uses. */
export function nextChartId(charts: readonly ChartDefinition[]): string {
  const used = new Set(charts.map((chart) => chart.id));
  let number = charts.length + 1;
  while (used.has(`chart-${number}`)) number += 1;
  return `chart-${number}`;
}

/**
 * What a source cell is to chart inference: blank, a label (text, or a number
 * shown as a date) or a value (any other number, or a logical).
 */
export type ChartSourceCell = "blank" | "label" | "value";

/**
 * A chart of `range` (column by default), split into labels and values as
 * Excel splits a selection when it inserts a chart:
 * - the leading columns whose cells below the first row are labels (blank
 *   cells allowed) are label columns, and the first row is a label row when
 *   its cells right of them are all labels. Numbers under a text header, such
 *   as years, stay a series. A blank top-left cell makes the first row and
 *   the first column labels whatever they hold. At least one column of values
 *   stays.
 * - The rest are the values. Excel puts their longer side on the category
 *   axis: with more rows than columns each column is a series, named by its
 *   cell in the label row, over the categories in the label columns (one
 *   level per column); otherwise each row is a series, named by its cells in
 *   the label columns, over the categories in the label row.
 * The chart sits to the right of the range, at the default size. Pie and
 * doughnut charts keep every series, and the renderer draws the first.
 */
export function chartFromRange(
  range: Range,
  read: (row: number, col: number) => ChartSourceCell,
  id: string,
  columnCount: number,
  kind: ChartKind = "column",
): ChartDefinition {
  const { start, end } = range;
  const has_rows = end.row > start.row;
  const blank_corner = has_rows && end.col > start.col && read(start.row, start.col) === "blank";

  // A chart reads at most MAX_CHART_POINTS cells per series, so the scan of a
  // whole-column selection stops there too. A one-row range has only its corner.
  const first_scanned = has_rows ? start.row + 1 : start.row;
  const last_scanned = Math.min(end.row, start.row + MAX_CHART_POINTS);
  const is_label_column = (col: number): boolean => {
    let has_label = false;
    for (let row = first_scanned; row <= last_scanned; row++) {
      const cell = read(row, col);
      if (cell === "value") return false;
      if (cell === "label") has_label = true;
    }
    return has_label;
  };
  let first_value_col = blank_corner ? start.col + 1 : start.col;
  while (first_value_col < end.col && is_label_column(first_value_col)) first_value_col += 1;
  const has_label_columns = first_value_col > start.col;

  let label_row = has_rows;
  for (let col = first_value_col; col <= end.col && label_row && !blank_corner; col++) {
    label_row = read(start.row, col) === "label";
  }
  const first_value_row = label_row ? start.row + 1 : start.row;

  const cells = (from_row: number, from_col: number, to_row: number, to_col: number): Range => ({
    sheet: range.sheet,
    start: { row: from_row, col: from_col },
    end: { row: to_row, col: to_col },
  });
  const last_label_col = first_value_col - 1;
  const series: ChartSeries[] = [];
  if (end.row - first_value_row > end.col - first_value_col) {
    for (let col = first_value_col; col <= end.col; col++) {
      const entry: ChartSeries = { values: cells(first_value_row, col, end.row, col) };
      if (label_row) entry.nameRange = cells(start.row, col, start.row, col);
      if (has_label_columns) {
        entry.categories = cells(first_value_row, start.col, end.row, last_label_col);
      }
      series.push(entry);
    }
  } else {
    for (let row = first_value_row; row <= end.row; row++) {
      const entry: ChartSeries = { values: cells(row, first_value_col, row, end.col) };
      if (has_label_columns) entry.nameRange = cells(row, start.col, row, last_label_col);
      if (label_row) entry.categories = cells(start.row, first_value_col, start.row, end.col);
      series.push(entry);
    }
  }

  const anchor: ChartAnchor = {
    row: start.row,
    col: Math.min(end.col + 1, columnCount - 1),
    offsetX: 0,
    offsetY: 0,
    width: DEFAULT_CHART_WIDTH,
    height: DEFAULT_CHART_HEIGHT,
  };
  return { id, kind, anchor, series };
}

/**
 * Reader over the cells that {@link chartFromRange} inspects: the first row,
 * and each column it asks for up to `MAX_CHART_POINTS` rows below that row,
 * each read in bulk once. A number is a label when it shows as a date: its
 * column is a date column, or its format (the cell's own, else its column's,
 * the precedence the grid paints with) shows a date.
 */
export function chartSourceReader(
  store: Store,
  sheet: Pick<Sheet, "id" | "columns">,
  range: Range,
): (row: number, col: number) => ChartSourceCell {
  const { start, end } = range;
  const kind_of = (
    value: CellScalar,
    own_format: string | undefined,
    col: number,
  ): ChartSourceCell => {
    if (value === null || value === "") return "blank";
    if (typeof value === "string") return "label";
    if (typeof value === "boolean") return "value";
    const column = sheet.columns[col];
    const format = own_format ?? column?.cellStyle?.numberFormat ?? column?.numberFormat;
    return column?.type === "date" || numberFormatDateKind(format) === "date" ? "label" : "value";
  };

  const header: ChartSourceCell[] = [];
  const header_span = { sheet: sheet.id, row: start.row, startCol: start.col, endCol: end.col };
  scanRowValues(store, header_span, (value, own_format) => {
    header.push(kind_of(value, own_format, start.col + header.length));
    return true;
  });

  const first_row = start.row + 1;
  const last_row = Math.min(end.row, start.row + MAX_CHART_POINTS);
  const columns = new Map<number, ChartSourceCell[]>();
  const column_of = (col: number): ChartSourceCell[] => {
    const read = columns.get(col);
    if (read !== undefined) return read;

    const cells: ChartSourceCell[] = [];
    const span = { sheet: sheet.id, col, startRow: first_row, endRow: last_row };
    scanColumnValues(store, span, (value, own_format) => {
      cells.push(kind_of(value, own_format, col));
      return true;
    });
    columns.set(col, cells);
    return cells;
  };

  return (row, col) =>
    row === start.row
      ? (header[col - start.col] ?? "blank")
      : (column_of(col)[row - first_row] ?? "blank");
}

/**
 * The caption of each value field of a pivot, in order, as the Field List
 * shows it: the value's own name, its measure's name, or "Sum of Field".
 */
export function pivotValueCaptions(
  values: readonly PivotValueField[],
  fieldName: (field: number) => string,
  measureName: (id: string) => string | undefined,
): string[] {
  return values.map((value) => {
    if (value.name !== undefined) return value.name;
    if ("measure" in value) return measureName(value.measure) ?? value.measure;
    const aggregation = AGGREGATION_LABELS.find(([key]) => key === value.aggregation)?.[1];
    return `${aggregation ?? value.aggregation} of ${fieldName(value.field)}`;
  });
}

/** Whether `chart` plots pivot value `slot`; without `pivotValues` it plots every value. */
export function plotsPivotValue(chart: ChartDefinition, slot: number): boolean {
  return chart.pivotValues === undefined || chart.pivotValues.includes(slot);
}

/**
 * `chart`, over a pivot with `count` value fields, with value `slot` plotted
 * or not. Null when that leaves no value plotted, or when `slot` cannot be
 * listed. Plotting every value drops `pivotValues`, the default.
 */
export function withPivotValue(
  chart: ChartDefinition,
  count: number,
  slot: number,
  plotted: boolean,
): ChartDefinition | null {
  if (slot >= MAX_CHART_SERIES) return null;
  const all = Array.from({ length: Math.min(count, MAX_CHART_SERIES) }, (_, index) => index);
  const current = chart.pivotValues ?? all;
  const next = plotted
    ? [...new Set([...current, slot])].sort((left, right) => left - right)
    : current.filter((candidate) => candidate !== slot);
  if (next.length === 0) return null;

  const { pivotValues: _plotted, ...rest } = chart;
  const every_value =
    next.length === count && next.every((candidate, index) => candidate === index);
  return every_value ? rest : { ...rest, pivotValues: next };
}
