// Chart definitions that Insert › Chart and the Chart panel build, as plain
// data, so the rules are tested without a DOM.

import { MAX_CHART_POINTS, MAX_CHART_SERIES } from "../chart-definition.js";
import { scanColumnValues, scanRowValues } from "../data-window-reads.js";
import { numberFormatDateKind } from "../number-format-kind.js";
import { cellRange, normalizedRange } from "../store/ranges.js";
import type { CellScalar } from "../types/cell.js";
import type { ChartAnchor, ChartDefinition, ChartKind, ChartSeries } from "../types/chart.js";
import type { CellAddress, Range, Selection, SheetId } from "../types/coordinates.js";
import type { Sheet } from "../types/document.js";
import type { PivotValueField } from "../types/pivot.js";
import type { Store } from "../types/store.js";
import type { VisibleCells } from "../visible-cells.js";
import { AGGREGATION_LABELS } from "./pivot-model.js";

/** Size of a new chart in CSS pixels; Excel's default chart is 5 by 3 inches. */
export const DEFAULT_CHART_WIDTH = 480;
export const DEFAULT_CHART_HEIGHT = 288;
/** The narrowest a new chart shrinks to fit the cells in view, in CSS pixels at its default proportions. */
const MIN_FITTED_CHART_WIDTH = 160;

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

/** The ranges a chart is built from, on one sheet, in selection order. */
export type ChartSource = readonly [Range, ...Range[]];

/**
 * The ranges Insert › Chart reads: every range of a multi-range selection on
 * its first range's sheet, in selection order, or the one rectangle of
 * {@link selectionRange}.
 */
