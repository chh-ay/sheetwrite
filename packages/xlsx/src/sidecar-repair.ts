import type { WorkbookSnapshot } from "@sheetwrite/core";

import { areaA1 } from "./cell-reference.js";
import {
  boundedErrorText,
  emitWarning,
  validateCodecSnapshot,
  type XlsxCodecContext,
} from "./resources.js";

type Fields = Record<string, unknown>;
type Step = string | number;

/** What a list of a sheet or of the workbook holds, in the words of the warning. */
const ENTRY_NAMES: Readonly<Record<string, string>> = {
  charts: "chart",
  conditionalFormats: "conditional format",
  dashboard: "dashboard item",
  externalLinks: "link to another workbook",
  filters: "filter",
  hyperlinks: "link",
  media: "picture file",
  merges: "merged area",
  namedRanges: "defined name",
  notes: "note",
  pictures: "picture",
  pivots: "PivotTable",
  protectedRanges: "protected range",
  queries: "query",
  rowGroups: "row group",
  slicers: "slicer",
  tables: "table",
  validationRules: "validation rule",
};

/** Enough for a sheet of broken entries, and a stop for a check that never agrees. */
const ROUNDS_MAX = 20;

function is_fields(value: unknown): value is Fields {
  return typeof value === "object" && value !== null;
}

/** `sheets[2].columns[3].width` as `["sheets", 2, "columns", 3, "width"]`. */
function steps_of(path: string): Step[] {
  return [...path.matchAll(/\[(\d+)\]|([^.[\]]+)/gu)].map(([, index, name]) =>
    index === undefined ? (name ?? "") : Number(index),
  );
}

/**
 * The place of the smallest part of the metadata that can go when something at `steps` can't be
 * read, or nothing when a sheet can't do without it. The place of a sheet and of a column says which
 * one it is, so a column loses only the field.
 */
function place_to_leave_out(steps: readonly Step[]): readonly Step[] | undefined {
  const start = steps[0] === "sheets" && typeof steps[1] === "number" ? 2 : 1;
  if (steps[start] === undefined || (start === 1 && steps[0] !== "workbook")) return undefined;
  if (steps[start] === "columns")
    return steps.length > start + 2 ? steps.slice(0, start + 3) : undefined;

  const entry = steps.findIndex((step, at) => at > start && typeof step === "number");
  return steps.slice(0, entry === -1 ? start + 1 : entry + 1);
}

function value_at(root: unknown, steps: readonly Step[]): unknown {
  return steps.reduce<unknown>((value, step) => (is_fields(value) ? value[step] : undefined), root);
}

function is_area(value: unknown): value is Parameters<typeof areaA1>[0] {
  return is_fields(value) && is_fields(value.start) && is_fields(value.end);
}

/** The entry in words, such as `validation rule "region" (A2:A5)`. */
function described(entry: unknown, steps: readonly Step[], start: number): string {
  const list = String(steps[start]);
  const what =
    typeof steps.at(-1) === "number"
      ? (ENTRY_NAMES[list] ?? list)
      : `"${steps.slice(start).join(".")}"`;
  if (!is_fields(entry)) return what;

  const label = [entry.label, entry.name, entry.id].find((name) => typeof name === "string");
  const [first] = Array.isArray(entry.ranges) ? entry.ranges : [entry.range];
  return `${what}${label === undefined ? "" : ` "${String(label)}"`}${is_area(first) ? ` (${areaA1(first)})` : ""}`;
}

/**
 * The metadata that `saved` holds. An entry that can't be read is left out with a warning that names
 * it, so that it takes nothing else with it: a protected range must not vanish because of a border.
 * Without a readable rest, it gives the first fault.
 */
export function readableMetadata(
  saved: unknown,
  context: XlsxCodecContext,
): { snapshot: WorkbookSnapshot } | { fault: string } {
  let checked = validateCodecSnapshot(saved, context);
  let fault = "";
  for (let round = 0; !checked.ok; round++) {
    const [first] = checked.errors;
    fault ||= first ? `: ${first.path}: ${first.message}` : "";
    const places = new Map<string, { steps: readonly Step[]; message: string }>();
    for (const { path, message } of checked.errors) {
      const steps = place_to_leave_out(steps_of(path));
      if (steps === undefined || value_at(saved, steps) === undefined) return { fault };

      const key = JSON.stringify(steps);
      if (!places.has(key)) places.set(key, { steps, message });
    }
    if (places.size === 0 || round === ROUNDS_MAX) return { fault };

    // From the end of each list, so that the places before it stay right.
    const from_the_end = [...places.values()].sort(
      (left, right) => Number(right.steps.at(-1)) - Number(left.steps.at(-1)) || 0,
    );
    for (const { steps, message } of from_the_end) {
      const is_sheet = steps[0] === "sheets";
      const sheet = is_sheet ? value_at(saved, steps.slice(0, 2)) : undefined;
      const entry = value_at(saved, steps);
      emitWarning(context, {
        code: "invalid-metadata",
        message: boundedErrorText(
          `Left out what can't be read in Sheetwrite's own data: ${described(entry, steps, is_sheet ? 2 : 1)}. ${message}`,
        ),
        ...(is_fields(sheet) && typeof sheet.name === "string" ? { sheet: sheet.name } : {}),
      });
      const holder = value_at(saved, steps.slice(0, -1));
      const last = steps.at(-1);
      if (Array.isArray(holder)) holder.splice(Number(last), 1);
      else if (is_fields(holder)) delete holder[String(last)];
    }
    checked = validateCodecSnapshot(saved, context);
  }
  return { snapshot: checked.value };
}
