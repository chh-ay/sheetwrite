// Excel's Home › Styles › Conditional Formatting menu: Highlight Cells Rules
// and Top/Bottom Rules, which open Excel's small rule dialogs, the Data Bars,
// Color Scales and Icon Sets presets, which apply at once, and Clear Rules.
// A new rule covers the selection's areas and comes first, as Excel puts a
// new rule at the top of Manage Rules.

import { shiftA1Refs } from "../a1.js";
import type { RuleDialogSpec } from "../conditional-format-dialog.js";
import { ruleOverAreas } from "../conditional-format.js";
import { dialogCodeOf, dialogHostOf } from "../grid-dialogs.js";
import { selectionRanges } from "../panels/chart-model.js";
import { selectionCell } from "../selection.js";
import { rangesIntersect } from "../store/ranges.js";
import type {
  CellStyle,
  ConditionalDatePeriod,
  ConditionalFormatPredicate,
  ConditionalFormatRule,
  ConditionalIconSetName,
  ConditionalOperand,
} from "../types/cell.js";
import type { Range } from "../types/coordinates.js";
import type { Grid } from "../types/grid.js";
import { subtractRanges } from "../validation-transfer.js";
import type { RibbonCommandItem, RibbonMenuItem, RibbonMenuSpec } from "./command-spec.js";

/** The selection's areas, in selection order, and the cell a typed formula is written for. */
interface Target {
  readonly areas: readonly [Range, ...Range[]];
  readonly active: { readonly row: number; readonly col: number };
}

function selection_target(grid: Grid): Target | null {
  const selection = grid.getSelection();
  const areas = selectionRanges(selection, grid.store.getWorkbook().sheets);
  if (areas === null) return null;
  const first = areas[0];
  const active = selectionCell(selection) ?? first.start;
  return { areas, active: { row: active.row, col: active.col } };
}

function sheet_rules(grid: Grid): readonly ConditionalFormatRule[] {
  const sheet = grid.getActiveSheet();
  return (
    grid.store.getWorkbook().sheets.find((candidate) => candidate.id === sheet)
      ?.conditionalFormats ?? []
  );
}

/** Put `when` over the selection, first in priority, as one undo step. */
function add_rule(
  grid: Grid,
  target: Target,
  when: ConditionalFormatPredicate,
  style: CellStyle = {},
): void {
  const [range, ...rest] = target.areas;
  const rule: ConditionalFormatRule = {
    range,
    ...(rest.length > 0 ? { ranges: rest } : {}),
    when,
    style,
  };
  grid.setConditionalFormats([rule, ...sheet_rules(grid)]);
}

const preset =
  (when: ConditionalFormatPredicate) =>
  (grid: Grid): void => {
    const target = selection_target(grid);
    if (target !== null) add_rule(grid, target, when);
  };

/**
 * A typed value as Excel reads it in these dialogs: a number, a formula
 * (`=`), whose relative references are written for the active cell and are
 * moved to the rule's top-left cell here, or text, which becomes `="text"`.
 */
function typed_operand(text: string, target: Target): ConditionalOperand {
  if (text.startsWith("=")) {
    const anchor = target.areas[0].start;
    return shiftA1Refs(text, anchor.row - target.active.row, anchor.col - target.active.col);
  }
  const number = Number(text);
  if (text !== "" && Number.isFinite(number)) return number;
  return `="${text.replaceAll('"', '""')}"`;
}

/** A dialog row: it opens `spec` and, on OK, adds the rule `build` makes of the answers. */
function dialog_item(
  label: string,
  key_tip: string,
  spec: RuleDialogSpec,
  build: (
    values: readonly string[],
    choice: string | undefined,
    target: Target,
  ) => ConditionalFormatPredicate,
): RibbonCommandItem {
  return {
    label,
    keyTip: key_tip,
    run: async (grid) => {
      const host = dialogHostOf(grid);
      const load = dialogCodeOf(grid);
      const target = selection_target(grid);
      if (host === undefined || load === undefined || target === null) return;
      const [code, rules] = await Promise.all([load(), import("../conditional-format-dialog.js")]);
      const answer = await rules.ruleDialog(code, host, spec);
      if (answer === null) return;
      add_rule(grid, target, build(answer.values, answer.choice, target), answer.style);
    },
  };
}

