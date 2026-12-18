// The items a date or number grouping of a pivot field makes, each with the
// key the engine groups by (crates/engine/src/pivot/grouping.rs) and the text
// Excel lists for it: `<1/1/2002`, `Jan` .. `Dec`, `>5/6/2006`, and `<1`,
// `1-2`, `3-4`, `>5`. The XLSX cache writes them as its `groupItems`; the field
// list keeps them when it puts a grouped field in Filters.

import { serialToDate } from "./date-serial.js";
import type { CellScalar } from "./types/cell.js";
import type { PivotFieldGroup } from "./types/pivot.js";

/** One item of a grouped field: the key the engine groups by, and Excel's text for it. */
export interface GroupItem {
  readonly key: CellScalar;
  readonly label: CellScalar;
}

type DateRule = Extract<PivotFieldGroup, { dates: unknown }>["dates"];
type NumberRule = Extract<PivotFieldGroup, { numbers: unknown }>["numbers"];
/** A grouping by date parts or number ranges. */
export type RangeRule = { dates: DateRule } | { numbers: NumberRule };

/** The keys of the items before the start and after the end, as the engine's. */
const BEFORE_START = -Number.MAX_VALUE;
const AFTER_END = Number.MAX_VALUE;
/** Most items one pivot field holds in Excel. */
const MAX_GROUP_ITEMS = 1_048_576;
const MONTH_NAMES = [
  "Jan",
  "Feb",
  "Mar",
  "Apr",
  "May",
  "Jun",
  "Jul",
  "Aug",
  "Sep",
  "Oct",
  "Nov",
  "Dec",
];
/** Days of each month in a leap year: a Days grouping lists 29 February. */
const LEAP_MONTH_DAYS = [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
/** A day key is `month * DAY_KEY_MONTH + day`, as the engine's. */
const DAY_KEY_MONTH = 100;
const HOURS_PER_HALF_DAY = 12;
const HOURS_PER_DAY = 24;
const QUARTERS_PER_YEAR = 4;
/** Minutes in an hour and seconds in a minute: the items of a Minutes or Seconds grouping. */
const PARTS_PER_HOUR_OR_MINUTE = 60;

/**
 * The items of grouped field `group` over its source field's distinct values
 * `values`: a date or number grouping's every item, as Excel lists them, or
 * each named group that holds one of `values` and each value in none.
 */
export function groupFieldItems(
  group: PivotFieldGroup,
  values: readonly CellScalar[],
): GroupItem[] {
  if ("items" in group) {
    const named = group.items.filter((entry) => entry.items.some((item) => values.includes(item)));
    const loose = values.filter(
      (value) => !group.items.some((entry) => entry.items.includes(value)),
    );
    return [
      ...named.map((entry) => ({ key: entry.name, label: entry.name })),
      ...loose.map((value) => ({ key: value, label: value })),
    ];
  }
  let smallest = Number.POSITIVE_INFINITY;
  let largest = Number.NEGATIVE_INFINITY;
  let is_whole = true;
  for (const value of values) {
    if (typeof value !== "number") continue;
    smallest = Math.min(smallest, value);
    largest = Math.max(largest, value);
    is_whole &&= Number.isInteger(value);
  }
  const rule: RangeRule = "dates" in group ? { dates: group.dates } : { numbers: group.numbers };
  const { start, end } = rangeBounds(rule, smallest, largest);
  return rangeGroupItems(rule, start, end, is_whole) ?? [];
}

/** A number in General format's 15 significant digits. */
function general(number: number): string {
  return String(Number(number.toPrecision(15)));
}

/** `m/d/yyyy`, the short date Excel lists in out-of-range items. */
function short_date(serial: number): string {
  const date = serialToDate(serial);
  if (serial < 1 || !Number.isFinite(date.getTime())) return general(serial);
  return `${date.getUTCMonth() + 1}/${date.getUTCDate()}/${date.getUTCFullYear()}`;
}

/**
 * The bounds a range grouping lists its items between: its own, else its base
 * field's smallest and largest number, a date start on its day, as the engine
 * binds them.
 */
export function rangeBounds(
  rule: RangeRule,
  smallest: number,
  largest: number,
): { start: number; end: number } {
  const own = "dates" in rule ? rule.dates : rule.numbers;
  const [low, high] = smallest > largest ? [0, 0] : [smallest, largest];
  return {
    start: own.start ?? ("dates" in rule ? Math.floor(low) : low),
    end: own.end ?? high,
  };
}

/**
 * Every item a date or number grouping makes between `start` and `end`, in
 * Excel's order; undefined when there are more than a field may hold.
 * `wholeValues` tells whether every number of the base field is whole, which
 * decides how number ranges are labelled.
 */
export function rangeGroupItems(
  rule: RangeRule,
  start: number,
  end: number,
  wholeValues: boolean,
): GroupItem[] | undefined {
  const items: GroupItem[] = [];
  if ("numbers" in rule) {
    const { by } = rule.numbers;
    // At least one range, and the last one takes the end: 0 to 8 by 2 makes
    // `0-1`, `2-3`, `4-5`, `6-8` and `>8` (verified in Excel 16.0.20625).
    const ranges = Math.max(1, Math.ceil(Number(((end - start) / by).toPrecision(15))));
    if (!(ranges <= MAX_GROUP_ITEMS)) return undefined;
    // Over whole numbers with whole bounds and width, a range ends one below
    // the next (`0-9`); other ranges end where the next starts (`0-2.5`).
    const whole =
      wholeValues && Number.isInteger(by) && Number.isInteger(start) && Number.isInteger(end);
    items.push({ key: BEFORE_START, label: `<${general(start)}` });
    for (let index = 0; index < ranges; index++) {
      const low = start + index * by;
      const whole_high = index === ranges - 1 ? Math.max(low + by - 1, end) : low + by - 1;
      const high = whole ? whole_high : low + by;
      items.push({ key: low, label: `${general(low)}-${general(high)}` });
    }
    items.push({ key: AFTER_END, label: `>${general(start + ranges * by)}` });
    return items;
  }

  const { by, days = 1 } = rule.dates;
  const add = (key: number, label: string) => items.push({ key, label });
  add(BEFORE_START, `<${short_date(start)}`);
  if (by === "days" && days > 1) {
    const runs = Math.max(0, Math.floor((Math.floor(end) - start) / days) + 1);
    if (!(runs <= MAX_GROUP_ITEMS)) return undefined;
    for (let run = 0; run < runs; run++) {
      const first = start + run * days;
      add(run, `${short_date(first)} - ${short_date(first + days - 1)}`);
    }
  } else if (by === "days") {
    LEAP_MONTH_DAYS.forEach((count, month) => {
      for (let day = 1; day <= count; day++) {
        add((month + 1) * DAY_KEY_MONTH + day, `${day}-${MONTH_NAMES[month]}`);
      }
    });
  } else if (by === "months") {
    MONTH_NAMES.forEach((name, month) => add(month + 1, name));
  } else if (by === "quarters") {
    for (let quarter = 1; quarter <= QUARTERS_PER_YEAR; quarter++) add(quarter, `Qtr${quarter}`);
  } else if (by === "years") {
    const first = serialToDate(start).getUTCFullYear();
    const last = serialToDate(end).getUTCFullYear();
    if (!(last - first < MAX_GROUP_ITEMS)) return undefined;
    for (let year = first; year <= last; year++) add(year, String(year));
  } else if (by === "hours") {
    for (let hour = 0; hour < HOURS_PER_DAY; hour++) {
      const shown = hour % HOURS_PER_HALF_DAY || HOURS_PER_HALF_DAY;
      add(hour, `${shown} ${hour < HOURS_PER_HALF_DAY ? "AM" : "PM"}`);
    }
  } else {
    for (let part = 0; part < PARTS_PER_HOUR_OR_MINUTE; part++) {
      add(part, `:${String(part).padStart(2, "0")}`);
    }
  }
  add(AFTER_END, `>${short_date(end)}`);
  return items;
}
