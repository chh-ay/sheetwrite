// Excel's New Formatting Rule, Edit Formatting Rule and Conditional
// Formatting Rules Manager dialogs (Home › Conditional Formatting › New
// Rule… and Manage Rules…). They load with the first one opened.
//
// As in Excel, a rule's formulas show in the dialogs written for the active
// cell, and the rule stores them written for the top-left cell of its first
// area.

import { shiftA1Refs } from "./a1.js";
import { ruleFormatDialog } from "./conditional-format-dialog.js";
import { ICON_SET_NAMES, iconCount, rulePicture } from "./conditional-format-pictures.js";
import { ruleOverAreas } from "./conditional-format.js";
import type { DialogCode } from "./dialog-host.js";
import type { DialogSurface } from "./dialog.js";
import { h } from "./dom.js";
import { dropdown, type DropdownOption } from "./dropdown.js";
import type { DialogCodeLoads } from "./grid-dialogs.js";
import type { IconName } from "./icons/icon-names.js";
import { iconNode } from "./icons/resolve.js";
import { nestedDialogHost } from "./nested-dialog-host.js";
import { formatRangeText, parseRangeText, type RangeTextSheet } from "./panels/range-text.js";
import { rangesIntersect } from "./store/ranges.js";
import type {
  ConditionalColorPoint,
  ConditionalDatePeriod,
  ConditionalFormatPredicate,
  ConditionalFormatRule,
  ConditionalIconSetName,
  ConditionalIconThreshold,
  ConditionalOperand,
  ConditionalThreshold,
} from "./types/cell.js";
import type { Range, SheetId } from "./types/coordinates.js";
import type { Style } from "./types/style.js";

/** The grid's dialog code, loaded once per command before any dialog builds. */
interface LoadedUi {
  readonly code: DialogCodeLoads;
  readonly dialogs: DialogCode;
}

let ui: LoadedUi;

async function load_ui(code: DialogCodeLoads): Promise<void> {
  ui = { code, dialogs: await code.dialogs() };
}

/** What the dialogs need from the grid. */
export interface RulesDialogContext {
  readonly host: DialogSurface;
  /** The grid's dialog code; see `DialogCodeLoads`. */
  readonly code: DialogCodeLoads;
  readonly sheet: SheetId;
  readonly sheets: readonly RangeTextSheet[];
  /** The selection's areas, in selection order: a new rule's Applies to. */
  readonly selection: readonly [Range, ...Range[]];
  /** The active cell, which the dialogs write formulas for. */
  readonly active: { readonly row: number; readonly col: number };
  rules(): readonly ConditionalFormatRule[];
  /** Replace the sheet's rules, as one undo step. */
  commit(rules: readonly ConditionalFormatRule[]): void;
  /** Show `rule` on the sheet, first in priority, without committing it; null stops. */
  preview(rule: ConditionalFormatRule | null): void;
}

/** Excel's rule types, in the order of Select a Rule Type. */
export type RuleType = "values" | "contain" | "top" | "average" | "unique" | "formula";

const RULE_TYPES: readonly (readonly [RuleType, string])[] = [
  ["values", "Format all cells based on their values"],
  ["contain", "Format only cells that contain"],
  ["top", "Format only top or bottom ranked values"],
  ["average", "Format only values that are above or below average"],
  ["unique", "Format only unique or duplicate values"],
  ["formula", "Use a formula to determine which cells to format"],
];

/** The rule type that edits `when`. */
function rule_type(when: ConditionalFormatPredicate): RuleType {
  switch (when.kind) {
    case "colorScale":
    case "dataBar":
    case "iconSet":
      return "values";
    case "top":
      return "top";
    case "average":
      return "average";
    case "duplicates":
    case "unique":
      return "unique";
    case "formula":
      return "formula";
    default:
      return "contain";
  }
}

// --- Writing formulas for the active cell -----------------------------------

/** How a dialog shows a rule's formulas: written for `active` instead of `anchor`. */
interface FormulaFrame {
  /** A stored formula as the dialog shows it. */
  show(source: string): string;
  /** A typed formula as the rule stores it. */
  store(source: string): string;
}

function formula_frame(
  anchor: { readonly row: number; readonly col: number },
  active: { readonly row: number; readonly col: number },
): FormulaFrame {
  const rows = active.row - anchor.row;
  const cols = active.col - anchor.col;
  return {
    show: (source) => (rows === 0 && cols === 0 ? source : shiftA1Refs(source, rows, cols)),
    store: (source) => (rows === 0 && cols === 0 ? source : shiftA1Refs(source, -rows, -cols)),
  };
}

/** An operand as a box shows it: a number, or a formula with its `=`. */
function operand_text(value: ConditionalOperand | undefined, frame: FormulaFrame): string {
  if (value === undefined) return "";
  return typeof value === "number" ? String(value) : frame.show(value);
}

/** Typed text as an operand, as Excel reads it: a number, a formula, else text (`="text"`). */
function typed_operand(text: string, frame: FormulaFrame): ConditionalOperand {
  if (text.startsWith("=")) return frame.store(text);
  const number = Number(text);
  if (text !== "" && Number.isFinite(number)) return number;
  return `="${text.replaceAll('"', '""')}"`;
}

// --- Rule descriptions ---------------------------------------------------------

const OPERATOR_SIGNS = {
  equal: "=",
  notEqual: "<>",
  greaterThan: ">",
  lessThan: "<",
  greaterThanOrEqual: ">=",
  lessThanOrEqual: "<=",
} as const;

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