const compare_item = (
  label: string,
  key_tip: string,
  operator: "greaterThan" | "lessThan" | "equal",
  words: string,
): RibbonCommandItem =>
  dialog_item(
    `${label}…`,
    key_tip,
    { title: label, prompt: `Format cells that are ${words}:`, values: [{ label: "", value: "" }] },
    ([value = ""], _choice, target) => ({
      kind: "compare",
      operator,
      value: typed_operand(value, target),
    }),
  );

const DATE_PERIODS: readonly (readonly [ConditionalDatePeriod, string])[] = [
  ["yesterday", "Yesterday"],
  ["today", "Today"],
  ["tomorrow", "Tomorrow"],
  ["last7Days", "In the last 7 days"],
  ["lastWeek", "Last week"],
  ["thisWeek", "This week"],
  ["nextWeek", "Next week"],
  ["lastMonth", "Last month"],
  ["thisMonth", "This month"],
  ["nextMonth", "Next month"],
];

const HIGHLIGHT_ITEMS: readonly RibbonMenuItem[] = [
  compare_item("Greater Than", "G", "greaterThan", "GREATER THAN"),
  compare_item("Less Than", "L", "lessThan", "LESS THAN"),
  dialog_item(
    "Between…",
    "B",
    {
      title: "Between",
      prompt: "Format cells that are BETWEEN:",
      values: [
        { label: "", value: "" },
        { label: "and", value: "" },
      ],
    },
    ([min = "", max = ""], _choice, target) => ({
      kind: "compare",
      operator: "between",
      min: typed_operand(min, target),
      max: typed_operand(max, target),
    }),
  ),
  compare_item("Equal To", "E", "equal", "EQUAL TO"),
  dialog_item(
    "Text that Contains…",
    "T",
    {
      title: "Text That Contains",
      prompt: "Format cells that contain the text:",
      values: [{ label: "", value: "" }],
    },
    ([text = ""]) => ({ kind: "contains", text }),
  ),
  dialog_item(
    "A Date Occurring…",
    "A",
    {
      title: "A Date Occurring",
      prompt: "Format cells that contain a date occurring:",
      values: [],
      choice: { options: DATE_PERIODS, value: "yesterday" },
    },
    (_values, choice) => ({
      kind: "date",
      period: (choice ?? "yesterday") as ConditionalDatePeriod,
    }),
  ),
  dialog_item(
    "Duplicate Values…",
    "D",
    {
      title: "Duplicate Values",
      prompt: "Format cells that contain:",
      values: [],
      choice: {
        options: [
          ["duplicates", "Duplicate"],
          ["unique", "Unique"],
        ],
        value: "duplicates",
      },
      with: "values with",
    },
    (_values, choice) => ({ kind: choice === "unique" ? "unique" : "duplicates" }),
  ),
];

const top_item = (bottom: boolean, percent: boolean, key_tip: string): RibbonCommandItem => {
  const title = `${bottom ? "Bottom" : "Top"} 10${percent ? "%" : " Items"}`;
  return dialog_item(
    `${title}…`,
    key_tip,
    {
      title,
      prompt: `Format cells that rank in the ${bottom ? "BOTTOM" : "TOP"}:`,
      values: [
        { label: "", value: "10", max: percent ? 100 : 1_000, ...(percent ? { suffix: "%" } : {}) },
      ],
    },
    ([rank = "10"]) => ({
      kind: "top",
      rank: Number(rank),
      ...(percent ? { percent: true } : {}),
      ...(bottom ? { bottom: true } : {}),
    }),
  );
};

const average_item = (below: boolean, key_tip: string): RibbonCommandItem => {
  const title = `${below ? "Below" : "Above"} Average`;
  return dialog_item(
    `${title}…`,
    key_tip,
    {
      title,
      prompt: `Format cells that are ${below ? "BELOW" : "ABOVE"} AVERAGE:`,
      values: [],
      with: "for the selected range with",
    },
    () => (below ? { kind: "average", below: true } : { kind: "average" }),
  );
};

const TOP_BOTTOM_ITEMS: readonly RibbonMenuItem[] = [
  top_item(false, false, "T"),
  top_item(false, true, "P"),
  top_item(true, false, "B"),
  top_item(true, true, "O"),
  average_item(false, "A"),
  average_item(true, "V"),
];

