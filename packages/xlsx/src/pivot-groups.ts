import type { CellScalar, PivotDateGroupBy, PivotFieldGroup } from "@sheetwrite/core";
import { serialToDate } from "@sheetwrite/core/codec";

import { isoDateSerial, serialIsoDate } from "./format.js";
import { type XmlElement, xmlAttribute, xmlBoolean } from "./xml.js";

/*
 * Grouped pivot fields in a pivot cache (ECMA-376 Part 1, 18.10.1.27
 * fieldGroup, 18.10.1.78 rangePr, 18.10.1.28 discretePr and 18.10.1.36
 * groupItems). A grouped field lists every item its grouping can make in
 * `groupItems`, and the pivot table's items point into that list. Each item
 * here carries the key the engine groups by (pivot_grouping.rs), so filters,
 * sorts by value and base items name items as definitions do, and the text
 * Excel lists for it, as ECMA-376's example does: `<1/1/2002`, `Jan` ..
 * `Dec`, `>5/6/2006`, and `<1`, `1-2`, `3-4`, `>5`.
 */

/** One item of a grouped field: the key the engine groups by, and Excel's text for it. */
export interface GroupItem {
  readonly key: CellScalar;
  readonly label: CellScalar;
}

type DateRule = Extract<PivotFieldGroup, { dates: unknown }>["dates"];
type NumberRule = Extract<PivotFieldGroup, { numbers: unknown }>["numbers"];
/** A grouping by date parts or number ranges, which `rangePr` holds. */
export type RangeRule = { dates: DateRule } | { numbers: NumberRule };
type ItemGroups = Extract<PivotFieldGroup, { items: unknown }>["items"];

/** The keys of the items before the start and after the end, as the engine's. */
const BEFORE_START = -Number.MAX_VALUE;
const AFTER_END = Number.MAX_VALUE;
/** Most items one pivot field holds in Excel. */
const MAX_GROUP_ITEMS = 1_048_576;
/** `ST_GroupBy` values that group dates. */
const DATE_PARTS: readonly PivotDateGroupBy[] = [
  "seconds",
  "minutes",
  "hours",
  "days",
  "months",
  "quarters",
  "years",
];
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

/** Excel's pivot item order: numbers, text, logical values, then blanks. */
function scalar_rank(value: CellScalar): number {
  if (typeof value === "number") return 0;
  if (typeof value === "string") return 1;
  if (typeof value === "boolean") return 2;
  return 3;
}

/** Compares two pivot items in Excel's ascending item order. */
export function comparePivotItems(left: CellScalar, right: CellScalar): number {
  const rank = scalar_rank(left) - scalar_rank(right);
  if (rank !== 0) return rank;
  if (typeof left === "number" && typeof right === "number") return left - right;
  if (typeof left === "string" && typeof right === "string") {
    const folded = left.toLowerCase().localeCompare(right.toLowerCase());
    return folded !== 0 ? folded : left.localeCompare(right);
  }
  return Number(left) - Number(right);
}