/** The Rule column's text, as Excel's Rules Manager words a rule. */
function describe_rule(when: ConditionalFormatPredicate, frame: FormulaFrame): string {
  const value = (operand: ConditionalOperand) => operand_text(operand, frame);
  switch (when.kind) {
    case "greaterThan":
      return `Cell Value > ${when.value}`;
    case "lessThan":
      return `Cell Value < ${when.value}`;
    case "equal":
      return when.value === null ? "Blanks" : `Cell Value = ${String(when.value)}`;
    case "compare":
      if ("min" in when) {
        const words = when.operator === "between" ? "between" : "not between";
        return `Cell Value ${words} ${value(when.min)} and ${value(when.max)}`;
      }
      return `Cell Value ${OPERATOR_SIGNS[when.operator]} ${value(when.value)}`;
    case "contains":
      return `Cell Value contains "${when.text}"`;
    case "text": {
      const words = {
        notContains: "does not contain",
        beginsWith: "begins with",
        endsWith: "ends with",
      }[when.operator];
      return `Cell Value ${words} "${when.text}"`;
    }
    case "noBlanks":
      return "No Blanks";
    case "errors":
      return "Errors";
    case "noErrors":
      return "No Errors";
    case "date":
      return DATE_PERIODS.find(([period]) => period === when.period)?.[1] ?? "A Date Occurring";
    case "top":
      return `${when.bottom ? "Bottom" : "Top"} ${when.rank}${when.percent ? "%" : ""}`;
    case "average": {
      const side = when.below ? "Below" : "Above";
      if (when.stdDev !== undefined) return `${when.stdDev} std dev ${side.toLowerCase()} Average`;
      return when.orEqual ? `Equal to or ${side} Average` : `${side} Average`;
    }
    case "duplicates":
      return "Duplicate Values";
    case "unique":
      return "Unique Values";
    case "formula":
      return `Formula: ${frame.show(when.source)}`;
    case "colorScale":
      return "Graded Color Scale";
    case "dataBar":
      return "Data Bar";
    case "iconSet":
      return "Icon Set";
  }
}

// --- Controls ------------------------------------------------------------------

/** A row of labelled controls. */
function row(...children: Node[]): HTMLDivElement {
  return h("div", "sheetwrite-dialog-row", ...children);
}

function text_box(value: string, label: string): HTMLInputElement {
  const box = ui.dialogs.dialogTextBox(value, 8_192) as HTMLInputElement;
  box.setAttribute("aria-label", label);
  return box;
}

function list(options: readonly DropdownOption[], value: string, label: string) {
  const control = dropdown(options, value);
  control.setAttribute("aria-label", label);
  return control;
}

function color_box(value: string, label: string): HTMLInputElement {
  return h("input", {
    type: "color",
    class: "sheetwrite-dialog-control sheetwrite-rule-color",
    value: value.toLowerCase(),
    "aria-label": label,
  });
}

/** The fields of one rule type: its elements, and the rule they make, or Excel's message. */
interface TypePanel {
  readonly element: HTMLElement;
  /** Whether the rule takes a style (Format…); scales, bars and icons draw themselves. */
  readonly styled: () => boolean;
  read(): ConditionalFormatPredicate | string;
}

const ENTER_VALUE = "Enter a value.";

/** A threshold's Type list and Value box, as Excel's Minimum, Midpoint and Maximum columns. */
function threshold_fields(
  label: string,
  types: readonly DropdownOption[],
  start: ConditionalThreshold,
  frame: FormulaFrame,
): { readonly controls: HTMLElement[]; read(): ConditionalThreshold | string } {
  const type = list(types, start.type, `${label} type`);
  const value = text_box(operand_text(start.value, frame), `${label} value`);
  const sync = () => {
    value.disabled = ["min", "max", "autoMin", "autoMax"].includes(type.value);
  };
  type.addEventListener("change", sync);
  sync();
  return {
    controls: [ui.dialogs.dialogField(label, type), value],
    read: () => {
      const kind = type.value as ConditionalThreshold["type"];
      if (value.disabled) return { type: kind };
      const text = value.value.trim();
      if (text === "") return ENTER_VALUE;
      if (kind === "formula") {
        return text.startsWith("=") ? { type: kind, value: frame.store(text) } : ENTER_FORMULA;
      }
      if (text.startsWith("=")) return { type: kind, value: frame.store(text) };
      const number = Number(text);
      if (!Number.isFinite(number)) return `Enter a number for ${label}.`;
      if ((kind === "percent" || kind === "percentile") && (number < 0 || number > 100)) {
        return `Enter a ${kind} between 0 and 100 for ${label}.`;
      }
      return { type: kind, value: number };
    },
  };
}

const ENTER_FORMULA = "Enter a formula that starts with =.";

const SCALE_TYPES = (end: "min" | "max" | "mid"): DropdownOption[] => [
  ...(end === "min" ? [["min", "Lowest Value"] as const] : []),
  ...(end === "max" ? [["max", "Highest Value"] as const] : []),
  ["number", "Number"],
  ["percent", "Percent"],
  ["formula", "Formula"],
  ["percentile", "Percentile"],
];

const BAR_TYPES = (end: "min" | "max"): DropdownOption[] => [
  [end === "min" ? "autoMin" : "autoMax", "Automatic"],
  [end, end === "min" ? "Lowest Value" : "Highest Value"],
  ["number", "Number"],
  ["percent", "Percent"],
  ["formula", "Formula"],
  ["percentile", "Percentile"],
];

