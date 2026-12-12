// Excel's Format pane for a chart: Chart Options picks an element (Chart
// Area, Chart Title, Plot Area, an axis, Data Labels or a series), and the
// pane shows that element's sections, Fill, Border (Line for a line), Marker,
// Axis Options, Label Options, Number and Font, under Excel's names. Each
// change is ONE `grid.setChart`, so one undo step.

import { CHART_AUTOMATIC_MARKER_POINTS } from "../chart-automatic.js";
import { chartSeriesKind, isComboChart } from "../chart-definition.js";
import { resolveChartView } from "../charts-live.js";
import { h } from "../dom.js";
import { dropdown, type DropdownOption } from "../dropdown.js";
import type {
  ChartAxis,
  ChartDataLabels,
  ChartDefinition,
  ChartLabelPosition,
  ChartLine,
  ChartMarker,
  ChartRef,
  ChartShape,
  ChartText,
} from "../types/chart.js";
import type { Grid, GridPanel } from "../types/grid.js";
import {
  committingInput,
  panelCheckbox,
  panelField,
  type PanelField,
  panelSection,
  rebuildPanel,
  rejectionMessage,
} from "./panel-dom.js";

/** The element the pane formats: Excel's Chart Options list. */
export type ChartFormatElement =
  | "chartArea"
  | "title"
  | "plotArea"
  | "x"
  | "y"
  | "x2"
  | "y2"
  | "dataLabels"
  | "legend"
  | `series-${number}`;

const MISSING_CHART = "This chart no longer exists.";
const NOT_A_NUMBER = "Enter a number.";
const BAD_BOUNDS = "The Minimum must be less than the Maximum.";

const AUTOMATIC = "";
const NONE = "none";
const SOLID = "solid";
const BUILT_IN = "builtIn";
const CUSTOM = "custom";

/** Excel's Theme Colors, Accent 1 to 6, then a custom color. */
const COLOR_OPTIONS: readonly DropdownOption[] = [
  ...Array.from({ length: 6 }, (_, index): DropdownOption => [
    `accent${index + 1}`,
    `Accent ${index + 1}`,
  ]),
  [CUSTOM, "Custom color"],
];

const DASH_OPTIONS: readonly DropdownOption[] = [
  [AUTOMATIC, "Automatic"],
  ["solid", "Solid"],
  ["roundDot", "Round Dot"],
  ["squareDot", "Square Dot"],
  ["dash", "Dash"],
  ["dashDot", "Dash Dot"],
  ["longDash", "Long Dash"],
  ["longDashDot", "Long Dash Dot"],
  ["longDashDotDot", "Long Dash Dot Dot"],
];

/** Format pane › Line: Compound type, Cap type and Join type, under Excel's names. */
const LINE_STYLE_FIELDS: ReadonlyArray<
  readonly [string, "compound" | "cap" | "join", readonly DropdownOption[]]
> = [
  [
    "Compound type",
    "compound",
    [
      [AUTOMATIC, "Automatic"],
      ["single", "Simple"],
      ["double", "Double"],
      ["thickThin", "Thick Thin"],
      ["thinThick", "Thin Thick"],
      ["triple", "Triple"],
    ],
  ],
  [
    "Cap type",
    "cap",
    [
      [AUTOMATIC, "Automatic"],
      ["square", "Square"],
      ["round", "Round"],
      ["flat", "Flat"],
    ],
  ],
  [
    "Join type",
    "join",
    [
      [AUTOMATIC, "Automatic"],
      ["round", "Round"],
      ["bevel", "Bevel"],
      ["miter", "Miter"],
    ],
  ],
];

/** Series Options › Plot Series On. */
const PLOT_ON_OPTIONS: readonly DropdownOption[] = [
  ["primary", "Primary Axis"],
  ["secondary", "Secondary Axis"],
];

/** Marker Options › Built-in › Type. */
const MARKER_OPTIONS: readonly DropdownOption[] = [
  ["square", "Square"],
  ["diamond", "Diamond"],
  ["triangle", "Triangle"],
  ["x", "X"],
  ["star", "Star"],
  ["dash", "Dash"],
  ["dot", "Dot"],
  ["plus", "Plus"],
  ["circle", "Circle"],
];

