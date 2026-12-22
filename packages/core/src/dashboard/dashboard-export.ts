// The static content of dashboards and worksheet pivots, and the values of
// charts over pivots, for an XLSX export. Excel has no
// dashboard sheet, so the export writes each item's current values: what the
// dashboard shows, with its slicer filters. A worksheet pivot that the export
// cannot write natively also writes its current output as cells, as Excel
// files carry every pivot's output. A chart over a pivot is written with the
// values it plots. Loaded only for an export of a workbook with a dashboard or
// a pivot.

import { resolveChartView, setPivotChartViews } from "../charts-live.js";
import { isDashboard } from "../dashboard.js";
import { pivotValueNumberFormat } from "../pivot-calculations.js";
import type { SheetwriteStore } from "../store.js";
import { storeEngine } from "../store/engine-registry.js";
import type { CellScalar } from "../types/cell.js";
import type { ChartView } from "../types/chart.js";
import type { SheetId } from "../types/coordinates.js";
import type { DashboardExport, DashboardItem, DashboardItemExport } from "../types/dashboard.js";
import type { Store } from "../types/store.js";
import type { PivotOutputRead } from "./dashboard-chart.js";
import {
  applyPivotViews,
  dashboardItemTitle,
  dashboardsOf,
  hiddenPivotIndex,
  pivotChartViewOf,
  pivotLabelFormatsOf,
  pivotOutputOf,
  slicerOverridesOf,
  slicerValuesOf,
} from "./dashboard-engine.js";
import { slicerSelection } from "./dashboard-payload.js";

/** The item's caption as the first row, over its value rows. */
function captioned(
  caption: string,
  rows: readonly (readonly CellScalar[])[],
): DashboardItemExport["cells"] {
  return [[caption], ...rows];
}

/** General for every cell of `cells`. */
function general_formats(cells: DashboardItemExport["cells"]): (string | null)[][] {
  return cells.map((row) => row.map(() => null));
}

/** The pivot result under its name, with each value field's number format. */
function pivot_export(store: Store, sheet: SheetId, item: DashboardItem & { kind: "pivot" }) {
  const owner = store.getWorkbook().sheets.find((candidate) => candidate.id === sheet);
  const index = owner?.pivots?.findIndex((pivot) => pivot.id === item.pivot) ?? -1;
  const formats =
    owner?.pivots?.[index]?.values.map((value) => pivotValueNumberFormat(value) ?? null) ?? [];
  const output = pivotOutputOf(store, sheet, index);
  const content =
    output === null
      ? { cells: [], numberFormats: [] }
      : pivot_output_content(output, formats, pivotLabelFormatsOf(store, sheet, index, output));
  const caption = dashboardItemTitle(store, sheet, item);
  return {
    cells: captioned(caption, content.cells),
    numberFormats: [[null], ...content.numberFormats],
  };
}

function item_export(store: Store, sheet: SheetId, item: DashboardItem): DashboardItemExport {
  const caption = dashboardItemTitle(store, sheet, item);
  if (item.kind === "pivot") return { id: item.id, ...pivot_export(store, sheet, item) };
  if (item.kind === "chart") {
    const chart = resolveChartView(store, sheet, item.chart) ?? undefined;
    return { id: item.id, cells: [], numberFormats: [], ...(chart ? { chart } : {}) };
  }
  if (item.kind === "kpi") {
    const output = pivotOutputOf(store, sheet, hiddenPivotIndex(store, sheet, item.id));
    const value = output?.cells.at(-1) ?? null;
    return {
      id: item.id,
      cells: captioned(caption, [[value]]),
      numberFormats: [[null], [item.numberFormat ?? null]],
    };
  }
  // A slicer lists the values it keeps; with no selection it keeps every value.
  const kept = slicerSelection(item, slicerOverridesOf(store)) ?? slicerValuesOf(store, item) ?? [];
  const cells = captioned(
    caption,
    kept.map((value) => [value]),
  );
  return { id: item.id, cells, numberFormats: general_formats(cells) };
}

/** What an XLSX export writes from the pivot views of a store. */
interface PivotViewExports {
  /** The static content of every dashboard. */
  readonly dashboards: DashboardExport[];
  /** The resolved view of each worksheet chart over a pivot, by sheet and chart ID. */
  readonly pivotCharts: Map<SheetId, Map<string, ChartView>>;
}