/** Whether two values are one pivot item: text compares without case. */
export function samePivotItem(left: CellScalar, right: CellScalar): boolean {
  return typeof left === "string" && typeof right === "string"
    ? left.toLowerCase() === right.toLowerCase()
    : left === right;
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

/** The `rangePr` of a range grouping listed between `start` and `end`; Auto bounds keep the defaults. */
export function rangePrXml(rule: RangeRule, start: number, end: number): string {
  const own = "dates" in rule ? rule.dates : rule.numbers;
  const auto = `${own.start === undefined ? "" : ' autoStart="0"'}${own.end === undefined ? "" : ' autoEnd="0"'}`;
  if ("numbers" in rule) {
    return `<rangePr${auto} startNum="${start}" endNum="${end}" groupInterval="${rule.numbers.by}"/>`;
  }
  const { by, days = 1 } = rule.dates;
  return `<rangePr${auto} groupBy="${by}" startDate="${serialIsoDate(start)}" endDate="${serialIsoDate(end)}"${days > 1 ? ` groupInterval="${days}"` : ""}/>`;
}

/**
 * The grouping a `rangePr` holds and the bounds Excel listed its items
 * between, or why it cannot be read.
 */
export function readRangePr(
  range: XmlElement,
): { rule: RangeRule; start: number; end: number } | string {
  const group_by = xmlAttribute(range, "groupBy") ?? "range";
  const flag = (name: string) => {
    const value = xmlAttribute(range, name);
    return value === undefined || xmlBoolean(value);
  };
  const interval = Number(xmlAttribute(range, "groupInterval") ?? 1);
  if (!(interval > 0) || !Number.isFinite(interval)) return "its grouping has no interval";
  if (group_by === "range") {
    const start = Number(xmlAttribute(range, "startNum"));
    const end = Number(xmlAttribute(range, "endNum"));
    if (!Number.isFinite(start) || !Number.isFinite(end))
      return "its number grouping has no bounds";
    const numbers: NumberRule = { by: interval };
    if (!flag("autoStart")) numbers.start = start;
    if (!flag("autoEnd")) numbers.end = end;
    return { rule: { numbers }, start, end };
  }
  const by = DATE_PARTS.find((part) => part === group_by);
  const start = isoDateSerial(xmlAttribute(range, "startDate") ?? "");
  const end = isoDateSerial(xmlAttribute(range, "endDate") ?? "");
  if (!by || start === undefined || end === undefined) return "its date grouping cannot be read";
  if (interval !== 1 && (by !== "days" || !Number.isSafeInteger(interval))) {
    return "its date grouping has an interval Excel's Grouping dialog does not offer";
  }
  const dates: DateRule = { by };
  if (interval > 1) dates.days = interval;
  if (!flag("autoStart")) dates.start = start;
  if (!flag("autoEnd")) dates.end = end;
  return { rule: { dates }, start, end };
}

/**
 * The items of a Group Selection over `base_items`, the base field's items:
 * each named group and each item in no group, in Excel's item order, and the
 * index of the item each base item falls in (`discretePr`).
 */
export function itemGroupItems(
  groups: ItemGroups,
  base_items: readonly CellScalar[],
): { items: GroupItem[]; members: number[] } {
  const owner = base_items.map((value) =>
    groups.findIndex((group) => group.items.some((item) => samePivotItem(item, value))),
  );
  const entries: GroupItem[] = [];
  const named = new Set<number>();
  for (const group of owner) {
    if (group < 0 || named.has(group)) continue;
    named.add(group);
    const name = groups[group]?.name ?? "";
    entries.push({ key: name, label: name });
  }
  base_items.forEach((value, index) => {
    if ((owner[index] ?? -1) < 0) entries.push({ key: value, label: value });
  });
  entries.sort((left, right) => comparePivotItems(left.key, right.key));
  const members = base_items.map((value, index) => {
    const group = owner[index] ?? -1;
    const key = group < 0 ? value : (groups[group]?.name ?? "");
    return entries.findIndex((entry) => entry.key === key);
  });
  return { items: entries, members };
}

/**
 * The named groups of a Group Selection and the key of each of its items,
 * from the base item each `discretePr` index places and `group_items`. A
 * group item that holds one base item with its own text is that item.
 */
export function readItemGroups(
  members: readonly number[],
  group_items: readonly CellScalar[],
  base_items: readonly (CellScalar | undefined)[],
): { groups: ItemGroups; keys: CellScalar[] } | string {
  if (members.length !== base_items.length) return "its grouping does not cover its items";
  const groups: ItemGroups = [];
  const keys: CellScalar[] = [];
  for (const [index, label] of group_items.entries()) {
    const held: CellScalar[] = [];
    for (const [base, group] of members.entries()) {
      if (group !== index) continue;
      const value = base_items[base];
      if (value === undefined) return "its grouping holds an item Sheetwrite cannot represent";
      held.push(value);
    }
    const [only] = held;
    if (held.length === 1 && only !== undefined && samePivotItem(only, label)) {
      keys.push(only);
    } else {
      const name = String(label ?? "");
      if (held.length > 0) groups.push({ name, items: held });
      keys.push(name);
    }
  }
  return { groups, keys };
}