const ICON_TYPES: readonly DropdownOption[] = [
  ["number", "Number"],
  ["percent", "Percent"],
  ["formula", "Formula"],
  ["percentile", "Percentile"],
];

/** The Format Style of a rule based on all cells' values. */
export type ValuesStyle = "scale2" | "scale3" | "dataBar" | "iconSet";

/** Excel's defaults when the Format Style changes. */
function default_values_rule(style: string): ConditionalFormatPredicate {
  switch (style) {
    case "scale3":
      return {
        kind: "colorScale",
        points: [
          { type: "min", color: "#F8696B" },
          { type: "percentile", value: 50, color: "#FFEB84" },
          { type: "max", color: "#63BE7B" },
        ],
      };
    case "dataBar":
      return {
        kind: "dataBar",
        min: { type: "autoMin" },
        max: { type: "autoMax" },
        color: "#638EC6",
        borderColor: "#638EC6",
      };
    case "iconSet":
      return icon_rule("3TrafficLights1");
    default:
      return {
        kind: "colorScale",
        points: [
          { type: "min", color: "#F8696B" },
          { type: "max", color: "#63BE7B" },
        ],
      };
  }
}

/** `set` with bands at equal percents, as Excel starts it. */
function icon_rule(set: ConditionalIconSetName): ConditionalFormatPredicate {
  const count = iconCount(set);
  return {
    kind: "iconSet",
    icons: set,
    thresholds: Array.from({ length: count }, (_, index) => ({
      type: "percent" as const,
      value: Math.round((index * 100) / count),
    })),
  };
}

function values_style(when: ConditionalFormatPredicate): string {
  if (when.kind === "dataBar") return "dataBar";
  if (when.kind === "iconSet") return "iconSet";
  if (when.kind === "colorScale" && when.points.length === 3) return "scale3";
  return "scale2";
}

/** Format all cells based on their values: 2- and 3-Color Scale, Data Bar, Icon Sets. */
function values_panel(start: ConditionalFormatPredicate, frame: FormulaFrame): TypePanel {
  const element = h("div", "sheetwrite-dialog-section");
  const style = list(
    [
      ["scale2", "2-Color Scale"],
      ["scale3", "3-Color Scale"],
      ["dataBar", "Data Bar"],
      ["iconSet", "Icon Sets"],
    ],
    values_style(start),
    "Format Style",
  );
  const fields = h("div", "sheetwrite-dialog-section");
  element.append(row(ui.dialogs.dialogField("Format Style", style)), fields);
  let read: () => ConditionalFormatPredicate | string = () => start;

  const show = (when: ConditionalFormatPredicate): void => {
    fields.replaceChildren();
    if (when.kind === "colorScale") {
      const names =
        when.points.length === 3 ? ["Minimum", "Midpoint", "Maximum"] : ["Minimum", "Maximum"];
      const columns = when.points.map((point, index) => {
        const name = names[index] ?? "Maximum";
        const end = index === 0 ? "min" : index === when.points.length - 1 ? "max" : "mid";
        const threshold = threshold_fields(name, SCALE_TYPES(end), point, frame);
        const color = color_box(point.color, `${name} color`);
        fields.append(row(...threshold.controls, color));
        return { threshold, color };
      });
      read = () => {
        const points: ConditionalColorPoint[] = [];
        for (const { threshold, color } of columns) {
          const point = threshold.read();
          if (typeof point === "string") return point;
          points.push({ ...point, color: color.value.toUpperCase() });
        }
        return { kind: "colorScale", points };
      };
    } else if (when.kind === "dataBar") {
      const min = threshold_fields("Minimum", BAR_TYPES("min"), when.min, frame);
      const max = threshold_fields("Maximum", BAR_TYPES("max"), when.max, frame);
      const fill = list(
        [
          ["solid", "Solid Fill"],
          ["gradient", "Gradient Fill"],
        ],
        when.gradient === false ? "solid" : "gradient",
        "Fill",
      );
      const color = color_box(when.color, "Bar color");
      const border = list(
        [
          ["none", "No Border"],
          ["solid", "Solid Border"],
        ],
        when.borderColor === undefined ? "none" : "solid",
        "Border",
      );
      const border_color = color_box(when.borderColor ?? when.color, "Border color");
      const direction = list(
        [
          ["context", "Context"],
          ["leftToRight", "Left-to-Right"],
          ["rightToLeft", "Right-to-Left"],
        ],
        when.direction ?? "context",
        "Bar Direction",
      );
      const bar_only = ui.dialogs.dialogCheckbox("Show Bar Only", when.showValue === false);
      fields.append(
        row(...min.controls),
        row(...max.controls),
        row(ui.dialogs.dialogField("Fill", fill), ui.dialogs.dialogField("Color", color)),
        row(
          ui.dialogs.dialogField("Border", border),
          ui.dialogs.dialogField("Border color", border_color),
        ),
        row(ui.dialogs.dialogField("Bar Direction", direction)),
        bar_only.wrapper,
      );
      read = () => {
        const low = min.read();
        if (typeof low === "string") return low;
        const high = max.read();
        if (typeof high === "string") return high;
        const {
          gradient: _gradient,
          borderColor: _border,
          direction: _direction,
          showValue: _show,
          ...rest
        } = when;
        return {
          ...rest,
          min: low,
          max: high,
          color: color.value.toUpperCase(),
          ...(fill.value === "solid" ? { gradient: false } : {}),
          ...(border.value === "solid" ? { borderColor: border_color.value.toUpperCase() } : {}),
          ...(direction.value === "context"
            ? {}
            : { direction: direction.value as "leftToRight" | "rightToLeft" }),
          ...(bar_only.input.checked ? { showValue: false } : {}),
        };
      };
    } else if (when.kind === "iconSet") {
      const set = list(ICON_SET_NAMES, when.icons, "Icon Style");
      const reverse = ui.dialogs.dialogCheckbox("Reverse Icon Order", when.reverse === true);
      const icon_only = ui.dialogs.dialogCheckbox("Show Icon Only", when.showValue === false);
      set.addEventListener("change", () => {
        const next = icon_rule(set.value as ConditionalIconSetName);
        show(
          next.kind === "iconSet"
            ? {
                ...next,
                ...(reverse.input.checked ? { reverse: true } : {}),
                ...(icon_only.input.checked ? { showValue: false } : {}),
              }
            : next,
        );
      });
      fields.append(
        row(ui.dialogs.dialogField("Icon Style", set), reverse.wrapper, icon_only.wrapper),
      );
      // Excel lists the icons highest first; each but the lowest starts at a threshold.
      const bands = when.thresholds
        .map((threshold, index) => ({ threshold, index }))
        .slice(1)
        .reverse()
        .map(({ threshold, index }) => {
          const operator = list(
            [
              [">=", ">="],
              [">", ">"],
            ],
            threshold.operator ?? ">=",
            `Icon ${index + 1} operator`,
          );
          const fields_of = threshold_fields(`Icon ${index + 1}`, ICON_TYPES, threshold, frame);
          const words = h("span", null, "when value is");
          fields.append(row(words, operator, ...fields_of.controls));
          return { index, operator, fields_of };
        });
      read = () => {
        const thresholds: ConditionalIconThreshold[] = [...when.thresholds];
        for (const { index, operator, fields_of } of bands) {
          const threshold = fields_of.read();
          if (typeof threshold === "string") return threshold;
          thresholds[index] = {
            ...threshold,
            ...(operator.value === ">" ? { operator: ">" as const } : {}),
          };
        }
        const { reverse: _reverse, showValue: _show, ...rest } = when;
        return {
          ...rest,
          icons: set.value as ConditionalIconSetName,
          thresholds,
          ...(reverse.input.checked ? { reverse: true } : {}),
          ...(icon_only.input.checked ? { showValue: false } : {}),
        };
      };
    }
  };
  style.addEventListener("change", () => show(default_values_rule(style.value)));
  show(rule_type(start) === "values" ? start : default_values_rule("scale2"));
  return { element, styled: () => false, read: () => read() };
}

