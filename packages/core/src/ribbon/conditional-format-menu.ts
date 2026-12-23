// Excel's Home › Styles › Conditional Formatting menu: Highlight Cells Rules
// and Top/Bottom Rules, which open Excel's small rule dialogs, the Data Bars,
// Color Scales and Icon Sets presets, which apply at once, Clear Rules, and
// New Rule and Manage Rules, which open Excel's rule dialogs. A new rule
// covers the selection's areas and comes first, as Excel puts a new rule at
// the top of Manage Rules.

import { shiftA1Refs } from "../a1.js";
import type { RuleDialogResult, RuleDialogSpec } from "../conditional-format-dialog.js";
import { ICON_SET_NAMES, iconCount, rulePicture } from "../conditional-format-pictures.js";
import { ruleOverAreas } from "../conditional-format.js";
import type {
  manageRulesCommand,
  newRuleCommand,
  RuleType,
  RulesDialogContext,
  ValuesStyle,
} from "../conditional-rules-dialog.js";
import { conditionalPreviewOf, dialogCodeOf, dialogHostOf } from "../grid-dialogs.js";
import type { IconName } from "../icons/icon-names.js";
import { selectionRanges } from "../panels/chart-model.js";
import { selectionCell } from "../selection.js";
import { normalizedRange, rangesIntersect } from "../store/ranges.js";
import type {
  ConditionalDatePeriod,
  ConditionalFormatPredicate,
  ConditionalFormatRule,
  ConditionalIconSetName,
  ConditionalOperand,
} from "../types/cell.js";
import type { Range } from "../types/coordinates.js";
import type { Grid } from "../types/grid.js";
import { PLAIN_LOOK } from "../types/painted-style.js";
import type { Style } from "../types/style.js";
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

/** `when` over the target's areas, with `style`. */
function rule_over(
  target: Target,
  when: ConditionalFormatPredicate,
  style: Style = {},
): ConditionalFormatRule {
  const [range, ...rest] = target.areas;
  return { range, ...(rest.length > 0 ? { ranges: rest } : {}), when, style };
}

/** Put `when` over the selection, first in priority, as one undo step. */
function add_rule(
  grid: Grid,
  target: Target,
  when: ConditionalFormatPredicate,
  style: Style = {},
): void {
  grid.setConditionalFormats([rule_over(target, when, style), ...sheet_rules(grid)]);
}

/** Whether `rule` covers exactly `areas`, in any order. */
function covers_exactly(rule: ConditionalFormatRule, areas: readonly Range[]): boolean {
  const key = (area: Range): string => {
    const { start, end } = normalizedRange(area);
    return `${start.row},${start.col},${end.row},${end.col}`;
  };
  const own = [rule.range, ...(rule.ranges ?? [])].map(key).sort();
  const wanted = areas.map(key).sort();
  return own.length === wanted.length && own.every((entry, index) => entry === wanted[index]);
}

/**
 * A preset over the selection. A data bar replaces a data bar that covers
 * exactly the selection, in its place, as picking Solid Fill after Gradient
 * Fill does in Excel 16.0.20625; other presets add a rule.
 */
const preset =
  (when: ConditionalFormatPredicate) =>
  (grid: Grid): void => {
    const target = selection_target(grid);
    if (target === null) return;
    const rules = sheet_rules(grid);
    const replaced =
      when.kind === "dataBar"
        ? rules.findIndex(
            (rule) => rule.when.kind === "dataBar" && covers_exactly(rule, target.areas),
          )
        : -1;
    if (replaced < 0) {
      add_rule(grid, target, when);
      return;
    }
    const replacement = rule_over(target, when);
    grid.setConditionalFormats(
      rules.map((rule, index) => (index === replaced ? replacement : rule)),
    );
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

/** What a dialog asks for, or how to work it out from the selection as it opens. */
type SpecSource = RuleDialogSpec | ((grid: Grid, target: Target) => Promise<RuleDialogSpec>);

/**
 * A dialog row: it opens `spec`, shows the rule `build` makes of the answers
 * on the sheet while it is open, and on OK adds that rule.
 */
function dialog_item(
  label: string,
  key_tip: string,
  spec: SpecSource,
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
      const code = dialogCodeOf(grid);
      const target = selection_target(grid);
      if (host === undefined || code === undefined || target === null) return;
      const preview = conditionalPreviewOf(grid);
      const [rules, asked] = await Promise.all([
        import("../conditional-format-dialog.js"),
        typeof spec === "function" ? spec(grid, target) : spec,
      ]);
      let answer: RuleDialogResult | null;
      try {
        answer = await rules.ruleDialog(code, host, asked, (shown) =>
          preview?.(
            shown && rule_over(target, build(shown.values, shown.choice, target), shown.style),
          ),
        );
      } finally {
        preview?.(null);
      }
      if (answer === null) return;
      add_rule(grid, target, build(answer.values, answer.choice, target), answer.style);
    },
  };
}