/**
 * The static content of every dashboard of `store`, with the slicer filters
 * applied, and the view of every worksheet chart over a pivot. The engine
 * computes the pivot views first, so the values match the view even if no
 * dashboard or chart has been shown.
 */
export function pivotViewExports(store: Store): PivotViewExports {
  const dashboards = dashboardsOf(store);
  applyPivotViews(store, dashboards);
  setPivotChartViews(store, pivotChartViewOf);

  const pivot_charts = new Map<SheetId, Map<string, ChartView>>();
  for (const sheet of store.getWorkbook().sheets) {
    if (isDashboard(sheet)) continue;
    for (const chart of sheet.charts ?? []) {
      if (chart.pivot === undefined) continue;
      const view = resolveChartView(store, sheet.id, chart.id);
      if (view === null) continue;
      let views = pivot_charts.get(sheet.id);
      if (views === undefined) {
        views = new Map();
        pivot_charts.set(sheet.id, views);
      }
      views.set(chart.id, view);
    }
  }

  return {
    dashboards: dashboards.map((sheet) => {
      const owner = store.getWorkbook().sheets.find((candidate) => candidate.id === sheet);
      const items = owner?.dashboard?.items ?? [];
      return { sheet, items: items.map((item) => item_export(store, sheet, item)) };
    }),
    pivotCharts: pivot_charts,
  };
}

/**
 * The rows of `output` and the number format of each cell: value cells take
 * their value field's format (data columns cycle through the value fields),
 * labels their field's source format from `label_at`, as Excel shows them.
 */
function pivot_output_content(
  output: PivotOutputRead,
  formats: readonly (string | null)[],
  label_at: ((row: number, col: number) => string | undefined) | null,
): Pick<
  DashboardItemExport,
  "cells" | "numberFormats" | "headerRows" | "labelCols" | "reportCols"
> {
  const cells: CellScalar[][] = [];
  const number_formats: (string | null)[][] = [];
  for (let row = 0; row < output.rows; row++) {
    cells.push(output.cells.slice(row * output.cols, (row + 1) * output.cols));
    number_formats.push(
      Array.from({ length: output.cols }, (_, col) => {
        const value = row >= output.headerRows && col >= output.labelCols;
        if (!value) return label_at?.(row, col) ?? null;
        return formats[(col - output.labelCols) % formats.length] ?? null;
      }),
    );
  }
  return {
    cells,
    numberFormats: number_formats,
    headerRows: output.headerRows,
    labelCols: output.labelCols,
    reportCols: output.reportCols,
  };
}

/** The rows and columns of the pivot at `index` on `sheet`, which Excel needs to format its chart. */
function axis_lines(
  store: SheetwriteStore,
  sheet: SheetId,
  index: number,
): Pick<DashboardItemExport, "rowLines" | "columnLines"> {
  const engine = storeEngine(store);
  return {
    rowLines: engine?.pivotAxisLines(sheet, index, true),
    columnLines: engine?.pivotAxisLines(sheet, index, false),
  };
}

/**
 * The current output of each worksheet pivot that the engine computed, by
 * sheet; each item's `id` is a pivot ID and its cells start at the pivot's
 * anchor. A pivot with an error or no output is left out.
 */
export function worksheetPivotExports(store: SheetwriteStore): DashboardExport[] {
  const { sheets } = store.getWorkbook();
  const charted = new Set(
    sheets.flatMap((sheet) => (sheet.charts ?? []).map(({ pivot }) => pivot)),
  );

  const exports: DashboardExport[] = [];
  for (const sheet of sheets) {
    if (isDashboard(sheet) || !sheet.pivots?.length) continue;
    const items: DashboardItemExport[] = [];
    for (const [index, pivot] of sheet.pivots.entries()) {
      const result = store.getPivotResult(sheet.id, pivot.id);
      if (result?.status !== "ok" || result.cells.length === 0) continue;
      const formats = pivot.values.map((value) => pivotValueNumberFormat(value) ?? null);
      const label_at = pivotLabelFormatsOf(store, sheet.id, index, result);
      const content = pivot_output_content(result, formats, label_at);
      items.push({
        id: pivot.id,
        ...content,
        ...(charted.has(pivot.id) ? axis_lines(store, sheet.id, index) : {}),
      });
    }
    if (items.length > 0) exports.push({ sheet: sheet.id, items });
  }
  return exports;
}