type ContainKind = "cellValue" | "text" | "dates" | "blanks" | "noBlanks" | "errors" | "noErrors";

const CELL_OPERATORS: readonly DropdownOption[] = [
  ["between", "between"],
  ["notBetween", "not between"],
  ["equal", "equal to"],
  ["notEqual", "not equal to"],
  ["greaterThan", "greater than"],
  ["lessThan", "less than"],
  ["greaterThanOrEqual", "greater than or equal to"],
  ["lessThanOrEqual", "less than or equal to"],
];

/** Format only cells that contain: Cell Value, Specific Text, Dates Occurring, Blanks, Errors. */
function contain_panel(start: ConditionalFormatPredicate, frame: FormulaFrame): TypePanel {
  let kind: ContainKind = "cellValue";
  let operator = "between";
  let first = "";
  let second = "";
  let text_operator = "contains";
  let period: ConditionalDatePeriod = "yesterday";
  switch (start.kind) {
    case "greaterThan":
    case "lessThan":
      operator = start.kind;
      first = String(start.value);
      break;
    case "equal":
      if (start.value === null) kind = "blanks";
      else {
        operator = "equal";
        first = String(start.value);
      }
      break;
    case "compare":
      operator = start.operator;
      if ("min" in start) {
        first = operand_text(start.min, frame);
        second = operand_text(start.max, frame);
      } else first = operand_text(start.value, frame);
      break;
    case "contains":
      kind = "text";
      first = start.text;
      break;
    case "text":
      kind = "text";
      text_operator = start.operator;
      first = start.text;
      break;
    case "date":
      kind = "dates";
      period = start.period;
      break;
    case "noBlanks":
    case "errors":
    case "noErrors":
      kind = start.kind;
      break;
    default:
      break;
  }

  const element = h("div", "sheetwrite-dialog-section");
  const what = list(
    [
      ["cellValue", "Cell Value"],
      ["text", "Specific Text"],
      ["dates", "Dates Occurring"],
      ["blanks", "Blanks"],
      ["noBlanks", "No Blanks"],
      ["errors", "Errors"],
      ["noErrors", "No Errors"],
    ],
    kind,
    "Format only cells with",
  );
  const cell_operator = list(CELL_OPERATORS, operator, "Comparison");
  const texts = list(
    [
      ["contains", "containing"],
      ["notContains", "not containing"],
      ["beginsWith", "beginning with"],
      ["endsWith", "ending with"],
    ],
    text_operator,
    "Text comparison",
  );
  const periods = list(DATE_PERIODS, period, "Date period");
  const value = text_box(first, "Value");
  const and = h("span", null, "and");
  const value2 = text_box(second, "Second value");
  const fields = row(
    ui.dialogs.dialogField("Format only cells with", what),
    cell_operator,
    texts,
    periods,
    value,
    and,
    value2,
  );
  element.append(fields);
  const sync = () => {
    const chosen = what.value as ContainKind;
    const two = cell_operator.value === "between" || cell_operator.value === "notBetween";
    cell_operator.hidden = chosen !== "cellValue";
    texts.hidden = chosen !== "text";
    periods.hidden = chosen !== "dates";
    value.hidden = chosen !== "cellValue" && chosen !== "text";
    and.hidden = value2.hidden = chosen !== "cellValue" || !two;
  };
  what.addEventListener("change", sync);
  cell_operator.addEventListener("change", sync);
  sync();

  return {
    element,
    styled: () => true,
    read: (): ConditionalFormatPredicate | string => {
      const chosen = what.value as ContainKind;
      const one = value.value.trim();
      const two = value2.value.trim();
      switch (chosen) {
        case "cellValue": {
          if (one === "" || (!value2.hidden && two === "")) return ENTER_VALUE;
          const op = cell_operator.value;
          if (op === "between" || op === "notBetween") {
            return {
              kind: "compare",
              operator: op,
              min: typed_operand(one, frame),
              max: typed_operand(two, frame),
            };
          }
          return {
            kind: "compare",
            operator: op as keyof typeof OPERATOR_SIGNS,
            value: typed_operand(one, frame),
          };
        }
        case "text": {
          if (one === "") return ENTER_VALUE;
          const op = texts.value;
          if (op === "contains") {
            // A case-sensitive rule from a file keeps its case while its text stays.
            const keep = start.kind === "contains" && start.text === one && start.matchCase;
            return keep
              ? { kind: "contains", text: one, matchCase: true }
              : { kind: "contains", text: one };
          }
          return {
            kind: "text",
            operator: op as "notContains" | "beginsWith" | "endsWith",
            text: one,
          };
        }
        case "dates":
          return { kind: "date", period: periods.value as ConditionalDatePeriod };
        case "blanks":
          return { kind: "equal", value: null };
        case "noBlanks":
          return { kind: "noBlanks" };
        case "errors":
          return { kind: "errors" };
        case "noErrors":
          return { kind: "noErrors" };
      }
    },
  };
}

