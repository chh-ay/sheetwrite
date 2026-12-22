// The link between a store's pivot views and its engine. The dashboard view,
// the charts over pivots and the XLSX export all read pivot results through
// it, so they see the same slicer filters and hidden pivots.

import { isDashboard } from "../dashboard.js";
import { scanColumnValues } from "../data-window-reads.js";
import { findPivot } from "../find-pivot.js";
import { compareScalars } from "../panels/pivot-model.js";
import { pivotValueNumberFormat } from "../pivot-calculations.js";
import type { PivotLabelLayout } from "../pivot-labels.js";
import { sourceDataRange } from "../pivot-source-cells.js";
import { storeEngine } from "../store/engine-registry.js";
import type { PivotStyleLayout } from "../store/pivot-status.js";
import {
  ERROR_SENTINELS,
  KIND_BOOL,
  KIND_ERROR,
  KIND_NUMBER,
  KIND_STRING,
} from "../store/wire-tags.js";
import type { CellScalar } from "../types/cell.js";
import type { ChartDefinition, ChartView } from "../types/chart.js";
import type { SheetId } from "../types/coordinates.js";
import type { DashboardItem, DashboardSlicerItem } from "../types/dashboard.js";
import type { Sheet } from "../types/document.js";
import type { PivotDefinition } from "../types/pivot.js";
import type { Slicer, Timeline } from "../types/slicer.js";
import type { Store } from "../types/store.js";
import { type PivotLines, type PivotOutputRead, pivotChartView } from "./dashboard-chart.js";
import {
  dashboardPayload,
  type PivotViewPayload,
  slicerDataKey,
  slicerItemsKey,
  worksheetPayload,
} from "./dashboard-payload.js";

/** Most values one slicer lists; more would not fit a box and would read every row. */
const MAX_SLICER_VALUES = 1_000;

/**
 * Slicer selections of read-only viewers, by item ID; null keeps every value.
 * They belong to the store because its engine computes one result per pivot.
 */
const view_selections = new WeakMap<Store, Map<string, CellScalar[] | null>>();

/** The read-only slicer selections of `store`, which a read-only view changes in place. */
export function slicerOverridesOf(store: Store): Map<string, CellScalar[] | null> {
  let overrides = view_selections.get(store);
  if (overrides === undefined) {
    overrides = new Map();
    view_selections.set(store, overrides);
  }
  return overrides;
}

/** What the engine computes for `sheet`: a dashboard's slicers and items, or a worksheet's chart copies and slicer pivots. */
function payload_of(store: Store, sheet: Sheet): PivotViewPayload | undefined {
  const workbook = store.getWorkbook();
  if (!isDashboard(sheet)) return worksheetPayload(sheet, workbook.sheets);
  return dashboardPayload(sheet, workbook.sheets, workbook.dataModel, slicerOverridesOf(store));
}

/**
 * The payload index of the hidden pivot that `id` reads on `owner`: a
 * dashboard item, or a worksheet chart. -1 when it reads none.
 */
export function hiddenPivotIndex(store: Store, owner: SheetId, id: string): number {
  const sheet = store.getWorkbook().sheets.find((candidate) => candidate.id === owner);
  if (sheet === undefined) return -1;
  return payload_of(store, sheet)?.hidden.get(id) ?? -1;
}

/** Whether the rows of `pivot`, not its columns, name the value field of a cell. */
export function hasValuesOnRows(pivot: PivotDefinition | undefined): boolean {
  return pivot?.valuesOnRows === true && pivot.values.length > 1;
}

/**
 * What the columns of the pivot at `index` in a sheet's payload show, and its
 * rows with `with_rows`: there can be many, and few readers need them.
 */
export function pivotLinesOf(
  store: Store,
  sheet: SheetId,
  index: number,
  with_rows: boolean,
): PivotLines {
  const engine = storeEngine(store);
  return {
    rows: with_rows ? (engine?.pivotAxisLines(sheet, index, true) ?? []) : [],
    columns: engine?.pivotAxisLines(sheet, index, false) ?? [],
  };
}

