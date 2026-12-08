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
  readonly label: string;
  readonly icon: IconName;
}

/** A chart type to insert or switch to: its kind, its Stacked or 100% Stacked type, or Combo. */
export type ChartType = Pick<ChartKindEntry, "kind" | "grouping" | "combo">;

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
  { kind: "column", combo: true, label: "Combo", icon: "chartCombo" },
];

/**
 * `chart` as chart type `type`: its kind and Stacked type, and for Combo its
 * last series a line on the secondary axis. Any other type clears the
 * series' own kinds and axes, as Change Chart Type does.
 */
export function withChartType(chart: ChartDefinition, type: ChartType): ChartDefinition {
  const { grouping: _grouping, ...rest } = chart;
  const last = chart.series.length - 1;
  return {
    ...rest,
    kind: type.kind,
    ...(type.grouping === undefined ? {} : { grouping: type.grouping }),
    series: chart.series.map(({ kind: _kind, secondaryAxis: _secondary, ...series }, index) =>
      type.combo === true && index === last && last > 0
        ? { ...series, kind: "line", secondaryAxis: true }
        : series,
    ),
  };
}

/** Whether `chart` is of chart type `type`: a combo chart is of Combo only. */
export function isChartType(
  chart: Pick<ChartDefinition, "kind" | "grouping" | "series">,
  type: ChartType,
): boolean {
  const combo = chart.series.some(
    (series) => series.kind !== undefined || series.secondaryAxis === true,
  );
  if (type.combo === true) return combo;
  return !combo && chart.kind === type.kind && chart.grouping === type.grouping;
}
