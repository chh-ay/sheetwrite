// How Excel stores the series formats of PivotCharts. Excel makes the series
// anew when it refreshes a PivotTable, and takes their formats from two lists
// that belong together: `c:pivotFmts` in the chart holds the formats, and
// `chartFormats` in the PivotTable names the item and value field of each.

import type { ChartDefinition, PivotDefinition, WorkbookSnapshot } from "@sheetwrite/core";

import { areaReferencesXml, type PivotAreaFields } from "./pivot-area.js";

/** A chart over a pivot, with the ID of its sheet. */
export interface PivotTableChart {
  readonly sheet: string;
  readonly chart: ChartDefinition;
}

/**
 * The charts over the pivot with ID `pivot`, on every sheet. A chart's place
 * in this list is its `c:fmtId`, by which the PivotTable names the chart.
 */
export function chartsOfPivot(
  snapshot: WorkbookSnapshot,
  pivot: string | undefined,
): PivotTableChart[] {
  if (pivot === undefined) return [];
  return snapshot.sheets.flatMap((sheet) =>
    (sheet.charts ?? [])
      .filter((chart) => chart.pivot === pivot)
      .map((chart) => ({ sheet: sheet.id, chart })),
  );
}

/**
 * The `chartFormats` of the PivotTable that `charts` show, or "" without any.
 * A format whose item or value field is gone is left out.
 */
export function chartFormatsXml(
  pivot: PivotDefinition,
  charts: readonly PivotTableChart[],
  areas: PivotAreaFields,
): string {
  const formats = charts.flatMap(({ chart }, id) =>
    (chart.pivotSeries ?? []).flatMap(({ items = [], value }, index) => {
      const data = areas.dataIndex(value);
      const is_missing = (field: number, at: number) =>
        areas.position(field, items[at] ?? null) < 0;
      if (data === undefined || items.length !== pivot.columns.length) return [];
      if (pivot.columns.some(is_missing)) return [];

      const references = areaReferencesXml(data, pivot.columns, items, areas);
      return `<chartFormat chart="${id}" format="${index}" series="1"><pivotArea type="data" outline="0" fieldPosition="0">${references}</pivotArea></chartFormat>`;
    }),
  );

  if (formats.length === 0) return "";
  return `<chartFormats count="${formats.length}">${formats.join("")}</chartFormats>`;
}

/** The field buttons of a PivotChart, which Excel hides without this extension. */
export const PIVOT_CHART_BUTTONS_XML =
  '<c:extLst><c:ext uri="{781A3756-C4B2-4CAC-9D66-4F8BD8637D16}" xmlns:c14="http://schemas.microsoft.com/office/drawing/2007/8/2/chart"><c14:pivotOptions><c14:dropZoneFilter val="1"/><c14:dropZoneCategories val="1"/><c14:dropZoneData val="1"/><c14:dropZoneSeries val="1"/><c14:dropZonesVisible val="1"/></c14:pivotOptions></c:ext></c:extLst>';