const POSITION_LABELS: Readonly<Record<ChartLabelPosition, string>> = {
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

/** The label positions Excel offers for `chart`'s kind. */
function positions_of(chart: ChartDefinition): ChartLabelPosition[] {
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

/** Excel's names for the pane's title and its Chart Options list. */
function element_options(chart: ChartDefinition, names: readonly string[]): DropdownOption[] {
  const round = chart.kind === "pie" || chart.kind === "doughnut";
  const bar = chart.kind === "bar";
  // A combo chart's secondary axes, once a series reads them; the horizontal one once it is drawn.
  const secondary = isComboChart(chart) && chart.series.some((series) => series.secondaryAxis);
  return [
    ["chartArea", "Chart Area"],
    ...(chart.title === undefined ? [] : ([["title", "Chart Title"]] as DropdownOption[])),
    ["plotArea", "Plot Area"],
    ...(round
      ? []
      : ([
          ["x", bar ? "Horizontal (Value) Axis" : "Horizontal (Category) Axis"],
          ["y", bar ? "Vertical (Category) Axis" : "Vertical (Value) Axis"],
        ] as DropdownOption[])),
    ...(secondary && chart.axes?.x2?.hidden === false
      ? ([["x2", "Secondary Horizontal (Category) Axis"]] as DropdownOption[])
      : []),
    ...(secondary ? ([["y2", "Secondary Vertical (Value) Axis"]] as DropdownOption[]) : []),
    ["dataLabels", "Data Labels"],
    ...(chart.legend === "none" ? [] : ([["legend", "Legend"]] as DropdownOption[])),
    ...chart.series.map((series, index): DropdownOption => [
      `series-${index}`,
      `Series "${names[index] ?? series.name ?? `Series${index + 1}`}"`,
    ]),
  ];
}

/** The pane's title, as Excel names it for the element. */
function pane_title(element: ChartFormatElement): string {
  if (element === "chartArea") return "Format Chart Area";
  if (element === "title") return "Format Chart Title";
  if (element === "plotArea") return "Format Plot Area";
  if (element === "dataLabels") return "Format Data Labels";
  if (element === "legend") return "Format Legend";
  if (element === "x" || element === "y" || element === "x2" || element === "y2") {
    return "Format Axis";
  }
  return "Format Data Series";
}

/** `value` without its undefined keys, or undefined when it has none left. */
function compact<T extends object>(value: T): T | undefined {
  const entries = Object.entries(value).filter(([, entry]) => entry !== undefined);
  return entries.length === 0 ? undefined : (Object.fromEntries(entries) as T);
}

/** Copy `target` with `key` set to `value`, or without `key` when `value` is undefined. */
function with_key<T extends object, K extends keyof T>(
  target: T,
  key: K,
  value: T[K] | undefined,
): T {
  const next = { ...target };
  if (value === undefined) delete next[key];
  else next[key] = value;
  return next;
}

/**
 * The Format pane of chart `ref`, opened on `element`. Picking another
 * element runs `reopen`, so the pane's title names it, as Excel's does.
 */
export function formatChartPanel(
  grid: Grid,
  ref: ChartRef,
  element: ChartFormatElement,
  reopen: (element: ChartFormatElement) => void,
): GridPanel {
  return {
    title: pane_title(element),
    render: (body) => {
      const read = (): ChartDefinition | null =>
        grid.getCharts(ref.sheet).find((chart) => chart.id === ref.id) ?? null;
      const commit = (edit: (chart: ChartDefinition) => ChartDefinition): string | null => {
        const chart = read();
        if (chart === null) return MISSING_CHART;
        return rejectionMessage(grid.setChart(edit(chart), ref.sheet));
      };
      const build = (target: HTMLElement): void => {
        const chart = read();
        if (chart === null) {
          target.append(h("p", "sheetwrite-panel-note", MISSING_CHART));
          return;
        }
        // The series names the chart shows, read from their cells.
        const names =
          resolveChartView(grid.store, ref.sheet, ref.id)?.series.map((entry) => entry.name) ?? [];
        target.append(...element_sections(chart, element, commit, reopen, names));
      };
      build(body);
      return grid.on("change", () => rebuildPanel(body, build));
    },
  };
}

type Commit = (edit: (chart: ChartDefinition) => ChartDefinition) => string | null;

function element_sections(
  chart: ChartDefinition,
  element: ChartFormatElement,
  commit: Commit,
  pick: (element: ChartFormatElement) => void,
  names: readonly string[],
): HTMLElement[] {
  const options = element_section(chart, element, pick, names);
  if (element === "title") {
    return [
      options,
      font_section(chart.titleText, (text) =>
        commit((target) => with_key(target, "titleText", text)),
      ),
    ];
  }
  if (element === "chartArea" || element === "plotArea") {
    const edit_shape = (shape: ChartShape | undefined) =>
      commit((target) => with_key(target, element, shape));
    const sections = shape_sections(chart[element], edit_shape, "Border");
    // Home › Font on the chart area sets the font of all of the chart's text.
    if (element === "chartArea") {
      sections.push(
        font_section(chart.text, (text) => commit((target) => with_key(target, "text", text))),
      );
    }
    return [options, ...sections];
  }
  if (element === "x" || element === "y" || element === "x2" || element === "y2") {
    const font = font_section(chart.axes?.[element]?.text, (text) =>
      commit((target) =>
        with_key(
          target,
          "axes",
          compact({
            ...target.axes,
            [element]: compact(with_key({ ...target.axes?.[element] }, "text", text)),
          }),
        ),
      ),
    );
    return [options, ...axis_sections(chart, element, commit), font];
  }
  if (element === "legend") {
    const font = font_section(chart.legendText, (text) =>
      commit((target) => with_key(target, "legendText", text)),
    );
    return [options, ...legend_sections(chart, commit, names), font];
  }
  if (element === "dataLabels") {
    const edit_labels = (labels: ChartDataLabels | undefined) =>
      commit((target) => with_key(target, "dataLabels", labels));
    const labels = chart.dataLabels;
    const sections = label_sections(chart, labels, edit_labels);
    // Labels that show nothing have no text to format.
    if (labels !== undefined) {
      sections.push(
        font_section(labels.text, (text) => edit_labels(with_key({ ...labels }, "text", text))),
      );
    }
    return [options, ...sections];
  }
  const index = Number(element.slice("series-".length));
  const series = chart.series[index];
  if (series === undefined) return [options];
  const edit_series = (
    edit: (series: ChartDefinition["series"][number]) => ChartDefinition["series"][number],
  ) =>
    commit((target) => ({
      ...target,
      series: target.series.map((entry, position) => (position === index ? edit(entry) : entry)),
    }));
  // A combo chart's series takes the options of its own kind.
  const series_kind = chartSeriesKind(chart, index);
  // A radar series is a line with markers, unless the radar is filled, and has no smoothing.
  const radar_line = series_kind === "radar" && chart.radarFilled !== true;
  const line_kind = series_kind === "line" || series_kind === "scatter" || radar_line;
  const series_options: HTMLElement[] = [];
  // Series Options › Plot Series On, in a column, line or area chart, then
  // Series Overlap and Gap Width, which all series of a column or bar chart share.
  const plots_on = chart.kind === "column" || chart.kind === "line" || chart.kind === "area";
  const bars = series_kind === "column" || series_kind === "bar";
  if (plots_on || bars) {
    const options_section = panelSection("Series Options");
    if (plots_on) {
      const plot_on = panelField(
        "Plot Series On",
        dropdown(PLOT_ON_OPTIONS, series.secondaryAxis === true ? "secondary" : "primary"),
        "series-axis",
      );
      plot_on.control.addEventListener("change", () =>
        edit_series((entry) =>
          with_key(entry, "secondaryAxis", plot_on.control.value === "secondary" || undefined),
        ),
      );
      options_section.append(plot_on.element);
    }
    if (bars) {
      const percent = (
        label: string,
        key: "overlap" | "gapWidth",
        low: number,
        high: number,
      ): HTMLElement =>
        number_field(label, `series-${key}`, chart[key], (value) =>
          value !== undefined && (value < low || value > high || !Number.isInteger(value))
            ? `Enter a whole number from ${low} to ${high}.`
            : commit((target) => with_key(target, key, value)),
        );
      options_section.append(
        percent("Series Overlap (%)", "overlap", -100, 100),
        percent("Gap Width (%)", "gapWidth", 0, 500),
      );
    }
    series_options.push(options_section);
  }
  // Series Options › Doughnut Hole Size, which all rings of a doughnut share.
  if (chart.kind === "doughnut") {
    const doughnut = panelSection("Series Options");
    doughnut.append(
      number_field("Doughnut Hole Size (%)", "series-holeSize", chart.holeSize, (value) =>
        value !== undefined && (value < 1 || value > MAX_HOLE_SIZE || !Number.isInteger(value))
          ? `Enter a whole number from 1 to ${MAX_HOLE_SIZE}.`
          : commit((target) => with_key(target, "holeSize", value)),
      ),
    );
    series_options.push(doughnut);
  }
  const sections = shape_sections(
    series,
    (shape) =>
      edit_series((entry) => ({
        ...with_key(with_key(entry, "fill", shape?.fill), "line", shape?.line),
      })),
    line_kind ? "Line" : "Border",
    line_kind,
  );
  if (line_kind) {
    if (!radar_line) {
      const smooth = panelCheckbox("Smoothed line", series.smooth === true, "line-smooth");
      smooth.box.addEventListener("change", () =>
        edit_series((entry) => with_key(entry, "smooth", smooth.box.checked || undefined)),
      );
      sections.at(-1)?.append(smooth.element);
    }
    sections.push(
      ...marker_sections(series.marker, series_kind !== "scatter", (marker) =>
        edit_series((entry) => with_key(entry, "marker", marker)),
      ),
    );
  }
  sections.push(
    ...label_sections({ ...chart, kind: series_kind }, series.dataLabels, (labels) =>
      edit_series((entry) => with_key(entry, "dataLabels", labels)),
    ),
  );
  return [options, ...series_options, ...sections];
}

/** Format Legend › Legend Options: Excel's positions, in its order. */
const LEGEND_POSITION_OPTIONS: readonly DropdownOption[] = [
  ["top", "Top"],
  ["bottom", "Bottom"],
  ["left", "Left"],
  ["right", "Right"],
  ["topRight", "Top Right"],
];

/**
 * Format Legend: Legend Options, with Legend Position and Show the legend
 * without overlapping the chart, and a check box per series for its entry,
 * as Excel deletes a selected entry. A pie's entries name its slices, which
 * the pane cannot read, so they keep their entries.
 */
function legend_sections(
  chart: ChartDefinition,
  commit: Commit,
  names: readonly string[],
): HTMLElement[] {
  const options = panelSection("Legend Options");
  const position = panelField(
    "Legend Position",
    dropdown(LEGEND_POSITION_OPTIONS, chart.legend ?? "bottom"),
    "legend-position",
  );
  position.control.addEventListener("change", () => {
    const legend = position.control.value as NonNullable<ChartDefinition["legend"]>;
    position.setError(commit((target) => ({ ...target, legend })));
  });
  const beside = panelCheckbox(
    "Show the legend without overlapping the chart",
    chart.legendOverlay !== true,
    "legend-beside",
  );
  beside.box.addEventListener("change", () => {
    commit((target) => with_key(target, "legendOverlay", beside.box.checked ? undefined : true));
  });
  options.append(position.element, beside.element);
  if (chart.kind === "pie" || chart.kind === "doughnut") return [options];

  const entries = panelSection("Legend Entries");
  chart.series.forEach((series, index) => {
    const deleted = chart.deletedLegendEntries?.includes(index) === true;
    const row = panelCheckbox(
      names[index] ?? series.name ?? `Series${index + 1}`,
      !deleted,
      `legend-entry-${index}`,
    );
    row.box.addEventListener("change", () => {
      commit((target) => {
        const rest = (target.deletedLegendEntries ?? []).filter((entry) => entry !== index);
        const next = row.box.checked ? rest : [...rest, index].sort((left, right) => left - right);
        return with_key(target, "deletedLegendEntries", next.length === 0 ? undefined : next);
      });
    });
    entries.append(row.element);
  });
  return [options, entries];
}

/** Excel's Chart Options list at the top of the pane. */
function element_section(
  chart: ChartDefinition,
  element: ChartFormatElement,
  pick: (element: ChartFormatElement) => void,
  names: readonly string[],
): HTMLElement {
  const section = panelSection("Chart Options");
  const field = panelField(
    "Element",
    dropdown(element_options(chart, names), element),
    "format-element",
  );
  field.control.addEventListener("change", () => pick(field.control.value as ChartFormatElement));
  section.appendChild(field.element);
  return section;
}

/**
 * A color choice: Excel's Theme Colors Accent 1 to 6, or a custom color in a
 * color input. `apply` receives the model color.
 */
function color_field(
  label: string,
  focus_key: string,
  value: string | undefined,
  apply: (color: string) => void,
): HTMLElement {
  const theme = value !== undefined && value.startsWith("accent");
  const choice = panelField(label, dropdown(COLOR_OPTIONS, theme ? value : CUSTOM), focus_key);
  const custom = h("input", {
    type: "color",
    class: "sheetwrite-panel-control",
    "aria-label": `${label}: custom color`,
    "data-focus-key": `${focus_key}-custom`,
    value: !theme && value !== undefined && value !== NONE ? value : "#4472c4",
    hidden: theme,
  });
  choice.control.addEventListener("change", () => {
    const picked = choice.control.value;
    custom.hidden = picked !== CUSTOM;
    apply(picked === CUSTOM ? custom.value : picked);
  });
  custom.addEventListener("change", () => apply(custom.value));
  choice.element.appendChild(custom);
  return choice.element;
}

/** Font Color's choices: Automatic, Excel's Theme Colors, then a custom color. */
const FONT_COLOR_OPTIONS: readonly DropdownOption[] = [[AUTOMATIC, "Automatic"], ...COLOR_OPTIONS];
/** Excel's font sizes run from 1 to 400 points. */
const MIN_FONT_POINTS = 1;
const MAX_FONT_POINTS = 400;
/** Where a custom Font Color starts: Excel's chart text grey. */
const CUSTOM_FONT_COLOR = "#595959";
/** Excel's Doughnut Hole Size runs from 1 to 90%. */
const MAX_HOLE_SIZE = 90;

/**
 * Home › Font for a chart element: Font Size in points, Font Color, Bold
 * and Italic. Empty and Automatic fields take the chart's text, then Excel's
 * defaults. `apply` receives the element's font, or undefined when it sets
 * nothing.
 */
function font_section(
  text: ChartText | undefined,
  apply: (text: ChartText | undefined) => string | null,
): HTMLElement {
  const section = panelSection("Font");
  const set = <K extends keyof ChartText>(key: K, value: ChartText[K] | undefined) =>
    apply(compact(with_key({ ...text }, key, value)));

  const size = number_field("Font Size (pt)", "font-size", text?.size, (points) =>
    points !== undefined && (points < MIN_FONT_POINTS || points > MAX_FONT_POINTS)
      ? `Enter a size from ${MIN_FONT_POINTS} to ${MAX_FONT_POINTS} points.`
      : set("size", points),
  );

  const color = text?.color;
  const theme = color !== undefined && color.startsWith("accent");
  const choice = panelField(
    "Font Color",
    dropdown(FONT_COLOR_OPTIONS, color === undefined ? AUTOMATIC : theme ? color : CUSTOM),
    "font-color",
  );
  const custom = h("input", {
    type: "color",
    class: "sheetwrite-panel-control",
    "aria-label": "Font Color: custom color",
    "data-focus-key": "font-color-custom",
    value: color !== undefined && !theme ? color : CUSTOM_FONT_COLOR,
    hidden: color === undefined || theme,
  });
  choice.control.addEventListener("change", () => {
    const picked = choice.control.value;
    custom.hidden = picked !== CUSTOM;
    set("color", picked === AUTOMATIC ? undefined : picked === CUSTOM ? custom.value : picked);
  });
  custom.addEventListener("change", () => set("color", custom.value));
  choice.element.appendChild(custom);

  const bold = panelCheckbox("Bold", text?.bold === true, "font-bold");
  bold.box.addEventListener("change", () => set("bold", bold.box.checked || undefined));
  const italic = panelCheckbox("Italic", text?.italic === true, "font-italic");
  italic.box.addEventListener("change", () => set("italic", italic.box.checked || undefined));

  section.append(size, choice.element, bold.element, italic.element);
  return section;
}

/** A number box that commits on Enter or blur; empty is Automatic. */
function number_field(
  label: string,
  focus_key: string,
  value: number | undefined,
  apply: (value: number | undefined) => string | null,
): HTMLElement {
  let field: PanelField<HTMLInputElement> | null = null;
  const input = committingInput(
    value === undefined ? "" : String(value),
    (text) => {
      if (text.trim() === "") return apply(undefined);
      const parsed = Number(text);
      return Number.isFinite(parsed) ? apply(parsed) : NOT_A_NUMBER;
    },
    (message) => field?.setError(message),
  );
  field = panelField(label, input.input, focus_key);
  return field.element;
}

/** Fill and Border (or Line) sections of an area or series. */
function shape_sections(
  shape: ChartShape | undefined,
  apply: (shape: ChartShape | undefined) => string | null,
  border_title: "Border" | "Line",
  without_fill = false,
  /** Prefixes the controls' focus keys, so a marker's Fill and Border differ from its series's. */
  focus_prefix = "",
): HTMLElement[] {
  const sections: HTMLElement[] = [];
  const set_fill = (fill: string | undefined) => apply(compact({ ...shape, fill }));
  if (!without_fill) {
    const fill = panelSection("Fill");
    const kind = shape?.fill === undefined ? AUTOMATIC : shape.fill === NONE ? NONE : SOLID;
    const choice = panelField(
      "Fill",
      dropdown(
        [
          [AUTOMATIC, "Automatic"],
          [NONE, "No fill"],
          [SOLID, "Solid fill"],
        ],
        kind,
      ),
      `${focus_prefix}fill`,
    );
    choice.control.addEventListener("change", () => {
      const value = choice.control.value;
      set_fill(value === AUTOMATIC ? undefined : value === NONE ? NONE : "accent1");
    });
    fill.appendChild(choice.element);
    if (kind === SOLID)
      fill.appendChild(color_field("Color", `${focus_prefix}fill-color`, shape?.fill, set_fill));
    sections.push(fill);
  }

  const line = shape?.line;
  const set_line = (next: ChartLine) => apply(compact({ ...shape, line: compact(next) }));
  const border = panelSection(border_title);
  const kind = line?.color === undefined ? AUTOMATIC : line.color === NONE ? NONE : SOLID;
  const choice = panelField(
    border_title,
    dropdown(
      [
        [AUTOMATIC, "Automatic"],
        [NONE, "No line"],
        [SOLID, "Solid line"],
      ],
      kind,
    ),
    `${focus_prefix}line`,
  );
  choice.control.addEventListener("change", () => {
    const value = choice.control.value;
    set_line({
      ...line,
      color: value === AUTOMATIC ? undefined : value === NONE ? NONE : "accent1",
    });
  });
  border.appendChild(choice.element);
  if (kind === SOLID) {
    border.appendChild(
      color_field("Color", `${focus_prefix}line-color`, line?.color, (color) =>
        set_line({ ...line, color }),
      ),
    );
  }
  if (kind !== NONE) {
    border.appendChild(
      number_field("Width (pt)", `${focus_prefix}line-width`, line?.width, (width) =>
        width !== undefined && width < 0 ? NOT_A_NUMBER : set_line({ ...line, width }),
      ),
    );
    const dash = panelField(
      "Dash type",
      dropdown(DASH_OPTIONS, line?.dash ?? AUTOMATIC),
      `${focus_prefix}dash`,
    );
    dash.control.addEventListener("change", () =>
      set_line({
        ...line,
        dash:
          dash.control.value === AUTOMATIC ? undefined : (dash.control.value as ChartLine["dash"]),
      }),
    );
    border.appendChild(dash.element);
    for (const [label, key, choices] of LINE_STYLE_FIELDS) {
      const field = panelField(
        label,
        dropdown(choices, line?.[key] ?? AUTOMATIC),
        `${focus_prefix}line-${key}`,
      );
      field.control.addEventListener("change", () => {
        const value = field.control.value;
        set_line({ ...line, [key]: value === AUTOMATIC ? undefined : value });
      });
      border.appendChild(field.element);
    }
  }
  sections.push(border);
  return sections;
}

/** Format Data Series › Marker › Marker Options, as Excel offers them. */
const MARKER_KIND_OPTIONS: readonly DropdownOption[] = [
  [AUTOMATIC, "Automatic"],
  [NONE, "None"],
  [BUILT_IN, "Built-in"],
];

/**
 * Marker: Marker Options (Automatic, None, or Built-in with its Type and
 * Size), then the marker's Fill and Border. A line series without a marker
 * shows none, and a scatter series shows its automatic marker.
 */
function marker_sections(
  marker: ChartMarker | undefined,
  line_series: boolean,
  apply: (marker: ChartMarker | undefined) => string | null,
): HTMLElement[] {
  const section = panelSection("Marker Options");
  const kind =
    marker === undefined
      ? line_series
        ? NONE
        : AUTOMATIC
      : marker.symbol === NONE
        ? NONE
        : marker.symbol === undefined && marker.size === undefined
          ? AUTOMATIC
          : BUILT_IN;
  const options = panelField("Marker", dropdown(MARKER_KIND_OPTIONS, kind), "marker-kind");
  options.control.addEventListener("change", () => {
    const value = options.control.value;
    const { fill, line } = marker ?? {};
    const shape = {
      ...(fill === undefined ? {} : { fill }),
      ...(line === undefined ? {} : { line }),
    };
    if (value === NONE) apply({ symbol: NONE });
    else if (value === AUTOMATIC) apply(shape);
    else apply({ ...shape, symbol: "circle", size: CHART_AUTOMATIC_MARKER_POINTS });
  });
  section.append(options.element);
  if (kind === BUILT_IN) {
    const type = panelField(
      "Type",
      dropdown(MARKER_OPTIONS, marker?.symbol ?? "circle"),
      "marker-type",
    );
    type.control.addEventListener("change", () =>
      apply({ ...marker, symbol: type.control.value as ChartMarker["symbol"] }),
    );
    section.append(
      type.element,
      number_field("Size", "marker-size", marker?.size, (size) =>
        apply(compact({ ...marker, size: size === undefined ? undefined : Math.round(size) })),
      ),
    );
  }
  if (kind === NONE) return [section];
  // The marker's Fill and Border edit its own shape, as Format Data Series › Marker does.
  const marker_shape = shape_sections(
    {
      ...(marker?.fill === undefined ? {} : { fill: marker.fill }),
      ...(marker?.line === undefined ? {} : { line: marker.line }),
    },
    (shape) =>
      apply({
        ...with_key(with_key({ ...marker }, "fill", shape?.fill), "line", shape?.line),
      }),
    "Border",
    false,
    "marker",
  );
  return [section, ...marker_shape];
}

/** Label Options: Label Contains, Label Position and the number format. */
function label_sections(
  chart: ChartDefinition,
  labels: ChartDataLabels | undefined,
  apply: (labels: ChartDataLabels | undefined) => string | null,
): HTMLElement[] {
  const section = panelSection("Label Options");
  const round = chart.kind === "pie" || chart.kind === "doughnut";
  const parts: Array<[keyof ChartDataLabels, string]> = [
    ["seriesName", "Series Name"],
    ["category", "Category Name"],
    ["value", "Value"],
    ...(round ? ([["percent", "Percentage"]] as Array<[keyof ChartDataLabels, string]>) : []),
  ];
  for (const [key, label] of parts) {
    const { element, box } = panelCheckbox(label, labels?.[key] === true, `label-${key}`);
    box.addEventListener("change", () =>
      apply(compact({ ...labels, [key]: box.checked || undefined })),
    );
    section.appendChild(element);
  }
  const positions = positions_of(chart);
  if (positions.length > 0) {
    const position = panelField(
      "Label Position",
      dropdown(
        [
          [AUTOMATIC, "Automatic"],
          ...positions.map((name): DropdownOption => [name, POSITION_LABELS[name]]),
        ],
        labels?.position ?? AUTOMATIC,
      ),
      "label-position",
    );
    position.control.addEventListener("change", () =>
      apply({
        ...labels,
        position:
          position.control.value === AUTOMATIC
            ? undefined
            : (position.control.value as ChartLabelPosition),
      }),
    );
    section.appendChild(position.element);
  }
  return [
    section,
    format_section(labels?.numberFormat, (code) => apply({ ...labels, numberFormat: code })),
  ];
}

/** Number › Format Code; empty is Linked to source. */
function format_section(
  code: string | undefined,
  apply: (code: string | undefined) => string | null,
): HTMLElement {
  const section = panelSection("Number");
  let field: PanelField<HTMLInputElement> | null = null;
  const input = committingInput(
    code ?? "",
    (text) => apply(text === "" ? undefined : text),
    (message) => field?.setError(message),
  );
  field = panelField("Format Code", input.input, "number-format");
  section.appendChild(field.element);
  return section;
}

/** Axis Options: Bounds and Units on a value axis, the gridlines, and Number. */
function axis_sections(
  chart: ChartDefinition,
  key: "x" | "y" | "x2" | "y2",
  commit: Commit,
): HTMLElement[] {
  const axis = chart.axes?.[key];
  const apply = (next: ChartAxis | undefined): string | null => {
    if (next?.min !== undefined && next.max !== undefined && next.min >= next.max)
      return BAD_BOUNDS;
    return commit((target) => ({
      ...target,
      axes: compact({ ...target.axes, [key]: next }),
    }));
  };
  const set = <K extends keyof ChartAxis>(name: K, value: ChartAxis[K] | undefined) =>
    apply(compact(with_key({ ...axis }, name, value)));
  const sections: HTMLElement[] = [];
  const value_axis =
    key === "y2" ||
    (key !== "x2" && (chart.kind === "scatter" || (chart.kind === "bar") === (key === "x")));
  if (value_axis) {
    const bounds = panelSection("Axis Options");
    bounds.append(
      number_field("Bounds: Minimum", "axis-min", axis?.min, (value) => set("min", value)),
      number_field("Bounds: Maximum", "axis-max", axis?.max, (value) => set("max", value)),
      number_field("Units: Major", "axis-major", axis?.majorUnit, (value) =>
        value !== undefined && value <= 0 ? NOT_A_NUMBER : set("majorUnit", value),
      ),
    );
    sections.push(bounds);
  } else {
    const options = panelSection("Axis Options");
    const reverse = panelCheckbox(
      "Categories in reverse order",
      axis?.reverse === true,
      "axis-reverse",
    );
    reverse.box.addEventListener("change", () => set("reverse", reverse.box.checked || undefined));
    options.append(reverse.element);
    if (key === "x" && (chart.kind === "line" || chart.kind === "area")) {
      // Axis position › On tick marks; Excel's area charts have it by default.
      const automatic = chart.kind === "area";
      const ticks = panelCheckbox(
        "Axis position: On tick marks",
        axis?.onTickMarks ?? automatic,
        "axis-on-ticks",
      );
      ticks.box.addEventListener("change", () =>
        set("onTickMarks", ticks.box.checked === automatic ? undefined : ticks.box.checked),
      );
      options.append(ticks.element);
    }
    sections.push(options);
  }
  // A radar's category axis draws no gridlines in Excel 16.0.20625, so it has none to set.
  if (chart.kind !== "radar" || value_axis) {
    const gridlines = panelSection("Gridlines");
    // The value axis draws major gridlines by default, but Excel's secondary one does not.
    const value_role = chart.kind !== "scatter" && value_axis && key !== "y2";
    const major = panelCheckbox(
      "Major Gridlines",
      axis?.majorGridlines ?? value_role,
      "gridlines-major",
    );
    major.box.addEventListener("change", () =>
      set("majorGridlines", major.box.checked === value_role ? undefined : major.box.checked),
    );
    const minor = panelCheckbox(
      "Minor Gridlines",
      axis?.minorGridlines === true,
      "gridlines-minor",
    );
    minor.box.addEventListener("change", () =>
      set("minorGridlines", minor.box.checked || undefined),
    );
    gridlines.append(major.element, minor.element);
    sections.push(gridlines);
  }
  // Labels › Label Position; a scatter chart's X axis keeps its labels next to the axis.
  if (chart.kind !== "scatter" || key === "y") {
    const labels = panelSection("Labels");
    const secondary = key === "x2" || key === "y2";
    const position = panelField(
      "Label Position",
      dropdown(
        secondary ? SECONDARY_LABEL_POSITION_OPTIONS : AXIS_LABEL_POSITION_OPTIONS,
        axis?.labelPosition ?? NEXT_TO_AXIS,
      ),
      "axis-label-position",
    );
    position.control.addEventListener("change", () => {
      const value = position.control.value;
      position.setError(
        set(
          "labelPosition",
          value === NEXT_TO_AXIS ? undefined : (value as ChartAxis["labelPosition"]),
        ),
      );
    });
    labels.append(position.element);
    sections.push(labels);
  }
  sections.push(format_section(axis?.numberFormat, (code) => set("numberFormat", code)));
  return sections;
}

/** Format Axis › Labels › Label Position, in Excel's order; Next to Axis is the default. */
const NEXT_TO_AXIS = "nextTo";
const AXIS_LABEL_POSITION_OPTIONS: readonly DropdownOption[] = [
  [NEXT_TO_AXIS, "Next to Axis"],
  ["high", "High"],
  ["low", "Low"],
  ["none", "None"],
];
/** A secondary axis's labels sit next to it or are hidden. */
const SECONDARY_LABEL_POSITION_OPTIONS: readonly DropdownOption[] = [
  [NEXT_TO_AXIS, "Next to Axis"],
  ["none", "None"],
];