/** Format only top or bottom ranked values. */
function top_panel(start: ConditionalFormatPredicate): TypePanel {
  const top = start.kind === "top" ? start : { kind: "top" as const, rank: 10 };
  const side = list(
    [
      ["top", "Top"],
      ["bottom", "Bottom"],
    ],
    top.bottom ? "bottom" : "top",
    "Top or Bottom",
  );
  const rank = text_box(String(top.rank), "Rank");
  rank.inputMode = "numeric";
  const percent = ui.dialogs.dialogCheckbox("% of the selected range", top.percent === true);
  const element = row(side, rank, percent.wrapper);
  return {
    element,
    styled: () => true,
    read: () => {
      const max = percent.input.checked ? 100 : 1_000;
      const text = rank.value.trim();
      const value = Number(text);
      if (!/^\d+$/.test(text) || value < 1 || value > max) {
        return `Enter a whole number between 1 and ${max}.`;
      }
      return {
        kind: "top",
        rank: value,
        ...(percent.input.checked ? { percent: true } : {}),
        ...(side.value === "bottom" ? { bottom: true } : {}),
      };
    },
  };
}

const AVERAGE_CHOICES: readonly (readonly [string, string, ConditionalFormatPredicate])[] = [
  ["above", "above", { kind: "average" }],
  ["below", "below", { kind: "average", below: true }],
  ["aboveEqual", "equal or above", { kind: "average", orEqual: true }],
  ["belowEqual", "equal or below", { kind: "average", below: true, orEqual: true }],
  ["above1", "1 std dev above", { kind: "average", stdDev: 1 }],
  ["below1", "1 std dev below", { kind: "average", below: true, stdDev: 1 }],
  ["above2", "2 std dev above", { kind: "average", stdDev: 2 }],
  ["below2", "2 std dev below", { kind: "average", below: true, stdDev: 2 }],
  ["above3", "3 std dev above", { kind: "average", stdDev: 3 }],
  ["below3", "3 std dev below", { kind: "average", below: true, stdDev: 3 }],
];

/** Format only values that are above or below average. */
function average_panel(start: ConditionalFormatPredicate): TypePanel {
  const chosen =
    AVERAGE_CHOICES.find(([, , when]) => JSON.stringify(when) === JSON.stringify(start))?.[0] ??
    "above";
  const choice = list(
    AVERAGE_CHOICES.map(([value, label]) => [value, label] as const),
    chosen,
    "Above or below",
  );
  const words = h("span", null, "the average for the selected range");
  return {
    element: row(choice, words),
    styled: () => true,
    read: () =>
      AVERAGE_CHOICES.find(([value]) => value === choice.value)?.[2] ?? { kind: "average" },
  };
}

/** Format only unique or duplicate values. */
function unique_panel(start: ConditionalFormatPredicate): TypePanel {
  const choice = list(
    [
      ["duplicates", "duplicate"],
      ["unique", "unique"],
    ],
    start.kind === "unique" ? "unique" : "duplicates",
    "Duplicate or unique",
  );
  const words = h("span", null, "values in the selected range");
  return {
    element: row(ui.dialogs.dialogField("Format all", choice), words),
    styled: () => true,
    read: () => ({ kind: choice.value === "unique" ? "unique" : "duplicates" }),
  };
}

/** Use a formula to determine which cells to format. */
function formula_panel(start: ConditionalFormatPredicate, frame: FormulaFrame): TypePanel {
  const box = text_box(start.kind === "formula" ? frame.show(start.source) : "", "Formula");
  return {
    element: ui.dialogs.dialogField("Format values where this formula is true:", box),
    styled: () => true,
    read: () => {
      const text = box.value.trim();
      return text.startsWith("=") ? { kind: "formula", source: frame.store(text) } : ENTER_FORMULA;
    },
  };
}

