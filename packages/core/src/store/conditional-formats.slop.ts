// Really wanted: Workbook::edit with setObject and removeObject, one for each conditional format.
import type { CellStore } from "@sheetwrite/wasm";

import { getEngine, requestEngineFamilies } from "../engine.js";
import type {
  ConditionalFormatPredicate,
  ConditionalFormatRule,
  ConditionalThreshold,
} from "../types/cell.js";
import type { MergeRange, SheetId } from "../types/coordinates.js";
import { mergeArea } from "./object-changes.js";
import { normalizedRange } from "./ranges.js";

/** The grid takes colours from its own rules, and the engine reads none. */
const SLOP_COLOR = "#000000";

const SLOP_COMPARISONS = {
  equal: "equal",
  notEqual: "notEqual",
  greaterThan: "greater",
  lessThan: "less",
  greaterThanOrEqual: "greaterOrEqual",
  lessThanOrEqual: "lessOrEqual",
} as const;

function slop_threshold({ type, value }: ConditionalThreshold): object {
  switch (type) {
    case "min":
    case "max":
    case "autoMin":
    case "autoMax":
      return { end: type };
    case "number":
    case "percent":
    case "percentile":
    case "formula":
      return { [type]: value };
  }
}

function slop_condition(when: ConditionalFormatPredicate): object {
  switch (when.kind) {
    case "greaterThan":
      return { cellValue: { greater: when.value } };
    case "lessThan":
      return { cellValue: { less: when.value } };
    case "equal":
      if (when.value === null) return { is: "blank" };
      if (typeof when.value === "number") return { cellValue: { equal: when.value } };
      if (typeof when.value === "boolean") {
        return { cellValue: { equal: when.value ? "=TRUE" : "=FALSE" } };
      }
      return { cellValue: { equal: `="${when.value.replaceAll('"', '""')}"` } };
    case "contains":
      return { text: { test: "contains", text: when.text, matchCase: when.matchCase } };
    case "formula":
      return { formula: when.source };
    case "compare":
      return "value" in when
        ? { cellValue: { [SLOP_COMPARISONS[when.operator]]: when.value } }
        : { cellValue: { [when.operator]: { min: when.min, max: when.max } } };
    case "text":
      return { text: { test: when.operator, text: when.text } };
    case "noBlanks":
      return { is: "notBlank" };
    case "errors":
      return { is: "error" };
    case "noErrors":
      return { is: "notError" };
    case "date":
      return { date: when.period };
    case "top":
      return { top: { count: when.rank, percent: when.percent, least: when.bottom } };
    case "average":
      return {
        average: {
          below: when.below,
          orEqual: when.orEqual,
          deviations: when.stdDev || undefined,
        },
      };
    case "duplicates":
      return { is: "duplicate" };
    case "unique":
      return { is: "unique" };
    case "colorScale":
      return {
        colorScale: when.points.map((point) => ({
          at: slop_threshold(point),
          color: SLOP_COLOR,
        })),
      };
    case "dataBar":
      return {
        dataBar: {
          min: slop_threshold(when.min),
          max: slop_threshold(when.max),
          color: SLOP_COLOR,
        },
      };
    case "iconSet":
      return {
        iconSet: {
          set: when.icons,
          bands: when.thresholds.map((threshold) => ({ from: slop_threshold(threshold) })),
        },
      };
  }
}

/** The cells of `area` outside `hole`. */
function slop_without(area: MergeRange, hole: MergeRange): MergeRange[] {
  const { r0, c0, r1, c1 } = area;
  const [top, bottom] = [Math.max(r0, hole.r0), Math.min(r1, hole.r1)];
  const [left, right] = [Math.max(c0, hole.c0), Math.min(c1, hole.c1)];
  if (top > bottom || left > right) return [area];

  return [
    { r0, c0, r1: top - 1, c1 },
    { r0: bottom + 1, c0, r1, c1 },
    { r0: top, c0, r1: bottom, c1: left - 1 },
    { r0: top, c0: right + 1, r1: bottom, c1 },
  ].filter((part) => part.r0 <= part.r1 && part.c0 <= part.c1);
}

