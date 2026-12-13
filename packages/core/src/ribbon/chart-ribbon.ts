// Excel's contextual Chart Design tab: Add Chart Element, Quick Layout,
// Change Colors and Chart Styles for the selected chart. Each pick is one
// `grid.setChart`, so one undo step; `chart-design.ts` holds what it sets.
// The tab comes with the charts add-on, as the chart panel does.

import { chartsInstalled } from "../chart-backend.js";
import { CHART_PALETTES } from "../chart-definition.js";
import {
  applyChartColors,
  applyChartStyle,
  applyQuickLayout,
  chartStyleCount,
  chartStyleNumber,
  type ChartElement,
  chartHasAxisTitles,
  chartHasDataTable,
  quickLayoutCount,
  setChartElement,
} from "../chart-design.js";
import { chartPaletteCss, setChartThemeColors } from "../chart-palette.js";
import { h } from "../dom.js";
import type { ChartDefinition, ChartLabelPosition } from "../types/chart.js";
import type { Grid } from "../types/grid.js";
import type { RibbonGallerySpec, RibbonMenuItem, RibbonTabSpec } from "./command-spec.js";

/** The selected chart's definition, or null. */
function selected_chart(grid: Grid): ChartDefinition | null {
  const ref = grid.getSelectedChart();
  if (ref === null) return null;
  return grid.getCharts(ref.sheet).find((chart) => chart.id === ref.id) ?? null;
}

/** Change the selected chart as one undo step. */
function edit_chart(grid: Grid, edit: (chart: ChartDefinition) => ChartDefinition): void {
  const ref = grid.getSelectedChart();
  const chart = selected_chart(grid);
  if (ref === null || chart === null) return;
  const next = edit(chart);
  if (next !== chart) grid.setChart(next, ref.sheet);
}

/** Excel's Label Position names, by kind group. */
const POSITION_NAMES: Readonly<Record<ChartLabelPosition, string>> = {
  center: "Center",
  insideEnd: "Inside End",
  insideBase: "Inside Base",
  outsideEnd: "Outside End",
  left: "Left",
  right: "Right",
  above: "Above",
  below: "Below",
  bestFit: "Best Fit",
};

function label_positions(chart: ChartDefinition): readonly ChartLabelPosition[] {
  switch (chart.kind) {
    case "column":
    case "bar":
      return ["center", "insideEnd", "insideBase", "outsideEnd"];
    case "line":
    case "scatter":
      return ["center", "left", "right", "above", "below"];
    case "pie":
      return ["center", "insideEnd", "outsideEnd", "bestFit"];
    default:
      return [];
  }
}

const element_item = (label: string, element: ChartElement, on: boolean): RibbonMenuItem => ({
  label,
  run: (grid) => edit_chart(grid, (chart) => setChartElement(chart, element, on)),
});

/** Data Table › With Legend Keys or No Legend Keys: the table, keeping its borders. */
const table_item = (label: string, keys: boolean): RibbonMenuItem => ({
  label: `Data Table › ${label}`,
  run: (grid) =>
    edit_chart(grid, (chart) => ({
      ...chart,
      dataTable: { ...chart.dataTable, legendKeys: keys },
    })),
});

/**
 * Add Chart Element: Excel's submenus, each entry named "Element › Choice".
 * Data labels list the positions of the chart's kind.
 */
function add_chart_element_items(grid: Grid): readonly RibbonMenuItem[] {
  const chart = selected_chart(grid);
  if (chart === null) return [];
  const round = chart.kind === "pie" || chart.kind === "doughnut";
  const legend = (label: string, legend: NonNullable<ChartDefinition["legend"]>) => ({
    label: `Legend › ${label}`,
    run: (target: Grid) => edit_chart(target, (current) => ({ ...current, legend })),
  });
  const labels = (label: string, position?: ChartLabelPosition): RibbonMenuItem => ({
    label: `Data Labels › ${label}`,
    run: (target) =>
      edit_chart(target, (current) => {
        const shown = setChartElement(current, "dataLabels", true);
        return { ...shown, dataLabels: { ...shown.dataLabels, ...(position ? { position } : {}) } };
      }),
  });
  return [
    ...(chartHasAxisTitles(chart.kind)
      ? [
          element_item("Axis Titles › None", "axisTitles", false),
          element_item("Axis Titles › Primary Horizontal and Vertical", "axisTitles", true),
        ]
      : []),
    element_item("Chart Title › None", "chartTitle", false),
    element_item("Chart Title › Above Chart", "chartTitle", true),
    element_item("Data Labels › None", "dataLabels", false),
    ...(label_positions(chart).length === 0
      ? [labels("Show")]
      : label_positions(chart).map((position) => labels(POSITION_NAMES[position], position))),
    ...(chartHasDataTable(chart.kind)
      ? [
          element_item("Data Table › None", "dataTable", false),
          table_item("With Legend Keys", true),
          table_item("No Legend Keys", false),
        ]
      : []),
    ...(round
      ? []
      : [
          element_item("Gridlines › None", "gridlines", false),
          element_item("Gridlines › Primary Major Horizontal", "gridlines", true),
        ]),
    legend("None", "none"),
    legend("Right", "right"),
    legend("Top", "top"),
    legend("Left", "left"),
    legend("Bottom", "bottom"),
  ];
}