function type_panel(
  type: RuleType,
  start: ConditionalFormatPredicate,
  frame: FormulaFrame,
): TypePanel {
  switch (type) {
    case "values":
      return values_panel(start, frame);
    case "contain":
      return contain_panel(start, frame);
    case "top":
      return top_panel(start);
    case "average":
      return average_panel(start);
    case "unique":
      return unique_panel(start);
    case "formula":
      return formula_panel(start, frame);
  }
}

// --- New Formatting Rule / Edit Formatting Rule ----------------------------------------

/** What the rule editor makes: the condition and the format. */
interface EditedRule {
  readonly when: ConditionalFormatPredicate;
  readonly style: Style;
}

/**
 * Open New Formatting Rule (or Edit Formatting Rule with `title`) on `type`,
 * starting from `start`. Formulas show written for `frame`'s active cell.
 * While it is open, `show_on_sheet` gets the rule as it stands on every
 * edit, or null while it is not valid, and null when it closes.
 */
async function rule_editor(
  host: DialogSurface,
  title: string,
  type: RuleType,
  start: EditedRule,
  frame: FormulaFrame,
  show_on_sheet: (edited: EditedRule | null) => void,
): Promise<EditedRule | null> {
  const body = h("div", "sheetwrite-rule-editor");
  const description = h("div", "sheetwrite-dialog-section");
  const preview_slot = h("span");
  const format = h("button", { type: "button", class: "sheetwrite-button" }, "Format…");
  const preview = row(ui.dialogs.dialogField("Preview:", preview_slot), format);
  const error = h("p", { class: "sheetwrite-dialog-error", role: "alert" });

  let style = structuredClone(start.style);
  let panel = type_panel(type, start.when, frame);
  const types = ui.dialogs.dialogListbox(
    `sheetwrite-rule-type-${++editor_count}`,
    "Select a Rule Type:",
    RULE_TYPES,
    type,
    (next) => {
      panel = type_panel(next as RuleType, start.when, frame);
      show();
    },
  );
  let open = true;
  const refresh_preview = (): void => {
    const when = panel.read();
    preview_slot.replaceChildren(
      rulePicture(typeof when === "string" ? { kind: "noBlanks" } : when, host.lookOf(style)),
    );
    if (!open) return;
    show_on_sheet(typeof when === "string" ? null : { when, style: panel.styled() ? style : {} });
  };
  function show(): void {
    description.replaceChildren(panel.element);
    preview.hidden = !panel.styled();
    error.textContent = "";
    refresh_preview();
  }
  // The heading belongs to the fields under it: they share a section, the
  // group space from the rule types above.
  const heading = h("p", "sheetwrite-dialog-heading", "Edit the Rule Description:");
  body.append(
    types.element,
    h("div", "sheetwrite-dialog-section", heading, description, preview),
    error,
  );
  show();
  // Text boxes send `input` on each key; a checkbox may send only `change`.
  description.addEventListener("input", refresh_preview);
  description.addEventListener("change", refresh_preview);

  const closers = new Set<() => void>();
  let picking = false;
  format.addEventListener("click", () => {
    if (picking) return;
    picking = true;
    const inner = nestedDialogHost(host, closers, () => format.focus());
    void ruleFormatDialog(ui.code, inner, style).then((next) => {
      picking = false;
      if (next === null) return;
      style = next;
      refresh_preview();
    });
  });

  let result: EditedRule | null = null;
  const dialog = ui.dialogs.openDialog(host, {
    title,
    size: "medium",
    body,
    buttons: [
      { label: "OK", value: "ok", default: true },
      { label: "Cancel", value: "cancel" },
    ],
    cancel: "cancel",
    initialFocus: types.list,
    accept: () => {
      const when = panel.read();
      if (typeof when === "string") {
        error.textContent = when;
        return false;
      }
      result = { when, style: panel.styled() ? style : {} };
      return true;
    },
  });
  try {
    return (await dialog.result) === "ok" ? result : null;
  } finally {
    open = false;
    for (const close of closers) close();
    show_on_sheet(null);
  }
}

/** `edited` over the selection's areas: a new rule's Applies to. */
function over_selection(context: RulesDialogContext, edited: EditedRule): ConditionalFormatRule {
  const [first, ...rest] = context.selection;
  return {
    range: first,
    ...(rest.length > 0 ? { ranges: rest } : {}),
    when: edited.when,
    style: edited.style,
  };
}

let editor_count = 0;

/** The top-left cell of a rule's first area. */
function anchor_of(range: Range): { row: number; col: number } {
  return {
    row: Math.min(range.start.row, range.end.row),
    col: Math.min(range.start.col, range.end.col),
  };
}

/**
 * New Rule…: open New Formatting Rule on `type` (and on `values`, the
 * Format Style, for rules on every cell's value), and on OK put the rule
 * over the selection, first in the list, as Excel does.
 */
export async function newRuleCommand(
  context: RulesDialogContext,
  type: RuleType = "values",
  values: ValuesStyle = "scale2",
): Promise<void> {
  await load_ui(context.code);
  const frame = formula_frame(anchor_of(context.selection[0]), context.active);
  const edited = await rule_editor(
    context.host,
    "New Formatting Rule",
    type,
    { when: default_values_rule(values), style: {} },
    frame,
    (shown) => context.preview(shown && over_selection(context, shown)),
  );
  if (edited === null) return;
  context.commit([over_selection(context, edited), ...context.rules()]);
}