/** The areas of a rule can overlap here, and in the engine they can't. */
function slop_areas(rule: ConditionalFormatRule): string[] {
  const apart: MergeRange[] = [];
  for (const range of [rule.range, ...(rule.ranges ?? [])]) {
    const { start, end } = normalizedRange(range);
    let parts: MergeRange[] = [{ r0: start.row, c0: start.col, r1: end.row, c1: end.col }];
    for (const taken of apart) parts = parts.flatMap((part) => slop_without(part, taken));
    apart.push(...parts);
  }

  return apart.map(mergeArea);
}

/** The condition with what it draws; the engine needs only the part above to say where. */
function slop_drawn(when: ConditionalFormatPredicate): object {
  switch (when.kind) {
    case "colorScale":
      return {
        colorScale: when.points.map((point) => ({
          at: slop_threshold(point),
          color: point.color,
        })),
      };
    case "dataBar": {
      const has_lengths = when.minLength !== undefined || when.maxLength !== undefined;
      return {
        dataBar: {
          min: slop_threshold(when.min),
          max: slop_threshold(when.max),
          color: when.color,
          solid: when.gradient === false,
          border: when.borderColor,
          negativeColor: when.negativeColor,
          negativeBorder: when.negativeBorderColor,
          axisColor: when.axisColor,
          axis: when.axisPosition === "automatic" ? undefined : when.axisPosition,
          rightToLeft: when.direction === "rightToLeft",
          lengths: has_lengths
            ? { min: when.minLength ?? 0, max: when.maxLength ?? 100 }
            : undefined,
          hideValue: when.showValue === false,
        },
      };
    }
    case "iconSet":
      return {
        iconSet: {
          set: when.icons,
          bands: when.thresholds.map((threshold, at) => {
            const icon = when.customIcons?.[at];
            return {
              from: slop_threshold(threshold),
              excludeEqual: threshold.operator === ">",
              icon:
                icon === undefined
                  ? undefined
                  : icon === null
                    ? { empty: true }
                    : { set: icon.set, position: icon.index },
            };
          }),
          reverse: when.reverse,
          hideValue: when.showValue === false,
        },
      };
    default:
      return slop_condition(when);
  }
}

/** A format as the workbook holds it, without its id. Lower priorities win. */
export function slopConditionalFormat(rule: ConditionalFormatRule, priority: number) {
  return {
    areas: slop_areas(rule),
    priority,
    condition: slop_drawn(rule.when),
    style: rule.style,
    stop: rule.stopIfTrue === true,
  };
}

/**
 * Replaces the conditional formats of a sheet in the engine. Returns whether it has them now:
 * it doesn't while their code is loading, which this has asked for.
 */
export function slop_send_conditional_formats(
  store: CellStore,
  handle: number,
  sheetId: SheetId,
  rules: readonly ConditionalFormatRule[],
): boolean {
  const type = "conditionalFormat";
  const puts = rules.map((rule, position) => ({
    type,
    sheetId,
    put: {
      id: position.toString().padStart(6, "0"),
      areas: slop_areas(rule),
      priority: position + 1,
      condition: slop_condition(rule.when),
      style: {},
      stop: rule.stopIfTrue,
    },
  }));
  const kept = new Set(puts.map(({ put }) => put.id));
  const there = JSON.parse(store.sheetObjects(handle, type) ?? "[]") as { id: string }[];
  const removals = there
    .filter(({ id }) => !kept.has(id))
    .map(({ id }) => ({ type, sheetId, remove: id }));
  if (puts.length === 0 && removals.length === 0) return true;

  const changes = JSON.stringify([...puts, ...removals]);
  const answer = JSON.parse(store.changeObjects(changes, true)) as {
    refused?: { code: string };
  };
  if (answer.refused?.code === "not-loaded") {
    // At the same time, so that neither waits for the other.
    for (const { when } of rules)
      if (when.kind === "formula") getEngine().requestCodeOf(when.source);
    requestEngineFamilies();
    return false;
  }
  if (answer.refused) {
    throw new Error(`The engine refused the conditional formats: ${answer.refused.code}`);
  }

  return true;
}
