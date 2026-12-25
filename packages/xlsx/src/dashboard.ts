// Dashboards in XLSX. Excel has no dashboard sheet, so the export
// writes each dashboard as a worksheet of its current values: one worksheet
// column per grid column and one row per grid row. Each item writes its
// caption and values at the top-left of its box, and a chart item writes a
// native chart over its box that reads the values written for its pivot, or
// holds literal data when no written cells hold them. The dashboard itself
// stays in the Sheetwrite metadata sheet, so Sheetwrite opens it as a
// dashboard again.

import type {
  CellScalar,
  ChartDefinition,
  ChartView,
  DashboardExport,
  DashboardItemExport,
  SheetSnapshot,
  SnapshotCell,
  Style,
} from "@sheetwrite/core";

import type { PivotCells } from "./chart-cells.js";
import type { PivotChartData } from "./chart-write.js";
import { emitWarning, type XlsxCodecContext } from "./resources.js";

const GRID_COLUMNS = 12;
/** Width of one worksheet column that stands for a grid column, in pixels. */
const COLUMN_WIDTH = 100;
/** Excel's default row height, in pixels; the chart height follows it. */
const ROW_HEIGHT = 20;

/** A dashboard as a static worksheet, and the data of its charts by chart ID. */
export interface StaticDashboard {
  readonly sheet: SheetSnapshot;
  readonly charts: ReadonlyMap<string, PivotChartData>;
}

/** The cell of one item value, with its number format or, in the caption row, bold text. */
export function staticCell(
  row: number,
  col: number,
  value: CellScalar,
  format: string | null,
  caption: boolean,
): SnapshotCell {
  const style: Style | undefined =
    format !== null
      ? { numberFormat: { code: format } }
      : caption
        ? { font: { bold: true } }
        : undefined;
  return {
    rowOffset: row,
    colOffset: col,
    value: { kind: "literal", value },
    ...(style ? { style } : {}),
  };
}

/**
 * Whether the values of `content` fit in a box of `w` × `h` grid cells.
 * Larger output is written in full, with a warning.
 */
function fits_box(content: DashboardItemExport, w: number, h: number): boolean {
  return content.cells.length <= h && content.cells.every((row) => row.length <= w);
}

/**
 * The points of `view` as cells, laid out as a tabular pivot writes them: a
 * header row with each series name above its values, then one row per point
 * with its outer category levels left of its category. OOXML has no literal
 * categories with levels, so a chart with levels and no written pivot values
 * reads these cells, written under the chart.
 */
function chart_points(view: ChartView): Pick<DashboardItemExport, "cells" | "numberFormats"> {
  const first = view.series[0];
  const levels = first?.categoryLevels ?? [];
  const blank_labels = levels.map(() => null);
  const cells: CellScalar[][] = [
    [...blank_labels, null, ...view.series.map((series) => series.name)],
  ];
  const number_formats: (string | null)[][] = [cells[0]?.map(() => null) ?? []];
  for (const [index, category] of (first?.categories ?? []).entries()) {
    cells.push([
      ...levels.map((level) => level.labels[index] ?? null),
      category,
      ...view.series.map((series) => series.values[index] ?? null),
    ]);
    number_formats.push([
      ...levels.map((level) => level.formats[index] ?? null),
      first?.categoryFormats[index] ?? null,
      ...view.series.map((series) => series.numberFormats[index] ?? null),
    ]);
  }
  return { cells, numberFormats: number_formats };
}

/**
 * The static worksheet of dashboard `sheet` from the content that core
 * computed. Without content, as for a plain snapshot, the worksheet is empty.
 * A cell that two items write keeps the first item's value.
 */
