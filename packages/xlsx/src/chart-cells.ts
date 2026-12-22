// Where a chart over a pivot finds its points in the written workbook.
// A PivotChart in Excel reads ranges of its PivotTable's cells, so the export
// points the chart's references at the cells that hold the pivot's values:
// the output of a worksheet pivot at its anchor, or a dashboard pivot item's
// values in its box. The engine's lines say where the points of a worksheet
// pivot are; on a dashboard they are found by their values, so a reference
// never names cells that hold other data.

import type { CellScalar, ChartSeriesView, ChartView, PivotAxisLine } from "@sheetwrite/core";

/** Cells of the written workbook that can hold a chart's points. */
export interface PivotCells {
  /** Rows of values from `origin`. */
  readonly cells: readonly (readonly CellScalar[])[];
  /** The worksheet cell of `cells[0][0]`. */
  readonly origin: { readonly row: number; readonly col: number };
  /** The ID of the sheet that holds the cells; absent is the chart's own sheet. */
  readonly sheet?: string;
  /**
   * The name of the native Excel PivotTable whose output `cells` are. The
   * chart is then an Excel PivotChart of that table.
   */
  readonly pivotTable?: string;
  /** Where the output of a worksheet pivot starts its values, and what its rows and columns show. */
  readonly lines?: {
    readonly headerRows: number;
    readonly labelCols: number;
    readonly rows: readonly PivotAxisLine[];
    readonly columns: readonly PivotAxisLine[];
  };
}

/** The cells of a chart's points, in worksheet coordinates. */
export interface PointCells {
  /** The worksheet row of each point. */
  readonly rows: readonly number[];
  /** The first and last worksheet column of the category labels; the last holds the inner labels. */
  readonly labelCols: readonly [number, number];
  /** The worksheet column of each series' values. */
  readonly valueCols: readonly number[];
  /**
   * Whether the points fill the rows from the first to the last, with each
   * outer label in the column left of its inner level, as a tabular pivot
   * without subtotals writes them. Excel then reads the same points from the
   * cells; otherwise only a PivotChart reads them, from its PivotTable.
   */
  readonly contiguous: boolean;
}

function cell_at(cells: PivotCells["cells"], row: number, col: number): CellScalar {
  return cells[row]?.[col] ?? null;
}

/** The rows, from `start`, whose cells in `col` hold each category in order; null when one is missing. */
function category_rows(
  cells: PivotCells["cells"],
  start: number,
  col: number,
  categories: ChartSeriesView["categories"],
): number[] | null {
  const rows: number[] = [];
  let row = start;
  for (const category of categories) {
    while (row < cells.length && cell_at(cells, row, col) !== category) row += 1;
    if (row === cells.length) return null;
    rows.push(row);
    row += 1;
  }
  return rows;
}

/**
 * The column from `from` whose cells in `rows` hold the values of `series`;
 * a gap is a cell without a number. Of several such columns, the one headed
 * by the series name wins, as a pivot writes it above its data.
 */
function value_col(
  cells: PivotCells["cells"],
  rows: readonly number[],
  series: ChartSeriesView,
  from: number,
  width: number,
): number | null {
  let found: number | null = null;
  for (let col = from; col < width; col += 1) {
    const matches = rows.every((row, index) => {
      const cell = cell_at(cells, row, col);
      return (series.values[index] ?? null) === (typeof cell === "number" ? cell : null);
    });
    if (!matches) continue;
    if (String(cell_at(cells, (rows[0] ?? 0) - 1, col)) === series.name) return col;
    found ??= col;
  }
  return found;
}

/** Whether each outer level sits in its own column left of `inner_col`, blank where its group continues. */
function levels_beside(
  cells: PivotCells["cells"],
  rows: readonly number[],
  inner_col: number,
  series: ChartSeriesView,
): boolean {
  const levels = series.categoryLevels;
  return levels.every((level, depth) => {
    const col = inner_col - levels.length + depth;
    return col >= 0 && rows.every((row, index) => cell_at(cells, row, col) === level.labels[index]);
  });
}