/** A schematic of a layout or style in `grid`'s theme colors: a title bar, a plot, labels and a legend. */
function schematic(grid: Grid, chart: ChartDefinition): HTMLElement {
  const picture = h("span", {
    class: "sheetwrite-chart-thumbnail",
    "aria-hidden": "true",
    "data-legend": chart.legend ?? "bottom",
  });
  setChartThemeColors(picture, grid.store.getWorkbook().themeColors);
  picture.toggleAttribute("data-title", chart.title !== undefined);
  picture.toggleAttribute("data-labels", chart.dataLabels !== undefined);
  picture.toggleAttribute("data-dark", chart.chartArea?.fill !== undefined);
  for (let index = 0; index < 3; index++) {
    const bar = h("span");
    bar.style.backgroundColor = chartPaletteCss(chart.colors, index);
    picture.append(bar);
  }
  return picture;
}

/** The selected chart, or a column chart to draw thumbnails from. */
function sample_chart(grid: Grid): ChartDefinition {
  return (
    selected_chart(grid) ?? {
      id: "",
      kind: "column",
      anchor: { row: 0, col: 0, offsetX: 0, offsetY: 0, width: 1, height: 1 },
      series: [],
    }
  );
}

const numbered = (prefix: string, count: number) =>
  Array.from({ length: count }, (_, index) => ({
    value: String(index + 1),
    label: `${prefix} ${index + 1}`,
  }));

const quick_layout: RibbonGallerySpec = {
  kind: "gallery",
  id: "chartQuickLayout",
  label: "Quick Layout",
  icon: "chartQuickLayout",
  availability: "edit",
  // The widest list, Layout 1 to 11; a pie's picks past its own seven change nothing.
  sections: [{ label: "Layouts", items: numbered("Layout", quickLayoutCount("column")) }],
  thumbnail: (grid, value) => schematic(grid, applyQuickLayout(sample_chart(grid), Number(value))),
  apply: (grid, value) => edit_chart(grid, (chart) => applyQuickLayout(chart, Number(value))),
};

/** Excel's palette names in Change Colors. */
function palette_label(palette: string | undefined): string {
  if (palette === undefined) return "Colorful Palette 1";
  const number = palette.replace(/^\D+/, "");
  return palette.startsWith("colorful")
    ? `Colorful Palette ${number}`
    : `Monochromatic Palette ${number}`;
}

/** Colorful Palette 1 has no `colors`; the gallery names it by this value. */
const DEFAULT_PALETTE = "colorful1";

const change_colors: RibbonGallerySpec = {
  kind: "gallery",
  id: "chartChangeColors",
  label: "Change Colors",
  icon: "chartChangeColors",
  availability: "edit",
  sections: [
    {
      label: "Colorful",
      items: [DEFAULT_PALETTE, ...CHART_PALETTES.filter((name) => name.startsWith("colorful"))].map(
        (value) => ({ value, label: palette_label(value === DEFAULT_PALETTE ? undefined : value) }),
      ),
    },
    {
      label: "Monochromatic",
      items: CHART_PALETTES.filter((name) => name.startsWith("monochromatic")).map((value) => ({
        value,
        label: palette_label(value),
      })),
    },
  ],
  thumbnail: (grid, value) => {
    const strip = h("span", { class: "sheetwrite-chart-palette", "aria-hidden": "true" });
    setChartThemeColors(strip, grid.store.getWorkbook().themeColors);
    const palette = value === DEFAULT_PALETTE ? undefined : (value as ChartDefinition["colors"]);
    for (let index = 0; index < 6; index++) {
      const swatch = strip.appendChild(h("span"));
      swatch.style.backgroundColor = chartPaletteCss(palette, index);
    }
    return strip;
  },
  selected: (grid) => {
    const chart = selected_chart(grid);
    return chart === null ? null : (chart.colors ?? DEFAULT_PALETTE);
  },
  apply: (grid, value) =>
    edit_chart(grid, (chart) =>
      applyChartColors(
        chart,
        value === DEFAULT_PALETTE ? undefined : (value as ChartDefinition["colors"]),
      ),
    ),
};

const chart_styles: RibbonGallerySpec = {
  kind: "gallery",
  id: "chartStyles",
  label: "Chart Styles",
  icon: "chartStyles",
  availability: "edit",
  sections: [{ label: "Styles", items: numbered("Style", chartStyleCount("line")) }],
  thumbnail: (grid, value) => schematic(grid, applyChartStyle(sample_chart(grid), Number(value))),
  selected: (grid) => {
    const chart = selected_chart(grid);
    const number = chart === null ? null : chartStyleNumber(chart);
    return number === null ? null : String(number);
  },
  apply: (grid, value) => edit_chart(grid, (chart) => applyChartStyle(chart, Number(value))),
};

export const CHART_DESIGN_TAB: RibbonTabSpec = {
  label: "Chart Design",
  shortLabel: "Chart",
  keyTip: "JC",
  contextual: (grid) => chartsInstalled() && selected_chart(grid) !== null,
  reduceOrder: ["chartStyles", "chartLayouts"],
  groups: [
    {
      id: "chartLayouts",
      label: "Chart Layouts",
      icon: "chartAddElement",
      layout: "flow",
      controls: [
        {
          kind: "menu",
          id: "chartAddElement",
          label: "Add Chart Element",
          icon: "chartAddElement",
          keyTip: "A",
          availability: "edit",
          large: true,
          items: add_chart_element_items,
        },
        quick_layout,
      ],
    },
    {
      id: "chartStyles",
      label: "Chart Styles",
      icon: "chartStyles",
      layout: "flow",
      controls: [change_colors, chart_styles],
    },
  ],
};
