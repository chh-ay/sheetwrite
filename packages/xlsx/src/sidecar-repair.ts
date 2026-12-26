import type { WorkbookSnapshot } from "@sheetwrite/core";
import { colToA1 } from "@sheetwrite/core/codec";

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

/** An import gives 64 warnings in all, and the rest of the file needs some, too. */
const NAMED_MAX = 20;

/** The longest list whose entries are tried one by one. Each try checks the whole metadata. */
const TRIED_MAX = 200;

/** The width of a column that says nothing about it. */
const USUAL_WIDTH = 75;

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
function place_to_leave_out(saved: unknown, steps: readonly Step[]): readonly Step[] | undefined {
  const start = steps[0] === "sheets" && typeof steps[1] === "number" ? 2 : 1;
  if (steps[start] === undefined || (start === 1 && steps[0] !== "workbook")) return undefined;
  if (steps[start] === "columns")
    return steps.length > start + 2 ? steps.slice(0, start + 3) : undefined;

  const entry = steps.findIndex((step, at) => at > start && typeof step === "number");
  if (entry !== -1) return steps.slice(0, entry + 1);

  // A field that is missing takes with it what can't do without it.
  let end = steps.length;
  while (end > start + 1 && value_at(saved, steps.slice(0, end)) === undefined) end--;
  return steps.slice(0, end);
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
  const areas = (Array.isArray(entry.ranges) ? entry.ranges : [entry.range]).filter(is_area);
  return `${what}${label === undefined ? "" : ` "${String(label)}"`}${areas.length === 0 ? "" : ` (${areas.map(areaA1).join(", ")})`}`;
}

/** A key that no other column of the sheet has. */
function free_key(columns: unknown, index: number): string {
  const taken = new Set(
    (Array.isArray(columns) ? columns : []).map((column) => is_fields(column) && column.key),
  );
  let key = `column${index + 1}`;
  for (let suffix = 2; taken.has(key); suffix++) key = `column${index + 1}_${suffix}`;
  return key;
}

/** What a column can't do without, as a column has it that only the file describes. */
function needed_of_column(saved: unknown, steps: readonly Step[]): string | number | undefined {
  if (steps[2] !== "columns") return undefined;

  const [field, index] = [steps.at(-1), Number(steps[3])];
  if (field === "key") return free_key(value_at(saved, steps.slice(0, 3)), index);
  if (field === "header") return colToA1(index);
  return field === "width" ? USUAL_WIDTH : undefined;
}

/** `["sheets", 2, "charts"]` as the check writes it, `sheets[2].charts`. */
function path_of(steps: readonly Step[]): string {
  return steps
    .map((step) => (typeof step === "number" ? `[${step}]` : `.${step}`))
    .join("")
    .slice(1);
}

/**
 * The entries of the list at `steps` that the check refuses, found by trying one after the other.
 * For charts, pictures and slicers it names only the list. Empty when no single one is to blame.
 */
function refused_entries(
  saved: unknown,
  steps: readonly Step[],
  context: XlsxCodecContext,
): (readonly Step[])[] {
  // An entry can be a list itself, as a row with its height is.
  const list = typeof steps.at(-1) === "string" ? value_at(saved, steps) : undefined;
  if (!Array.isArray(list) || list.length > TRIED_MAX) return [];

  const path = path_of(steps);
  const entries = [...list];
  const refused: (readonly Step[])[] = [];
  list.length = 0;
  for (const [index, entry] of entries.entries()) {
    list.push(entry);
    const checked = validateCodecSnapshot(saved, context);
    if (!checked.ok && checked.errors.some((error) => error.path.startsWith(path))) {
      list.pop();
      refused.push([...steps, index]);
    }
  }
  list.length = 0;
  for (const entry of entries) list.push(entry);
  return refused;
}

/** Takes the parts at `places` out of `saved`. All are found before the first one goes. */
function leave_out(saved: unknown, places: readonly (readonly Step[])[]): void {
  const gone = new Map<unknown[], Set<number>>();
  for (const steps of places) {
    const holder = value_at(saved, steps.slice(0, -1));
    const last = steps.at(-1);
    if (Array.isArray(holder)) {
      gone.set(holder, (gone.get(holder) ?? new Set()).add(Number(last)));
    } else if (is_fields(holder)) {
      const needed = needed_of_column(saved, steps);
      if (needed === undefined) delete holder[String(last)];
      else holder[String(last)] = needed;
    }
  }

  for (const [list, indexes] of gone) {
    const kept = list.filter((_, index) => !indexes.has(index));
    list.length = 0;
    for (const entry of kept) list.push(entry);
  }
}

interface LeftOut {
  readonly what: string;
  readonly why: string;
  readonly sheet?: string;
  readonly isLock: boolean;
}

/** Names what was left out. After the first ones the others are only counted, but never a lock. */
function warn_of(left_out: readonly LeftOut[], context: XlsxCodecContext): void {
  const locks = left_out.filter(({ isLock: is_lock }) => is_lock);
  if (locks.length > 0) {
    const names = locks.map(({ what, sheet }) =>
      sheet === undefined ? what : `${sheet}: ${what}`,
    );
    emitWarning(context, {
      code: "invalid-metadata",
      message: boundedErrorText(
        `These areas are no longer protected, because Sheetwrite's own data about them can't be read: ${names.join("; ")}`,
      ),
      lost: boundedErrorText(`Protection: ${names.join("; ")}`),
    });
  }

  const others = left_out.filter(({ isLock: is_lock }) => !is_lock);
  for (const { what, why, sheet } of others.slice(0, NAMED_MAX)) {
    emitWarning(context, {
      code: "invalid-metadata",
      message: boundedErrorText(
        `Left out what can't be read in Sheetwrite's own data: ${what}. ${why}`,
      ),
      ...(sheet === undefined ? {} : { sheet }),
    });
  }
  if (others.length > NAMED_MAX) {
    emitWarning(context, {
      code: "invalid-metadata",
      message: `Left out what can't be read in Sheetwrite's own data: ${others.length - NAMED_MAX} more entries`,
    });
  }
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
  const left_out: LeftOut[] = [];
  let checked = validateCodecSnapshot(saved, context);
  let fault = "";
  for (let round = 0; !checked.ok; round++) {
    const [first] = checked.errors;
    fault ||= first ? `: ${first.path}: ${first.message}` : "";
    const places = new Map<string, readonly Step[]>();
    const tried = new Set<string>();
    for (const { path, message } of checked.errors) {
      const whole = place_to_leave_out(saved, steps_of(path));
      if (whole === undefined) return { fault };

      const place = path_of(whole);
      if (tried.has(place)) continue;

      tried.add(place);
      const single = refused_entries(saved, whole, context);
      for (const steps of single.length > 0 ? single : [whole]) {
        const entry = value_at(saved, steps);
        if (entry === undefined && needed_of_column(saved, steps) === undefined) return { fault };

        const key = JSON.stringify(steps);
        if (places.has(key)) continue;

        places.set(key, steps);
        const start = steps[0] === "sheets" ? 2 : 1;
        const sheet = start === 2 ? value_at(saved, steps.slice(0, 2)) : undefined;
        left_out.push({
          what: described(entry, steps, start),
          why: message,
          isLock: steps[start] === "protectedRanges",
          ...(is_fields(sheet) && typeof sheet.name === "string" ? { sheet: sheet.name } : {}),
        });
      }
    }
    if (places.size === 0 || round === ROUNDS_MAX) return { fault };

    leave_out(saved, [...places.values()]);
    checked = validateCodecSnapshot(saved, context);
  }

  warn_of(left_out, context);
  return { snapshot: checked.value };
}