/** A number as a value box shows it: at most 15 significant digits, as Excel keeps. */
function number_text(value: number): string {
  return String(Number(value.toPrecision(15)));
}

/**
 * The selection's lowest and highest numbers, from which Greater Than, Less
 * Than and Between open, so the rule shows on the cells at once, as in
 * Excel; null when the selection holds no number.
 */
async function number_span(grid: Grid): Promise<{ min: number; max: number } | null> {
  const summary = await grid.summarizeSelection();
  if (summary === null || summary.min === null || summary.max === null) return null;
  return { min: summary.min, max: summary.max };
}

/** The active cell's text; Text That Contains opens on it, and empty on any other value. */
function active_text(grid: Grid, target: Target): string {
  const value = grid.store.getCell({ sheet: target.areas[0].sheet, ...target.active }).resolved;
  return typeof value === "string" ? value : "";
}

/**
 * Greater Than, Less Than or Equal To. Each opens on the midpoint of the
 * selection's lowest and highest numbers, and empty without a number, as
 * Excel 16.0.20625 does (Equal To too: 55 for 11 to 99, not the active cell).
 */
const compare_item = (
  label: string,
  key_tip: string,
  operator: "greaterThan" | "lessThan" | "equal",
  words: string,
): RibbonCommandItem =>
  dialog_item(
    `${label}…`,
    key_tip,
    async (grid) => {
      const span = await number_span(grid);
      const value = span === null ? "" : number_text((span.min + span.max) / 2);
      return {
        title: label,
        prompt: `Format cells that are ${words}:`,
        values: [{ label: "", value }],
      };
    },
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
    // A quarter and three quarters of the way from the selection's lowest
    // number to its highest.
    async (grid) => {
      const span = await number_span(grid);
      const at = (share: number): string =>
        span === null ? "" : number_text(span.min + (span.max - span.min) * share);
      return {
        title: "Between",
        prompt: "Format cells that are BETWEEN:",
        values: [
          { label: "", value: at(0.25) },
          { label: "and", value: at(0.75) },
        ],
      };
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
    async (grid, target) => ({
      title: "Text That Contains",
      prompt: "Format cells that contain the text:",
      values: [{ label: "", value: active_text(grid, target) }],
    }),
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

/** A preset row: its picture is the rule's own, and a pick adds the rule. */
const preset_item = (label: string, when: ConditionalFormatPredicate): RibbonMenuItem => ({
  label,
  thumbnail: () => rulePicture(when, PLAIN_LOOK),
  run: preset(when),
});

const bar_item = ([name, color]: readonly [string, string], gradient: boolean): RibbonMenuItem =>
  preset_item(`${name} Data Bar (${gradient ? "Gradient" : "Solid"} Fill)`, {
    kind: "dataBar",
    min: { type: "autoMin" },
    max: { type: "autoMax" },
    color,
    ...(gradient ? { borderColor: color } : { gradient: false }),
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

const scale_item = ([name, colors]: readonly [string, readonly string[]]): RibbonMenuItem =>
  preset_item(`${name} Color Scale`, {
    kind: "colorScale",
    points: [
      { type: "min", color: colors.at(-1) ?? WHITE },
      ...(colors.length === 3
        ? [{ type: "percentile" as const, value: 50, color: colors[1] ?? WHITE }]
        : []),
      { type: "max", color: colors[0] ?? WHITE },
    ],
  });

const icon_item = ([set, label]: readonly [ConditionalIconSetName, string]): RibbonMenuItem => {
  const count = iconCount(set);
  return preset_item(label, {
    kind: "iconSet",
    icons: set,
    thresholds: Array.from({ length: count }, (_, index) => ({
      type: "percent" as const,
      value: Math.round((index * 100) / count),
    })),
  });
};

/**
 * The areas a rule keeps after Clear Rules from Selected Cells, in Excel's
 * order: each area's pieces from top to bottom, then left and right. When
 * `single_cell_last`, a first piece of one cell goes last, so A1:A8 without
 * A2 leaves `A3:A8,A1`.
 */
function kept_areas(
  areas: readonly Range[],
  cuts: readonly Range[],
  single_cell_last: boolean,
): Range[] {
  const pieces = areas.flatMap((area) => subtractRanges(area, cuts));
  const [first, ...rest] = pieces;
  const moves_last =
    single_cell_last &&
    first !== undefined &&
    rest.length > 0 &&
    first.start.row === first.end.row &&
    first.start.col === first.end.col;
  return moves_last ? [...rest, first] : pieces;
}

/**
 * Every rule without the selected cells, as Excel's Clear Rules from
 * Selected Cells. Excel keeps the rules over the same cells in one block,
 * and a block that holds a data bar or a colour scale lists a first area of
 * one cell last, for every rule in it (verified in Excel 16.0.20625).
 */
function clear_selected(grid: Grid): void {
  const target = selection_target(grid);
  if (target === null) return;
  const before = sheet_rules(grid);
  const rules: ConditionalFormatRule[] = [];
  for (const rule of before) {
    const areas = [rule.range, ...(rule.ranges ?? [])];
    if (!areas.some((area) => target.areas.some((cut) => rangesIntersect(area, cut)))) {
      rules.push(rule);
      continue;
    }
    const single_cell_last = before.some(
      (other) =>
        (other.when.kind === "dataBar" || other.when.kind === "colorScale") &&
        covers_exactly(other, areas),
    );
    const kept = ruleOverAreas(rule, kept_areas(areas, target.areas, single_cell_last));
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

/** What New Rule and Manage Rules work on: the active sheet's rules and the selection. */
function rules_context(grid: Grid): RulesDialogContext | null {
  const host = dialogHostOf(grid);
  const code = dialogCodeOf(grid);
  const target = selection_target(grid);
  if (host === undefined || code === undefined || target === null) return null;
  return {
    host,
    code,
    sheet: grid.getActiveSheet(),
    sheets: grid.store.getWorkbook().sheets,
    selection: target.areas,
    active: target.active,
    rules: () => sheet_rules(grid),
    commit: (rules) => grid.setConditionalFormats(rules),
    preview: (rule) => conditionalPreviewOf(grid)?.(rule),
  };
}

/** The rule dialogs' commands, from their lazy chunk. */
interface RulesDialogs {
  readonly newRuleCommand: typeof newRuleCommand;
  readonly manageRulesCommand: typeof manageRulesCommand;
}

/** A row that opens one of the rule dialogs, which load on first use. */
const rules_item = (
  label: string,
  key_tip: string,
  open: (dialogs: RulesDialogs, context: RulesDialogContext) => Promise<void>,
  icon?: IconName,
): RibbonCommandItem => ({
  label,
  keyTip: key_tip,
  ...(icon === undefined ? {} : { icon }),
  run: async (grid) => {
    const context = rules_context(grid);
    if (context === null) return;
    await open(await import("../conditional-rules-dialog.js"), context);
  },
});

/** More Rules…: New Formatting Rule on the rule type, and format style, of its submenu. */
const more_rules = (type: RuleType, values?: ValuesStyle): RibbonCommandItem =>
  rules_item("More Rules…", "M", (dialogs, context) =>
    dialogs.newRuleCommand(context, type, values),
  );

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
      items: [...HIGHLIGHT_ITEMS, more_rules("contain")],
    },
    {
      label: "Top/Bottom Rules",
      icon: "topBottomRules",
      keyTip: "T",
      items: [...TOP_BOTTOM_ITEMS, more_rules("top")],
    },
    {
      label: "Data Bars",
      icon: "dataBars",
      keyTip: "D",
      items: [...DATA_BAR_ITEMS, more_rules("values", "dataBar")],
    },
    {
      label: "Color Scales",
      icon: "colorScales",
      keyTip: "S",
      items: [...COLOR_SCALES.map(scale_item), more_rules("values", "scale2")],
    },
    {
      label: "Icon Sets",
      icon: "iconSets",
      keyTip: "I",
      items: [...ICON_SET_NAMES.map(icon_item), more_rules("values", "iconSet")],
    },
    rules_item("New Rule…", "N", (dialogs, context) => dialogs.newRuleCommand(context), "newRule"),
    { label: "Clear Rules", icon: "clearRules", keyTip: "C", items: CLEAR_ITEMS },
    rules_item(
      "Manage Rules…",
      "R",
      (dialogs, context) => dialogs.manageRulesCommand(context),
      "manageRules",
    ),
  ],
};