/** Excel's data bar colours, in its gallery order. */
const BAR_COLORS: readonly (readonly [string, string])[] = [
  ["Blue", "#638EC6"],
  ["Green", "#63C384"],
  ["Red", "#FF555A"],
  ["Orange", "#FFB628"],
  ["Light Blue", "#008AEF"],
  ["Purple", "#D6007B"],
];

function bar_thumbnail(color: string, gradient: boolean): () => HTMLElement {
  return () => {
    const box = document.createElement("span");
    box.className = "sheetwrite-ribbon-preset";
    box.dataset.kind = "dataBar";
    for (const length of [100, 70, 40]) {
      const bar = document.createElement("span");
      bar.style.width = `${length}%`;
      bar.style.background = gradient ? `linear-gradient(to right, ${color}, #FFFFFF)` : color;
      // A gradient bar has a border in its colour, as Excel's presets do.
      if (gradient) bar.style.border = `1px solid ${color}`;
      box.append(bar);
    }
    return box;
  };
}

const bar_item = ([name, color]: readonly [string, string], gradient: boolean): RibbonMenuItem => ({
  label: `${name} Data Bar (${gradient ? "Gradient" : "Solid"} Fill)`,
  thumbnail: bar_thumbnail(color, gradient),
  run: preset({
    kind: "dataBar",
    min: { type: "autoMin" },
    max: { type: "autoMax" },
    color,
    ...(gradient ? { borderColor: color } : { gradient: false }),
  }),
});

const DATA_BAR_ITEMS: readonly RibbonMenuItem[] = [
  ...BAR_COLORS.map((color) => bar_item(color, true)),
  ...BAR_COLORS.map((color) => bar_item(color, false)),
];

const GREEN = "#63BE7B";
const YELLOW = "#FFEB84";
const RED = "#F8696B";
const WHITE = "#FCFCFF";
const BLUE = "#5A8AC6";
const PALE_YELLOW = "#FFEF9C";

/** Excel's colour scales: their names, and the colours from the highest numbers down. */
const COLOR_SCALES: readonly (readonly [string, readonly string[]])[] = [
  ["Green - Yellow - Red", [GREEN, YELLOW, RED]],
  ["Red - Yellow - Green", [RED, YELLOW, GREEN]],
  ["Green - White - Red", [GREEN, WHITE, RED]],
  ["Red - White - Green", [RED, WHITE, GREEN]],
  ["Blue - White - Red", [BLUE, WHITE, RED]],
  ["Red - White - Blue", [RED, WHITE, BLUE]],
  ["White - Red", [WHITE, RED]],
  ["Red - White", [RED, WHITE]],
  ["Green - White", [GREEN, WHITE]],
  ["White - Green", [WHITE, GREEN]],
  ["Green - Yellow", [GREEN, PALE_YELLOW]],
  ["Yellow - Green", [PALE_YELLOW, GREEN]],
];

const scale_item = ([name, colors]: readonly [string, readonly string[]]): RibbonMenuItem => {
  const high = colors[0] ?? WHITE;
  const low = colors.at(-1) ?? WHITE;
  const points = [
    { type: "min" as const, color: low },
    ...(colors.length === 3
      ? [{ type: "percentile" as const, value: 50, color: colors[1] ?? WHITE }]
      : []),
    { type: "max" as const, color: high },
  ];
  return {
    label: `${name} Color Scale`,
    thumbnail: () => {
      const box = document.createElement("span");
      box.className = "sheetwrite-ribbon-preset";
      box.dataset.kind = "colorScale";
      for (const color of colors) {
        const band = document.createElement("span");
        band.style.background = color;
        box.append(band);
      }
      return box;
    },
    run: preset({ kind: "colorScale", points }),
  };
};

/** Excel's icon sets, in its gallery order: Directional, Shapes, Indicators, Ratings. */
const ICON_SETS: readonly (readonly [ConditionalIconSetName, string])[] = [
  ["3Arrows", "3 Arrows (Colored)"],
  ["3ArrowsGray", "3 Arrows (Gray)"],
  ["3Triangles", "3 Triangles"],
  ["4ArrowsGray", "4 Arrows (Gray)"],
  ["4Arrows", "4 Arrows (Colored)"],
  ["5ArrowsGray", "5 Arrows (Gray)"],
  ["5Arrows", "5 Arrows (Colored)"],
  ["3TrafficLights1", "3 Traffic Lights (Unrimmed)"],
  ["3TrafficLights2", "3 Traffic Lights (Rimmed)"],
  ["3Signs", "3 Signs"],
  ["4TrafficLights", "4 Traffic Lights"],
  ["4RedToBlack", "Red To Black"],
  ["3Symbols", "3 Symbols (Circled)"],
  ["3Symbols2", "3 Symbols (Uncircled)"],
  ["3Flags", "3 Flags"],
  ["3Stars", "3 Stars"],
  ["4Rating", "4 Ratings"],
  ["5Quarters", "5 Quarters"],
  ["5Rating", "5 Ratings"],
  ["5Boxes", "5 Boxes"],
];