export function staticDashboard(
  sheet: SheetSnapshot,
  content: DashboardExport | undefined,
  context: XlsxCodecContext,
): StaticDashboard {
  const cells = new Map<number, SnapshotCell>();
  // The values of each pivot item and its box, so a chart over that pivot can read them.
  const pivot_cells = new Map<string, PivotCells>();
  const views: { readonly view: ChartView; readonly origin: PivotCells["origin"] }[] = [];
  const chart_definitions: ChartDefinition[] = [];
  let row_count = 1;
  let col_count = GRID_COLUMNS;
  /** Write `content` from `origin`; a cell another item wrote keeps that item's value. */
  const write_values = (
    content: Pick<DashboardItemExport, "cells" | "numberFormats">,
    origin: PivotCells["origin"],
  ) => {
    for (const [row, values] of content.cells.entries()) {
      for (const [col, value] of values.entries()) {
        const format = content.numberFormats[row]?.[col] ?? null;
        if (value === null && format === null) continue;
        const target = { row: origin.row + row, col: origin.col + col };
        row_count = Math.max(row_count, target.row + 1);
        col_count = Math.max(col_count, target.col + 1);
        const offset = target.row * 0x4000 + target.col;
        if (cells.has(offset)) continue;
        cells.set(offset, staticCell(target.row, target.col, value, format, row === 0));
      }
    }
  };
  for (const item of sheet.dashboard?.items ?? []) {
    row_count = Math.max(row_count, item.box.y + item.box.h);
    const exported = content?.items.find((candidate) => candidate.id === item.id);
    if (exported === undefined) continue;
    if (!fits_box(exported, item.box.w, item.box.h)) {
      emitWarning(context, {
        code: "format-loss",
        message: `Dashboard item ${item.id} has more values than its box; all of them were written from the top-left of the box`,
        sheet: sheet.name,
      });
    }

    write_values(exported, { row: item.box.y, col: item.box.x });

    if (item.kind === "pivot" && !pivot_cells.has(item.pivot)) {
      pivot_cells.set(item.pivot, {
        cells: exported.cells,
        origin: { row: item.box.y, col: item.box.x },
      });
    }

    if (exported.chart !== undefined) {
      // The view shares the store's read-only definition; the written chart gets its own arrays.
      const {
        pivot: _pivot,
        pivotValues: pivot_values,
        pivotSeries: _pivot_series,
        deletedLegendEntries: deleted_entries,
        ...chart
      } = exported.chart.chart;
      chart_definitions.push({
        ...chart,
        ...(pivot_values === undefined ? {} : { pivotValues: [...pivot_values] }),
        ...(deleted_entries === undefined ? {} : { deletedLegendEntries: [...deleted_entries] }),
        anchor: {
          row: item.box.y,
          col: item.box.x,
          offsetX: 0,
          offsetY: 0,
          width: item.box.w * COLUMN_WIDTH,
          height: item.box.h * ROW_HEIGHT,
        },
        series: [],
      });
      views.push({ view: exported.chart, origin: { row: item.box.y, col: item.box.x } });
    }
  }

  const charts = new Map<string, PivotChartData>();
  for (const { view, origin } of views) {
    let written = view.chart.pivot === undefined ? undefined : pivot_cells.get(view.chart.pivot);
    if (written === undefined && (view.series[0]?.categoryLevels.length ?? 0) > 0) {
      const points = chart_points(view);
      write_values(points, origin);
      written = { cells: points.cells, origin };
    }
    charts.set(view.chart.id, written === undefined ? { view } : { view, cells: written });
  }
  return {
    sheet: {
      id: sheet.id,
      name: sheet.name,
      order: sheet.order,
      ...(sheet.visibility ? { visibility: sheet.visibility } : {}),
      rowCount: row_count,
      columns: Array.from({ length: col_count }, (_, col) => ({
        key: `column${col + 1}`,
        header: "",
        width: COLUMN_WIDTH,
      })),
      ...(chart_definitions.length > 0 ? { charts: chart_definitions } : {}),
      cells:
        cells.size > 0
          ? [
              {
                startRow: 0,
                startCol: 0,
                rowCount: row_count,
                colCount: col_count,
                cells: [...cells.entries()]
                  .sort(([left], [right]) => left - right)
                  .map(([, cell]) => cell),
              },
            ]
          : [],
    },
    charts,
  };
}

/** Warn once per export that dashboards are static in Excel. */
export function warnStaticDashboards(context: XlsxCodecContext): void {
  emitWarning(context, {
    code: "unsupported-feature",
    message:
      "Dashboard sheets were written as worksheets of their current values and charts; they are interactive only in Sheetwrite",
  });
}
