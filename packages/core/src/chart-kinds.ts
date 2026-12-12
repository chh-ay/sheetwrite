// The chart types as the UI shows them: each kind, the Stacked and 100%
// Stacked types of the cartesian kinds, the radar types and the combo
// presets. The ribbon (first load) and the chart panel (loaded on first use)
// share this table, so it lives outside panels/.

import { CHART_KIND_LABELS, chartPlots, isComboChart } from "./chart-definition.js";
import type { IconName } from "./icons/icon-names.js";
import type { ChartDefinition, ChartKind, ChartSeries } from "./types/chart.js";

export interface ChartKindEntry {
  readonly kind: ChartKind;
  /** The Stacked or 100% Stacked type; absent for the kind's plain type. */
  readonly grouping?: ChartDefinition["grouping"];
  /** Insert › Radar's Radar with Markers or Filled Radar; absent for the plain Radar. */
  readonly radarStyle?: "markers" | "filled";
  /** Insert › Combo Chart's preset, or Custom Combination; absent for a type of one kind. */
  readonly combo?: ComboPreset;
  readonly label: string;
  readonly icon: IconName;
}

/**
 * Insert › Combo Chart: Clustered Column - Line, Clustered Column - Line on
 * Secondary Axis, Stacked Area - Clustered Column, or Custom Combination.
 */
type ComboPreset = "columnLine" | "columnLineSecondary" | "stackedAreaColumn" | "custom";

/**
 * A chart type to insert or switch to: its kind, its Stacked or 100% Stacked
 * type, its radar style, or Combo.
 */
export type ChartType = Pick<ChartKindEntry, "kind" | "grouping" | "radarStyle" | "combo">;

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
  {
    kind: "column",
    combo: "columnLine",
    label: "Clustered Column - Line",
    icon: "chartComboColumnLine",
  },
  {
    kind: "column",
    combo: "columnLineSecondary",
    label: "Clustered Column - Line on Secondary Axis",
    icon: "chartComboColumnLineSecondary",
  },
  {
    kind: "area",
    grouping: "stacked",
    combo: "stackedAreaColumn",
    label: "Stacked Area - Clustered Column",
    icon: "chartComboAreaColumn",
  },
  { kind: "column", combo: "custom", label: "Custom Combination", icon: "chartComboCustom" },
];

/**
 * Excel's Insert › Combo Chart presets: the series after the first half
 * (rounded up) as `kind`, the first half as the chart's kind, at a gap width
 * of 150% and no overlap.
 */
const COMBO_PRESETS: Readonly<
  Record<Exclude<ComboPreset, "custom">, Pick<ChartSeries, "kind" | "secondaryAxis">>
> = {
  columnLine: { kind: "line" },
  columnLineSecondary: { kind: "line", secondaryAxis: true },
  stackedAreaColumn: { kind: "column" },
};
const COMBO_PRESET_GAP_WIDTH = 150;
const COMBO_PRESET_OVERLAP = 0;

/**
 * `chart` as chart type `type`, as Change Chart Type sets it: its kind and
 * Stacked type, without the series' own types and the secondary axes. A
 * combo preset gives the second half of the series their own type; Custom
 * Combination keeps a combo chart as it is and makes any other chart
 * Clustered Column - Line. A combo chart needs two series, as in Excel.
 * Radar with Markers gives each series without markers the automatic ones,
 * and Radar and Filled Radar take the markers off.
 */
export function withChartType(chart: ChartDefinition, type: ChartType): ChartDefinition {
  if (type.combo === "custom") {
    return isComboChart(chart) ? chart : withChartType(chart, { ...type, combo: "columnLine" });
  }
  const { grouping: _grouping, radarFilled: _filled, axes, ...rest } = chart;
  const { x2: _x2, y2: _y2, x2Title: _x2_title, y2Title: _y2_title, ...primary_axes } = axes ?? {};
  const preset =
    type.combo !== undefined && chart.series.length > 1 ? COMBO_PRESETS[type.combo] : undefined;
  const first_half = Math.ceil(chart.series.length / 2);
  const radar = type.kind === "radar";
  return {
    ...rest,
    kind: type.kind,
    ...(type.grouping === undefined ? {} : { grouping: type.grouping }),
    ...(radar && type.radarStyle === "filled" ? { radarFilled: true } : {}),
    ...(Object.keys(primary_axes).length === 0 ? {} : { axes: primary_axes }),
    ...(preset ? { gapWidth: COMBO_PRESET_GAP_WIDTH, overlap: COMBO_PRESET_OVERLAP } : {}),
    series: chart.series.map(
      (
        { kind: _kind, grouping: _series_grouping, secondaryAxis: _secondary, ...series },
        index,
      ) => {
        if (preset && index >= first_half) return { ...series, ...preset };
        if (!radar) return series;
        const { marker, ...unmarked } = series;
        if (type.radarStyle !== "markers") return unmarked;
        return {
          ...unmarked,
          marker: marker === undefined || marker.symbol === "none" ? {} : marker,
        };
      },
    ),
  };
}

/**
 * Whether `chart` is of chart type `type`: a combo chart is of the preset it
 * matches, else of Custom Combination. A radar is Filled Radar when filled,
 * Radar with Markers when every series draws markers, else Radar.
 */
export function isChartType(chart: ChartDefinition, type: ChartType): boolean {
  if (chart.kind === "radar") {
    if (type.kind !== "radar") return false;
    if (chart.radarFilled === true) return type.radarStyle === "filled";
    const markers =
      chart.series.length > 0 &&
      chart.series.every(({ marker }) => marker !== undefined && marker.symbol !== "none");
    return type.radarStyle === (markers ? "markers" : undefined);
  }
  if (!isComboChart(chart)) {
    return type.combo === undefined && chart.kind === type.kind && chart.grouping === type.grouping;
  }
  if (type.combo === undefined) return false;
  const preset = CHART_KINDS.find(
    (entry) =>
      entry.combo !== undefined &&
      entry.combo !== "custom" &&
      JSON.stringify(chartPlots(withChartType(chart, entry))) === JSON.stringify(chartPlots(chart)),
  );
  return type.combo === (preset?.combo ?? "custom");
}