/** Whether `line` heads the lines after it: `next` is an item, or a value field, inside it. */
function is_heading(line: PivotAxisLine, next: PivotAxisLine | undefined): boolean {
  if (next?.kind !== "item" || !line.items.every((item, at) => item === next.items[at])) {
    return false;
  }
  return next.items.length > line.items.length || (line.value === null && next.value !== null);
}

/** The places of the lines that a chart plots: innermost and collapsed items, without totals. */
function plotted_lines(lines: readonly PivotAxisLine[]): number[] {
  return lines.flatMap((line, at) =>
    line.kind === "item" && !is_heading(line, lines[at + 1]) ? [at] : [],
  );
}

/** The cells of the points of `view` by the lines of the pivot it shows; null when they differ in number. */
function points_by_lines(
  view: ChartView,
  { cells, origin }: PivotCells,
  lines: NonNullable<PivotCells["lines"]>,
): PointCells | null {
  const [first] = view.series;
  if (first === undefined) return null;

  const plotted = view.chart.pivotValues;
  const is_shown = (value: number | null | undefined) =>
    plotted === undefined || value === null || value === undefined || plotted.includes(value);
  const columns = plotted_lines(lines.columns).filter((at) => is_shown(lines.columns[at]?.value));
  const all_rows = plotted_lines(lines.rows);
  const value_cols = columns.slice(0, view.series.length);
  const rows = all_rows.slice(0, first.categories.length).map((at) => lines.headerRows + at);
  const is_whole = first.truncated || all_rows.length === first.categories.length;
  if (rows.length === 0 || !is_whole || value_cols.length !== view.series.length) return null;

  const inner_col = lines.labelCols - 1;
  const filled = (rows.at(-1) ?? 0) - (rows[0] ?? 0) === rows.length - 1;
  return {
    rows: rows.map((row) => origin.row + row),
    labelCols: [origin.col, origin.col + inner_col],
    valueCols: value_cols.map((at) => origin.col + lines.labelCols + at),
    contiguous: filled && levels_beside(cells, rows, inner_col, first),
  };
}

/**
 * The cells of the points of `view` in `source`, or null when the cells do
 * not hold them all. Each series' values must be in one column, at the rows
 * of the categories.
 */
export function locatePoints(view: ChartView, source: PivotCells): PointCells | null {
  const first = view.series[0];
  if (first === undefined || first.categories.length === 0) return null;

  if (source.lines !== undefined) return points_by_lines(view, source, source.lines);

  const { cells, origin } = source;
  const width = Math.max(0, ...cells.map((row) => row.length));
  const outer = first.categoryLevels.length;
  for (let start = 0; start < cells.length; start += 1) {
    for (let col = 0; col < width; col += 1) {
      if (cell_at(cells, start, col) !== first.categories[0]) continue;
      const rows = category_rows(cells, start, col, first.categories);
      if (rows === null) continue;

      // Series follow the pivot's data columns from left to right.
      const value_cols: number[] = [];
      let from = col + 1;
      for (const series of view.series) {
        const found = value_col(cells, rows, series, from, width);
        if (found === null) break;
        value_cols.push(found);
        from = found + 1;
      }
      if (value_cols.length < view.series.length) continue;

      const filled = (rows.at(-1) ?? 0) - (rows[0] ?? 0) === rows.length - 1;
      const contiguous = filled && levels_beside(cells, rows, col, first);
      // A tabular pivot writes outer labels left of the inner ones; compact writes them in one column.
      const first_label = col >= outer ? col - outer : col;
      return {
        rows: rows.map((row) => origin.row + row),
        labelCols: [origin.col + first_label, origin.col + col],
        valueCols: value_cols.map((value) => origin.col + value),
        contiguous,
      };
    }
  }
  return null;
}
