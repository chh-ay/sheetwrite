// The chart types as the UI shows them: each kind, and the Stacked and 100%
// Stacked types of the cartesian kinds. The ribbon (first load) and the chart
// panel (loaded on first use) share this table, so it lives outside panels/.

import { CHART_KIND_LABELS } from "./chart-definition.js";
import type { IconName } from "./icons/icon-names.js";
import type { ChartDefinition, ChartKind } from "./types/chart.js";

export interface ChartKindEntry {
  readonly kind: ChartKind;
  /** The Stacked or 100% Stacked type; absent for the kind's plain type. */
  readonly grouping?: ChartDefinition["grouping"];
  /**
   * Change Chart Type › Combo: a column chart whose last series is a line on
   * the secondary axis, as Insert › Combo Chart's Clustered Column - Line on
   * Secondary Axis makes it.
   */
  readonly combo?: boolean;
  /** Insert › Radar's Radar with Markers or Filled Radar; absent for the plain Radar. */
  readonly radarStyle?: "markers" | "filled";
  readonly label: string;
  readonly icon: IconName;
}

/** A chart type to insert or switch to: its kind, its Stacked or 100% Stacked type, Combo, or its radar style. */
export type ChartType = Pick<ChartKindEntry, "kind" | "grouping" | "combo" | "radarStyle">;

/** Every chart type, in the order the ribbon menu and the type picker list them, as Excel's Insert menus do. */
export const CHART_KINDS: readonly ChartKindEntry[] = [
  { kind: "column", label: CHART_KIND_LABELS.column, icon: "chartColumn" },
  { kind: "column", grouping: "stacked", label: "Stacked Column", icon: "chartColumnStacked" },
  {
    kind: "column",
    grouping: "percentStacked",
    label: "100% Stacked Column",
    icon: "chartColumnPercent",
  },
  { kind: "bar", label: CHART_KIND_LABELS.bar, icon: "chartBar" },
  { kind: "bar", grouping: "stacked", label: "Stacked Bar", icon: "chartBarStacked" },
  { kind: "bar", grouping: "percentStacked", label: "100% Stacked Bar", icon: "chartBarPercent" },
  { kind: "line", label: CHART_KIND_LABELS.line, icon: "chartLine" },
  { kind: "line", grouping: "stacked", label: "Stacked Line", icon: "chartLineStacked" },
  {
    kind: "line",
    grouping: "percentStacked",
    label: "100% Stacked Line",
    icon: "chartLinePercent",
  },
  { kind: "area", label: CHART_KIND_LABELS.area, icon: "chartArea" },
  { kind: "area", grouping: "stacked", label: "Stacked Area", icon: "chartAreaStacked" },
  {
    kind: "area",
    grouping: "percentStacked",
    label: "100% Stacked Area",
    icon: "chartAreaPercent",
  },
  { kind: "pie", label: CHART_KIND_LABELS.pie, icon: "chartPie" },
  { kind: "doughnut", label: CHART_KIND_LABELS.doughnut, icon: "chartDoughnut" },
  { kind: "scatter", label: CHART_KIND_LABELS.scatter, icon: "chartScatter" },
  { kind: "radar", label: CHART_KIND_LABELS.radar, icon: "chartRadar" },
  { kind: "radar", radarStyle: "markers", label: "Radar with Markers", icon: "chartRadarMarkers" },
  { kind: "radar", radarStyle: "filled", label: "Filled Radar", icon: "chartRadarFilled" },
  { kind: "column", combo: true, label: "Combo", icon: "chartCombo" },
];

/**
 * `chart` as chart type `type`: its kind and Stacked type, for Combo its last
 * series a line on the secondary axis, and for a radar its markers or fill.
 * Any other type clears the series' own kinds and axes, as Change Chart Type
 * does.
 */
export function withChartType(chart: ChartDefinition, type: ChartType): ChartDefinition {
  const { grouping: _grouping, radarFilled: _filled, ...rest } = chart;
  const last = chart.series.length - 1;
  const radar = type.kind === "radar";
  return {
    ...rest,
    kind: type.kind,
    ...(type.grouping === undefined ? {} : { grouping: type.grouping }),
    ...(radar && type.radarStyle === "filled" ? { radarFilled: true } : {}),
    series: chart.series.map(({ kind: _kind, secondaryAxis: _secondary, ...series }, index) => {
      if (type.combo === true && index === last && last > 0) {
        return { ...series, kind: "line", secondaryAxis: true };
      }
      if (!radar) return series;
      // Radar with Markers draws each series's automatic marker; the others draw none.
      const { marker, ...plain } = series;
      return type.radarStyle === "markers"
        ? { ...plain, marker: marker === undefined || marker.symbol === "none" ? {} : marker }
        : plain;
    }),
  };
}

/** Whether `chart` is of chart type `type`: a combo chart is of Combo only. */
export function isChartType(
  chart: Pick<ChartDefinition, "kind" | "grouping" | "series" | "radarFilled">,
  type: ChartType,
): boolean {
  const combo = chart.series.some(
    (series) => series.kind !== undefined || series.secondaryAxis === true,
  );
  if (type.combo === true) return combo;
  if (combo || chart.kind !== type.kind) return false;
  if (chart.kind !== "radar") return chart.grouping === type.grouping;
  if (chart.radarFilled === true) return type.radarStyle === "filled";
  const markers =
    chart.series.length > 0 &&
    chart.series.every((series) => series.marker !== undefined && series.marker.symbol !== "none");
  return type.radarStyle === (markers ? "markers" : undefined);
}