// --- Conditional Formatting Rules Manager -------------------------------------------------

const APPLIES_TO_ERROR = "Enter cells of this sheet, for example =$A$1:$A$8,$C$1.";

/** Applies to text, as Excel writes it: `=$A$1:$A$8,$C$1`. */
function applies_to_text(rule: ConditionalFormatRule, context: RulesDialogContext): string {
  const areas = [rule.range, ...(rule.ranges ?? [])];
  return `=${areas
    .map((area) =>
      formatRangeText(area, context.sheets, context.sheet).replaceAll(/([A-Z]+)(\d+)/g, "$$$1$$$2"),
    )
    .join(",")}`;
}

function parse_applies_to(text: string, context: RulesDialogContext): Range[] | null {
  const parts = text.trim().replace(/^=/, "").split(",");
  const areas: Range[] = [];
  for (const part of parts) {
    const parsed = parseRangeText(part, context.sheets, context.sheet);
    if (!("range" in parsed) || parsed.range.sheet !== context.sheet) return null;
    areas.push(parsed.range);
  }
  return areas.length === 0 ? null : areas;
}

interface ManagedRule {
  rule: ConditionalFormatRule;
}

/**
 * Manage Rules…: Excel's Conditional Formatting Rules Manager over the
 * sheet's rules, or those that touch the selection. New Rule, Edit Rule,
 * Delete Rule, Duplicate Rule, Move Up and Move Down change a working copy;
 * Apply and OK replace the sheet's rules with it, as one undo step each.
 */