export function selectionRanges(
  selection: Selection | null,
  sheets: readonly SheetSize[],
): ChartSource | null {
  if (selection?.kind !== "multi") {
    const range = selectionRange(selection, sheets);
    return range === null ? null : [range];
  }
  const [first, ...rest] = selection.ranges.map((range) => normalizedRange(range));
  if (first === undefined) return null;
  return [first, ...rest.filter((range) => range.sheet === first.sheet)];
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
type ChartSourceCell = "blank" | "label" | "value";

/** How {@link chartFromRange} reads a source cell, by sheet row and column. */
export type ChartSourceRead = (row: number, col: number) => ChartSourceCell;

/** Consecutive sheet rows or columns of a chart's source, first to last. */
interface SheetRun {
  readonly first: number;
  readonly last: number;
}

/** The rows and the columns of one table of a chart's source, each runs in selection order. */
interface SourceTable {
  readonly rows: readonly SheetRun[];
  readonly cols: readonly SheetRun[];
}

const rows_of = (range: Range): SheetRun => ({ first: range.start.row, last: range.end.row });
const cols_of = (range: Range): SheetRun => ({ first: range.start.col, last: range.end.col });
const run_size = (run: SheetRun): number => run.last - run.first + 1;

/** The sheet row or column at `position` along `runs`. */
function sheet_index(runs: readonly SheetRun[], position: number): number {
  let offset = position;
  for (const run of runs) {
    if (offset < run_size(run)) return run.first + offset;
    offset -= run_size(run);
  }
  throw new RangeError(`Position ${position} is past the chart source`);
}

/**
 * The sheet rows or columns at positions `from` to `to` along `runs`, or null
 * when they are not consecutive on the sheet, which one range cannot hold.
 */
function sheet_run(runs: readonly SheetRun[], from: number, to: number): SheetRun | null {
  let joined: SheetRun | null = null;
  let run_start = 0;
  for (const run of runs) {
    const low = Math.max(from, run_start);
    const high = Math.min(to, run_start + run_size(run) - 1);
    if (low <= high) {
      const part = { first: run.first + low - run_start, last: run.first + high - run_start };
      if (joined === null) joined = part;
      else if (part.first === joined.last + 1) joined = { first: joined.first, last: part.last };
      else return null;
    }
    run_start += run_size(run);
  }
  return joined;
}

/**
 * A chart (column by default) of the ranges in `source`, split into labels
 * and values as Excel splits a selection when it inserts a chart. Ranges that
 * line up (the same rows, or else the same columns) are one table: their
 * columns, or rows, in selection order. Ranges that do not line up are a
 * table each, and the chart takes each table's series in turn. A table is
 * split so:
 * - the leading columns whose cells below the first row are labels (blank
 *   cells allowed) are label columns, and the first row is a label row when
 *   its cells right of them are all labels. Numbers under a text header, such
 *   as years, stay a series. A blank top-left cell makes the first row and
 *   the first column labels whatever they hold. At least one column of values
 *   stays. The label columns are next to each other on the sheet, since the
 *   categories are one range.
 * - The rest are the values. Excel puts their longer side on the category
 *   axis: with more rows than columns each column is a series, named by its
 *   cell in the label row, over the categories in the label columns (one
 *   level per column); otherwise each row is a series, named by its cells in
 *   the label columns, over the categories in the label row. A series reads
 *   one range, so in a table of several ranges the series run along them.
 * The chart sits to the right of the ranges, at the default size. Pie and
 * doughnut charts keep every series, and the renderer draws the first.
 */
export function chartFromRange(
  source: ChartSource,
  read: ChartSourceRead,
  id: string,
  columnCount: number,
  kind: ChartKind = "column",
): ChartDefinition {
  const [first] = source;
  const side_by_side = source.every(
    (range) => range.start.row === first.start.row && range.end.row === first.end.row,
  );
  const stacked = source.every(
    (range) => range.start.col === first.start.col && range.end.col === first.end.col,
  );
  let tables: SourceTable[];
  if (side_by_side) tables = [{ rows: [rows_of(first)], cols: source.map(cols_of) }];
  else if (stacked) tables = [{ rows: source.map(rows_of), cols: [cols_of(first)] }];
  else tables = source.map((range) => ({ rows: [rows_of(range)], cols: [cols_of(range)] }));
  const series = tables.flatMap((table) => split_table(table, first.sheet, read));

  const anchor: ChartAnchor = {
    row: Math.min(...source.map((range) => range.start.row)),
    col: Math.min(Math.max(...source.map((range) => range.end.col)) + 1, columnCount - 1),
    offsetX: 0,
    offsetY: 0,
    width: DEFAULT_CHART_WIDTH,
    height: DEFAULT_CHART_HEIGHT,
  };
  return { id, kind, anchor, series };
}

/** A chart's top-left corner, in CSS pixels at zoom 1 from the sheet's first cell. */
interface ChartCorner {
  readonly x: number;
  readonly y: number;
}

/** A box on the sheet, in the same pixels as {@link ChartCorner}; `right` and `bottom` are exclusive. */
interface SheetBox {
  readonly left: number;
  readonly top: number;
  readonly right: number;
  readonly bottom: number;
}

/**
 * Where a new chart goes so that it shows, as Excel puts a new chart in the
 * window and never off screen. It stays at `anchor` when it shows whole
 * there. Otherwise it moves into `cells`, beside the source where there is
 * room: to its right, its left, below it or above it, each pushed inside the
 * view. The first of those that covers neither the source nor the active
 * cell wins, then the first that leaves the active cell clear, then the place
 * on the right. A chart larger than the view, such as the default size on a
 * phone, shrinks to fit it at the same proportions, but no narrower than
 * 160 px, and starts at the view's top-left when even that does not fit.
 * Rows are view rows; cells that are not laid out keep `anchor`.
 */
export function chartAnchorInView(
  anchor: ChartAnchor,
  source: ChartSource,
  active: Pick<CellAddress, "row" | "col"> | null,
  cells: VisibleCells,
): ChartAnchor {
  const { left, top, right, bottom } = cells;
  if (right <= left || bottom <= top) return anchor;
  const scale = Math.max(
    Math.min(1, (right - left) / anchor.width, (bottom - top) / anchor.height),
    Math.min(1, MIN_FITTED_CHART_WIDTH / anchor.width),
  );
  const width = Math.floor(anchor.width * scale);
  const height = Math.floor(anchor.height * scale);
  const is_whole = (corner: ChartCorner) =>
    corner.x >= left && corner.y >= top && corner.x + width <= right && corner.y + height <= bottom;
  const at_anchor = {
    x: cells.columnLeft(anchor.col) + anchor.offsetX,
    y: cells.rowTop(anchor.row) + anchor.offsetY,
  };
  if (scale === 1 && is_whole(at_anchor)) return anchor;

  const source_box: SheetBox = {
    left: Math.min(...source.map((range) => cells.columnLeft(range.start.col))),
    top: Math.min(...source.map((range) => cells.rowTop(range.start.row))),
    right: Math.max(...source.map((range) => cells.columnRight(range.end.col))),
    bottom: Math.max(...source.map((range) => cells.rowBottom(range.end.row))),
  };
  const active_box: SheetBox | null =
    active === null
      ? null
      : {
          left: cells.columnLeft(active.col),
          top: cells.rowTop(active.row),
          right: cells.columnRight(active.col),
          bottom: cells.rowBottom(active.row),
        };
  const covers = (corner: ChartCorner, box: SheetBox | null) =>
    box !== null &&
    corner.x < box.right &&
    corner.x + width > box.left &&
    corner.y < box.bottom &&
    corner.y + height > box.top;
  const in_view = (x: number, y: number): ChartCorner => ({
    x: Math.max(left, Math.min(x, right - width)),
    y: Math.max(top, Math.min(y, bottom - height)),
  });
  const places: [ChartCorner, ...ChartCorner[]] = [
    in_view(source_box.right, source_box.top),
    in_view(source_box.left - width, source_box.top),
    in_view(source_box.left, source_box.bottom),
    in_view(source_box.left, source_box.top - height),
  ];
  const [beside] = places;
  const place =
    places.find((corner) => !covers(corner, source_box) && !covers(corner, active_box)) ??
    places.find((corner) => !covers(corner, active_box)) ??
    beside;
  const col = cells.columnAt(place.x);
  const row = cells.rowAt(place.y);
  return {
    ...anchor,
    row,
    col,
    offsetX: place.x - cells.columnLeft(col),
    offsetY: place.y - cells.rowTop(row),
    width,
    height,
  };
}

/** The series of one table, by the rules of {@link chartFromRange}; positions count along the table. */
function split_table(table: SourceTable, sheet: SheetId, read: ChartSourceRead): ChartSeries[] {
  const { rows, cols } = table;
  const cell = (row: number, col: number) => read(sheet_index(rows, row), sheet_index(cols, col));
  const last_row = rows.reduce((sum, run) => sum + run_size(run), 0) - 1;
  const last_col = cols.reduce((sum, run) => sum + run_size(run), 0) - 1;
  const has_rows = last_row > 0;
  const blank_corner = has_rows && last_col > 0 && cell(0, 0) === "blank";

  // A chart reads at most MAX_CHART_POINTS cells per series, so the scan of a
  // whole-column selection stops there too. A one-row range has only its corner.
  const first_scanned = has_rows ? 1 : 0;
  const last_scanned = Math.min(last_row, MAX_CHART_POINTS);
  const is_label_column = (col: number): boolean => {
    let has_label = false;
    for (let row = first_scanned; row <= last_scanned; row++) {
      const kind = cell(row, col);
      if (kind === "value") return false;
      if (kind === "label") has_label = true;
    }
    return has_label;
  };
  // Categories are one range, so the label columns must be consecutive on the sheet.
  let first_value_col = blank_corner ? 1 : 0;
  while (
    first_value_col < last_col &&
    sheet_run(cols, 0, first_value_col) !== null &&
    is_label_column(first_value_col)
  ) {
    first_value_col += 1;
  }
  const label_cols = first_value_col > 0 ? sheet_run(cols, 0, first_value_col - 1) : null;

  let label_row = has_rows;
  for (let col = first_value_col; col <= last_col && label_row && !blank_corner; col++) {
    label_row = cell(0, col) === "label";
  }
  const first_value_row = label_row ? 1 : 0;
  const header_row = sheet_index(rows, 0);

  const cells = (row_run: SheetRun, col_run: SheetRun): Range => ({
    sheet,
    start: { row: row_run.first, col: col_run.first },
    end: { row: row_run.last, col: col_run.last },
  });
  const value_rows = sheet_run(rows, first_value_row, last_row);
  const value_cols = sheet_run(cols, first_value_col, last_col);
  const series: ChartSeries[] = [];
  const more_rows = last_row - first_value_row > last_col - first_value_col;
  if (value_rows !== null && (more_rows || value_cols === null)) {
    for (let position = first_value_col; position <= last_col; position++) {
      const col = sheet_index(cols, position);
      const column = { first: col, last: col };
      const entry: ChartSeries = { values: cells(value_rows, column) };
      if (label_row) entry.nameRange = cells({ first: header_row, last: header_row }, column);
      if (label_cols !== null) entry.categories = cells(value_rows, label_cols);
      series.push(entry);
    }
    return series;
  }
  if (value_cols === null) throw new Error("A chart table spans ranges both down and across");
  for (let position = first_value_row; position <= last_row; position++) {
    const row = sheet_index(rows, position);
    const line = { first: row, last: row };
    const entry: ChartSeries = { values: cells(line, value_cols) };
    if (label_cols !== null) entry.nameRange = cells(line, label_cols);
    if (label_row) entry.categories = cells({ first: header_row, last: header_row }, value_cols);
    series.push(entry);
  }
  return series;
}

/**
 * Reader over the cells that {@link chartFromRange} inspects. In each range
 * of `source` it reads the first row, and each column it asks for up to
 * `MAX_CHART_POINTS` rows below that row, each in bulk once; a cell is read
 * through the first range that holds it. A number is a label when it shows
 * as a date: its column is a date column, or its format (the cell's own, else
 * its column's, the precedence the grid paints with) shows a date.
 */
export function chartSourceReader(
  store: Store,
  sheet: Pick<Sheet, "id" | "columns">,
  source: ChartSource,
): ChartSourceRead {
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

  const range_reader = (range: Range): ChartSourceRead => {
    const { start, end } = range;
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
  };

  const readers = source.map((range) => ({ range, read: range_reader(range) }));
  return (row, col) => {
    for (const { range, read } of readers) {
      const { start, end } = range;
      const holds = row >= start.row && row <= end.row && col >= start.col && col <= end.col;
      if (holds) return read(row, col);
    }
    return "blank";
  };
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