/** The output of the pivot at `index` in a sheet's payload, or null without one. */
export function pivotOutputOf(store: Store, sheet: SheetId, index: number): PivotOutputRead | null {
  const output = storeEngine(store)?.pivotOutputCells(sheet, index) ?? null;
  if (output === null) return null;
  try {
    const kinds = output.takeKinds();
    const numbers = output.takeNumbers();
    const texts = output.takeTexts();
    const [rows = 0, cols = 0, header_rows = 0, label_cols = 0, page_rows = 0, report_cols = 0] =
      output.layout();
    let text = 0;
    const cells = Array.from(kinds, (kind, cell): CellScalar => {
      const number = numbers[cell] ?? 0;
      if (kind === KIND_NUMBER) return number;
      if (kind === KIND_STRING) return texts[text++] ?? "";
      if (kind === KIND_BOOL) return number !== 0;
      if (kind === KIND_ERROR) return ERROR_SENTINELS[number] ?? "#VALUE!";
      return null;
    });
    return {
      cells,
      rows,
      cols,
      headerRows: header_rows,
      labelCols: label_cols,
      pageRows: page_rows,
      reportCols: report_cols,
    };
  } finally {
    output.free();
  }
}

/**
 * The number format of each label of the pivot at `index` on `sheet`, by
 * output row and column of `layout`; null when its row and column fields are
 * General. Excel shows pivot labels in their source field's number format.
 */
export function pivotLabelFormatsOf(
  store: Store,
  sheet: SheetId,
  index: number,
  layout: PivotLabelLayout & { readonly rows: number },
): ((row: number, col: number) => string | undefined) | null {
  const owner = store.getWorkbook().sheets.find((candidate) => candidate.id === sheet);
  const pivot = owner?.pivots?.[index];
  if (pivot === undefined) return null;
  return storeEngine(store)?.pivotLabelFormats(sheet, index, pivot, layout) ?? null;
}

/**
 * The output and row depths of the pivot `id` on `sheet` over its whole
 * output, which its PivotTable style needs; null when it has none to draw.
 */
export function pivotStyleLayoutOf(
  store: Store,
  sheet: SheetId,
  id: string,
): PivotStyleLayout | null {
  const layouts = storeEngine(store)?.pivotStyleLayouts(sheet, {
    start: 0,
    end: Number.MAX_SAFE_INTEGER,
  });
  return layouts?.find((layout) => layout.pivot.id === id) ?? null;
}

/**
 * The view of a chart over a pivot. On a dashboard it reads the hidden pivot
 * of its chart item; on a worksheet, the chart's copy of the pivot. Callers
 * pass it to `setPivotChartViews` after `applyPivotViews`.
 */
export function pivotChartViewOf(store: Store, owner: SheetId, chart: ChartDefinition): ChartView {
  const sheet = store.getWorkbook().sheets.find((candidate) => candidate.id === owner);
  const reader = isDashboard(sheet)
    ? sheet?.dashboard?.items.find((item) => item.kind === "chart" && item.chart === chart.id)?.id
    : chart.id;
  const index = reader === undefined ? -1 : hiddenPivotIndex(store, owner, reader);
  const output = pivotOutputOf(store, owner, index);
  const pivot = findPivot(store.getWorkbook().sheets, chart.pivot)?.pivot;
  const axis_formats = pivot ? (storeEngine(store)?.pivotAxisFormats(pivot) ?? null) : null;
  // Each value field's format as its cells show it, a Show Values As share's
  // percentage included, as an Excel PivotChart's axis is linked to its source.
  return pivotChartView(
    chart,
    output,
    pivot?.values.map(pivotValueNumberFormat) ?? [],
    axis_formats,
    pivotLinesOf(store, owner, index, hasValuesOnRows(pivot)),
  );
}

/**
 * Let the engine of `store` compute the pivot views of `dashboards`, with
 * their slicer filters and hidden pivots, and of every sheet whose charts
 * read a pivot or that holds slicers or timelines. Call it again after a
 * read-only slicer selection changes.
 */
export function applyPivotViews(store: Store, dashboards: readonly SheetId[]): void {
  const sheets = new Set(dashboards);
  for (const sheet of store.getWorkbook().sheets) {
    if (sheet.charts?.some((chart) => chart.pivot !== undefined) || sheet.slicers?.length) {
      sheets.add(sheet.id);
    }
  }
  storeEngine(store)?.setPivotView((owner) => payload_of(store, owner)?.pivots, [...sheets]);
}

export function dashboardsOf(store: Store): SheetId[] {
  return store
    .getWorkbook()
    .sheets.filter(isDashboard)
    .map((sheet) => sheet.id);
}