export async function manageRulesCommand(context: RulesDialogContext): Promise<void> {
  await load_ui(context.code);
  const entries: ManagedRule[] = context.rules().map((rule) => ({ rule: structuredClone(rule) }));
  let selected: ManagedRule | undefined;
  let dirty = false;
  const closers = new Set<() => void>();

  const body = h("div", "sheetwrite-rules-manager");
  const scope = list(
    [
      ["selection", "Current Selection"],
      ["sheet", "This Worksheet"],
    ],
    "selection",
    "Show formatting rules for",
  );
  const button = (label: string): HTMLButtonElement =>
    h("button", { type: "button", class: "sheetwrite-button" }, label);
  const new_rule = button("New Rule…");
  const edit_rule = button("Edit Rule…");
  const delete_rule = button("Delete Rule");
  const duplicate_rule = button("Duplicate Rule");
  // Excel's Move Up and Move Down are arrow buttons; with their words shown
  // the row no longer fits a 560 px dialog, so the words are hidden text and
  // stay the buttons' names.
  const arrow_button = (label: string, icon: IconName): HTMLButtonElement =>
    h(
      "button",
      { type: "button", class: "sheetwrite-icon-button sheetwrite-rules-arrow", title: label },
      h(
        "span",
        { class: "sheetwrite-icon-slot", "aria-hidden": "true" },
        iconNode(icon, context.host.icons()),
      ),
      h("span", "sheetwrite-rules-arrow-name", label),
    );
  const move_up = arrow_button("Move Up", "moveUp");
  const move_down = arrow_button("Move Down", "moveDown");
  const table = h("div", {
    class: "sheetwrite-rules-table",
    role: "grid",
    "aria-label": "Rules, applied in the order shown",
  });
  const error = h("p", { class: "sheetwrite-dialog-error", role: "alert" });
  const toolbar = row(new_rule, edit_rule, delete_rule, duplicate_rule, move_up, move_down);
  toolbar.classList.add("sheetwrite-rules-toolbar", "sheetwrite-dialog-actions");
  body.append(
    row(ui.dialogs.dialogField("Show formatting rules for:", scope)),
    toolbar,
    table,
    error,
  );

  const shown = (): ManagedRule[] =>
    scope.value === "sheet"
      ? entries
      : entries.filter(({ rule }) =>
          [rule.range, ...(rule.ranges ?? [])].some((area) =>
            context.selection.some((cut) => rangesIntersect(area, cut)),
          ),
        );
  const frame_of = (rule: ConditionalFormatRule) =>
    formula_frame(anchor_of(rule.range), context.active);

  const header = (): HTMLElement => {
    const head = h("div", { class: "sheetwrite-rules-row sheetwrite-rules-head", role: "row" });
    for (const text of ["Rule (applied in order shown)", "Format", "Applies to", "Stop If True"]) {
      head.append(h("span", { role: "columnheader" }, text));
    }
    return head;
  };

  const render = (): void => {
    const rows = shown().map((entry) => {
      const line = h("div", {
        class: "sheetwrite-rules-row",
        role: "row",
        tabIndex: -1,
        "aria-selected": String(entry === selected),
      });
      const name = describe_rule(entry.rule.when, frame_of(entry.rule));
      // The name may end in an ellipsis; its title shows it whole.
      const description = h(
        "span",
        { role: "gridcell", class: "sheetwrite-rules-name", title: name },
        name,
      );
      const picture = h(
        "span",
        { role: "gridcell", class: "sheetwrite-rules-format" },
        rulePicture(entry.rule.when, context.host.lookOf(entry.rule.style)),
      );
      const applies = text_box(applies_to_text(entry.rule, context), "Applies to");
      // A phone's compact row shows the reference as text; the selected row
      // expands to the field (grid.css).
      const range_text = h("span", null, applies.value);
      const range = h(
        "span",
        "sheetwrite-rules-range",
        h("span", "sheetwrite-rules-hidden", "Applies to "),
        range_text,
      );
      applies.addEventListener("change", () => {
        const areas = parse_applies_to(applies.value, context);
        if (areas === null) {
          error.textContent = APPLIES_TO_ERROR;
          applies.setAttribute("aria-invalid", "true");
          return;
        }
        const moved = ruleOverAreas(entry.rule, areas);
        if (moved === undefined) return;
        entry.rule = moved;
        dirty = true;
        error.textContent = "";
        applies.removeAttribute("aria-invalid");
        range_text.textContent = applies.value;
      });
      const applies_cell = h(
        "span",
        { role: "gridcell", class: "sheetwrite-rules-applies" },
        range,
        h("span", "sheetwrite-rules-field", applies),
      );
      const stop = h("input", {
        type: "checkbox",
        class: "sheetwrite-check",
        "aria-label": "Stop If True",
        checked: entry.rule.stopIfTrue === true,
      });
      // Scales, bars and icons never stop later rules in Excel.
      stop.disabled =
        entry.rule.when.kind === "colorScale" ||
        entry.rule.when.kind === "dataBar" ||
        entry.rule.when.kind === "iconSet";
      stop.addEventListener("change", () => {
        const { stopIfTrue: _stop, ...rest } = entry.rule;
        entry.rule = stop.checked ? { ...rest, stopIfTrue: true } : rest;
        dirty = true;
      });
      const stop_cell = h("span", { role: "gridcell", class: "sheetwrite-rules-stop" }, stop);
      line.append(description, picture, applies_cell, stop_cell);
      const select = (): void => {
        selected = entry;
        for (const other of table.querySelectorAll("[aria-selected]")) {
          other.setAttribute("aria-selected", String(other === line));
        }
        sync_buttons();
      };
      line.addEventListener("click", select);
      // Tab into a row's check, or Enter on the row, selects the rule; Enter
      // also takes the keys to its Applies to field.
      line.addEventListener("focusin", () => {
        if (selected !== entry) select();
      });
      line.addEventListener("keydown", (event) => {
        if (event.target !== line || (event.key !== "Enter" && event.key !== " ")) return;
        event.preventDefault();
        select();
        applies.focus();
      });
      line.addEventListener("dblclick", () => void edit());
      return line;
    });
    table.replaceChildren(header(), ...rows);
    sync_buttons();
  };

  function sync_buttons(): void {
    const visible = shown();
    const at = selected === undefined ? -1 : visible.indexOf(selected);
    edit_rule.disabled = delete_rule.disabled = duplicate_rule.disabled = at === -1;
    move_up.disabled = at <= 0;
    move_down.disabled = at === -1 || at >= visible.length - 1;
  }

  const inner = (focus: HTMLElement) =>
    nestedDialogHost(context.host, closers, () => focus.focus());

  new_rule.addEventListener("click", () => {
    void rule_editor(
      inner(new_rule),
      "New Formatting Rule",
      "values",
      { when: default_values_rule("scale2"), style: {} },
      formula_frame(anchor_of(context.selection[0]), context.active),
      (shown) => context.preview(shown && over_selection(context, shown)),
    ).then((edited) => {
      if (edited === null) return;
      const entry = { rule: over_selection(context, edited) };
      entries.unshift(entry);
      selected = entry;
      dirty = true;
      render();
    });
  });

  async function edit(): Promise<void> {
    const entry = selected;
    if (entry === undefined) return;
    const edited = await rule_editor(
      inner(edit_rule),
      "Edit Formatting Rule",
      rule_type(entry.rule.when),
      { when: entry.rule.when, style: entry.rule.style },
      frame_of(entry.rule),
      (shown) => context.preview(shown && { ...entry.rule, ...shown }),
    );
    if (edited === null) return;
    entry.rule = { ...entry.rule, when: edited.when, style: edited.style };
    dirty = true;
    render();
  }
  edit_rule.addEventListener("click", () => void edit());

  delete_rule.addEventListener("click", () => {
    if (selected === undefined) return;
    entries.splice(entries.indexOf(selected), 1);
    selected = undefined;
    dirty = true;
    render();
  });
  duplicate_rule.addEventListener("click", () => {
    if (selected === undefined) return;
    const copy = { rule: structuredClone(selected.rule) };
    entries.splice(entries.indexOf(selected) + 1, 0, copy);
    selected = copy;
    dirty = true;
    render();
  });
  const move = (step: -1 | 1): void => {
    if (selected === undefined) return;
    const visible = shown();
    const neighbour = visible[visible.indexOf(selected) + step];
    if (neighbour === undefined) return;
    const from = entries.indexOf(selected);
    const to = entries.indexOf(neighbour);
    entries[from] = neighbour;
    entries[to] = selected;
    dirty = true;
    render();
  };
  move_up.addEventListener("click", () => move(-1));
  move_down.addEventListener("click", () => move(1));
  scope.addEventListener("change", render);
  render();

  const apply = (): void => {
    if (!dirty) return;
    context.commit(entries.map(({ rule }) => rule));
    dirty = false;
  };
  const dialog = ui.dialogs.openDialog(context.host, {
    title: "Conditional Formatting Rules Manager",
    size: "large",
    body,
    buttons: [
      { label: "OK", value: "ok", default: true },
      { label: "Cancel", value: "cancel" },
      { label: "Apply", value: "apply" },
    ],
    cancel: "cancel",
    initialFocus: scope,
    accept: (value) => {
      if (error.textContent !== "") return false;
      apply();
      return value !== "apply";
    },
  });
  await dialog.result;
  for (const close of closers) close();
}
