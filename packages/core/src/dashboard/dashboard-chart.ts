// Chart views over pivots, on a dashboard or a worksheet. As an Excel
// PivotChart does, the row items are the categories and each value field, for
// each column item, is one series. The view reads a hidden copy of the pivot,
// which has no subtotals or totals and one label column per row field, so the
// chart never shows a total as a point.

import { MAX_CHART_POINTS, MAX_CHART_SERIES } from "../chart-definition.js";
import { formatNumber } from "../number-format.js";
import type { PivotAxisFormats } from "../pivot-labels.js";
import type { CellScalar } from "../types/cell.js";
import type {
  ChartCategoryLevel,
  ChartDefinition,
  ChartPivotSeries,
  ChartSeries,
  ChartSeriesView,
  ChartView,
} from "../types/chart.js";
import type { PivotAxisLine } from "../types/pivot.js";

/**
 * One pivot output: cells in row-major order and the layout counts.
 * `pivotOutputOf` decodes it from the engine, and a `PivotResultView` has the
 * same shape.
 */
export interface PivotOutputRead {
  readonly cells: CellScalar[];
  readonly rows: number;
  readonly cols: number;
  readonly headerRows: number;
  readonly labelCols: number;
  /** The report filter rows above the header, and the blank row below them. */
  readonly pageRows: number;
  /** The report's columns; the report filter rows above it can be wider. */
  readonly reportCols: number;
}

/** What each data row and value column of a pivot output shows. */
export interface PivotLines {
  readonly rows: readonly PivotAxisLine[];
  readonly columns: readonly PivotAxisLine[];
}

/** The value field of an output's value cell: its column names it, or its row with Σ Values on rows. */
export function pivotValueAt(
  { rows, columns }: PivotLines,
  output: Pick<PivotOutputRead, "headerRows" | "labelCols">,
  row: number,
  col: number,
): number {
  const column = columns[col - output.labelCols];
  return column?.value ?? rows[row - output.headerRows]?.value ?? 0;
}

/** Text of a header cell in its field's number format; blanks are empty. */
function label_text(value: CellScalar | undefined, format: string | undefined): string {
  if (value === null || value === undefined) return "";
  return typeof value === "number" ? formatNumber(value, format) : String(value);
}

/**
 * The categories of the data rows: the last row field labels each point, and
 * each outer row field is one outer level, outermost first, as a PivotChart
 * draws multi-level category labels. An outer item labels the first row of
 * its group, and the other rows of the group are `null`. Tabular layout
 * leaves a repeated outer label blank, so each label column carries its last
 * label down; a group also starts where an outer group starts. Each label
 * takes its row field's number format, from `row_formats`.
 */
function categories_of(
  output: PivotOutputRead,
  row_count: number,
  row_formats: readonly (string | undefined)[],
): { categories: CellScalar[]; categoryLevels: ChartCategoryLevel[] } {
  const outer_count = Math.max(0, output.labelCols - 1);
  const carried: CellScalar[] = Array.from({ length: output.labelCols }, () => null);
  const categories: CellScalar[] = [];
  const category_levels: ChartCategoryLevel[] = Array.from({ length: outer_count }, () => ({
    labels: [],
    formats: [],
  }));

  for (let index = 0; index < row_count; index += 1) {
    const row = output.headerRows + index;
    let starts = index === 0;
    for (let col = 0; col < output.labelCols; col += 1) {
      const value = output.cells[row * output.cols + col] ?? null;
      if (value !== null && value !== carried[col]) {
        carried[col] = value;
        starts = true;
      }

      const level = category_levels[col];
      if (level === undefined) continue;
      level.labels.push(starts ? (carried[col] ?? null) : null);
      level.formats.push(row_formats[col] ?? null);
    }
    categories.push(carried[outer_count] ?? null);
  }
  return { categories, categoryLevels: category_levels };
}

/**
 * The series name of data column `col`: its header cells, joined from the
 * top. Report filter rows (`pageRows`) come first; with column fields, the
 * first header row then holds only Excel's captions ("Column Labels"), and
 * column field `k`'s labels are in the next row `k`; the value captions
 * follow only when several value fields share a column item, so a one-value
 * pivot's names are its column items, as Excel's legend lists them. An outer
 * item labels only the first column of its block, so a blank header above a
 * label carries the label to its left.
 */