export function chartOf(store: Store, sheet: SheetId, id: string): ChartDefinition | undefined {
  const owner = store.getWorkbook().sheets.find((candidate) => candidate.id === sheet);
  return owner?.charts?.find((chart) => chart.id === id);
}

/**
 * The caption of an item on dashboard `sheet`: the pivot name, the chart
 * title, the KPI title or measure name, or the slicer title or column name.
 */
export function dashboardItemTitle(store: Store, sheet: SheetId, item: DashboardItem): string {
  const workbook = store.getWorkbook();
  if (item.kind === "pivot") {
    const owner = workbook.sheets.find((candidate) => candidate.id === sheet);
    return owner?.pivots?.find((pivot) => pivot.id === item.pivot)?.name ?? item.pivot;
  }
  if (item.kind === "chart") return chartOf(store, sheet, item.chart)?.title ?? "Chart";
  if (item.title !== undefined) return item.title;
  if (item.kind === "kpi") {
    const measures = workbook.dataModel?.measures ?? [];
    return measures.find((measure) => measure.id === item.measure)?.name ?? "#REF!";
  }
  const table = workbook.sheets
    .flatMap((owner) => owner.tables ?? [])
    .find((candidate) => candidate.id === item.field.table);
  return table?.columns.find((column) => column.id === item.field.column)?.name ?? "#REF!";
}

/** Distinct values of the slicer's column, sorted as filter lists are; null when it is missing. */
export function slicerValuesOf(store: Store, item: DashboardSlicerItem): CellScalar[] | null {
  const tables = store.getWorkbook().sheets.flatMap((sheet) => sheet.tables ?? []);
  const table = tables.find((candidate) => candidate.id === item.field.table);
  const offset = table?.columns.findIndex((column) => column.id === item.field.column) ?? -1;
  if (table === undefined || offset < 0) return null;

  const range = sourceDataRange({ table: table.id }, tables);
  if (range === null) return [];

  const seen = new Set<CellScalar>();
  const span = {
    sheet: range.sheet,
    col: range.start.col + offset,
    startRow: range.start.row,
    endRow: range.end.row,
  };
  scanColumnValues(store, span, (value) => {
    seen.add(value === "" ? null : value);
    return seen.size < MAX_SLICER_VALUES;
  });
  return [...seen].sort(compareScalars);
}

/** One button of a worksheet slicer. */
export interface SlicerItemView {
  readonly value: CellScalar;
  /** Whether some row has the item under the other filters of the slicer's first PivotTable. */
  readonly hasData: boolean;
}

/** Blank items are null or empty text, depending on where they come from. */
function same_item(left: CellScalar, right: CellScalar): boolean {
  const blank = (value: CellScalar) => value === null || value === "";
  return blank(left) ? blank(right) : left === right;
}

/**
 * The items of worksheet slicer `slicer` on `sheet`, in the order it shows
 * them, from its hidden pivots: one header cell, then one label per item.
 * Null until the engine computes them, or when no PivotTable it filters is left.
 */
export function slicerItemsOf(
  store: Store,
  sheet: SheetId,
  slicer: Slicer,
): SlicerItemView[] | null {
  const items = pivotOutputOf(
    store,
    sheet,
    hiddenPivotIndex(store, sheet, slicerItemsKey(slicer.id)),
  );
  if (items === null) return null;
  const data =
    slicer.itemsWithNoData === "show"
      ? null
      : pivotOutputOf(store, sheet, hiddenPivotIndex(store, sheet, slicerDataKey(slicer.id)));
  const with_data = data?.cells.slice(1) ?? null;
  return items.cells.slice(1).map((value) => ({
    value,
    hasData: with_data === null || with_data.some((entry) => same_item(entry, value)),
  }));
}

/**
 * The serials of the first and last date of a timeline's field, from its
 * hidden pivot of their MIN and MAX: two captions over two values. Null
 * until the engine computes them, or when the field holds no date.
 */
export function timelineDatesOf(
  store: Store,
  sheet: SheetId,
  timeline: Timeline,
): { first: number; last: number } | null {
  const output = pivotOutputOf(
    store,
    sheet,
    hiddenPivotIndex(store, sheet, slicerItemsKey(timeline.id)),
  );
  const [first, last] = output?.cells.slice(-2) ?? [];
  return typeof first === "number" && typeof last === "number" ? { first, last } : null;
}