/** The size of one icon in a thumbnail, in CSS pixels, as a cell of the default height draws it. */
const THUMBNAIL_ICON_PX = 16;

/** The set's icons, highest first, drawn once the cell drawing code has loaded. */
function icon_thumbnail(set: ConditionalIconSetName, count: number): HTMLElement {
  const canvas = document.createElement("canvas");
  canvas.className = "sheetwrite-ribbon-preset";
  canvas.dataset.kind = "iconSet";
  const scale = window.devicePixelRatio || 1;
  canvas.width = Math.round(count * THUMBNAIL_ICON_PX * scale);
  canvas.height = Math.round((THUMBNAIL_ICON_PX + 2) * scale);
  void import("../conditional-draw.js").then((draw) => {
    const ctx = canvas.getContext("2d");
    if (ctx === null) return;
    ctx.scale(scale, scale);
    for (let slot = 0; slot < count; slot += 1) {
      draw.conditionalDrawing.paintConditionalIcon(
        ctx,
        { set, index: count - 1 - slot },
        [slot * THUMBNAIL_ICON_PX - 2, 0, THUMBNAIL_ICON_PX + 2],
        1,
      );
    }
  });
  return canvas;
}

const icon_item = ([set, label]: readonly [ConditionalIconSetName, string]): RibbonMenuItem => {
  const count = Number(set[0]);
  const step = 100 / count;
  return {
    label,
    thumbnail: () => icon_thumbnail(set, count),
    run: preset({
      kind: "iconSet",
      icons: set,
      thresholds: Array.from({ length: count }, (_, index) => ({
        type: "percent" as const,
        value: Math.round(index * step),
      })),
    }),
  };
};

/** Every rule without the selected cells, as Excel's Clear Rules from Selected Cells. */
function clear_selected(grid: Grid): void {
  const target = selection_target(grid);
  if (target === null) return;
  const rules: ConditionalFormatRule[] = [];
  for (const rule of sheet_rules(grid)) {
    const areas = [rule.range, ...(rule.ranges ?? [])];
    if (!areas.some((area) => target.areas.some((cut) => rangesIntersect(area, cut)))) {
      rules.push(rule);
      continue;
    }
    const kept = ruleOverAreas(
      rule,
      areas.flatMap((area) => subtractRanges(area, target.areas)),
    );
    if (kept !== undefined) rules.push(kept);
  }
  grid.setConditionalFormats(rules);
}

const CLEAR_ITEMS: readonly RibbonMenuItem[] = [
  { label: "Clear Rules from Selected Cells", keyTip: "S", run: clear_selected },
  {
    label: "Clear Rules from Entire Sheet",
    keyTip: "E",
    run: (grid) => grid.setConditionalFormats([]),
  },
];

/** Excel's Home › Styles › Conditional Formatting. */
export const conditionalFormattingMenu: RibbonMenuSpec = {
  kind: "menu",
  id: "conditionalFormatting",
  label: "Conditional Formatting",
  icon: "conditionalFormatting",
  availability: "edit",
  large: true,
  keyTip: "L",
  items: [
    {
      label: "Highlight Cells Rules",
      icon: "highlightCellsRules",
      keyTip: "H",
      items: HIGHLIGHT_ITEMS,
    },
    { label: "Top/Bottom Rules", icon: "topBottomRules", keyTip: "T", items: TOP_BOTTOM_ITEMS },
    { label: "Data Bars", icon: "dataBars", keyTip: "D", items: DATA_BAR_ITEMS },
    {
      label: "Color Scales",
      icon: "colorScales",
      keyTip: "S",
      items: COLOR_SCALES.map(scale_item),
    },
    { label: "Icon Sets", icon: "iconSets", keyTip: "I", items: ICON_SETS.map(icon_item) },
    { label: "Clear Rules", icon: "clearRules", keyTip: "C", items: CLEAR_ITEMS },
  ],
};