function series_name_of(
  output: PivotOutputRead,
  col: number,
  column_formats: readonly (string | undefined)[],
): string {
  const parts: string[] = [];
  const first = output.headerRows - output.pageRows > 1 ? output.pageRows + 1 : output.pageRows;
  const at = (row: number, column: number) => output.cells[row * output.cols + column] ?? null;
  for (let row = first; row < output.headerRows; row += 1) {
    let source = col;
    let below = false;
    for (let deeper = row + 1; deeper < output.headerRows; deeper += 1) {
      below ||= at(deeper, col) !== null;
    }
    while (below && at(row, source) === null && source > output.labelCols) source -= 1;
    const text = label_text(at(row, source) ?? undefined, column_formats[row - first]);
    if (text !== "") parts.push(text);
  }
  return parts.join(" / ");
}

/**
 * The view of `chart` over a pivot output. `formats` holds the number format
 * of each value field in order, and `lines` what the output's rows and columns
 * show.
 * `axis_formats` holds the source format of each row and column field, which
 * the categories and series names show, as a PivotChart shows its pivot's
 * labels. With `chart.pivotValues`, only the data columns of those value
 * fields are series. A series takes its own format in `chart.pivotSeries` by
 * its column's items and value field. A missing output gives a chart with no
 * series.
 */
export function pivotChartView(
  chart: ChartDefinition,
  output: PivotOutputRead | null,
  formats: readonly (string | undefined)[],
  axis_formats: PivotAxisFormats | null,
  lines: PivotLines,
): ChartView {
  if (output === null || output.rows <= output.headerRows) return { chart, series: [] };

  const data_rows = output.rows - output.headerRows;
  const row_count = Math.min(data_rows, MAX_CHART_POINTS);
  const row_formats = axis_formats?.rows ?? [];
  const { categories, categoryLevels: category_levels } = categories_of(
    output,
    row_count,
    row_formats,
  );
  const category_format = row_formats[output.labelCols - 1] ?? null;
  const plotted = chart.pivotValues;
  const own_formats = chart.pivotSeries ?? [];
  const drawn: ChartSeries[] = [];
  const series: ChartSeriesView[] = [];
  for (let index = 0; index < output.reportCols - output.labelCols; index += 1) {
    if (series.length === MAX_CHART_SERIES) break;
    const col = output.labelCols + index;
    const { items = [], value: own_value = null } = lines.columns[index] ?? {};
    // With Σ Values on rows, a column shows every value field.
    if (own_value !== null && plotted !== undefined && !plotted.includes(own_value)) continue;

    const values: Array<number | null> = [];
    for (let row = output.headerRows; row < output.headerRows + row_count; row += 1) {
      const value = output.cells[row * output.cols + col];
      values.push(typeof value === "number" ? value : null);
    }
    if (own_formats.length > 0) {
      const slot = own_value ?? 0;
      const own = own_formats.find((entry) => entry.value === slot && same_items(entry, items));
      const { items: _items, value: _value, ...own_format } = own ?? { value: slot };
      drawn.push({ values, ...own_format });
    }

    series.push({
      name: series_name_of(output, col, axis_formats?.columns ?? []),
      values,
      categories,
      categoryLevels: category_levels,
      numberFormats: values.map(
        (_, point) => formats[pivotValueAt(lines, output, output.headerRows + point, col)] ?? null,
      ),
      categoryFormats: categories.map(() => category_format),
      numberLocale: null,
      truncated: data_rows > row_count,
      referenceError: false,
    });
  }
  // Each series is drawn in the format at its place, so the view's chart holds
  // the formats of the series shown now.
  return { chart: own_formats.length > 0 ? { ...chart, series: drawn } : chart, series };
}

function same_items(format: ChartPivotSeries, items: readonly CellScalar[]): boolean {
  const own = format.items ?? [];
  return own.length === items.length && own.every((item, index) => item === items[index]);
}
