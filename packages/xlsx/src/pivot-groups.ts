import type { CellScalar, PivotDateGroupBy, PivotFieldGroup } from "@sheetwrite/core";
import type { GroupItem, RangeRule, ScalarSort } from "@sheetwrite/core/codec";

import { isoDateSerial, serialIsoDate } from "./format.js";
import { encodeXstring, escapeXml, type XmlElement, xmlAttribute, xmlBoolean } from "./xml.js";

/*
 * Grouped pivot fields in a pivot cache (ECMA-376 Part 1, 18.10.1.27
 * fieldGroup, 18.10.1.78 rangePr, 18.10.1.28 discretePr and 18.10.1.36
 * groupItems). A grouped field lists every item its grouping can make in
 * `groupItems` (core's `rangeGroupItems` for dates and number ranges), and
 * the pivot table's items point into that list.
 */

type DateRule = Extract<PivotFieldGroup, { dates: unknown }>["dates"];
type NumberRule = Extract<PivotFieldGroup, { numbers: unknown }>["numbers"];
type ItemGroups = Extract<PivotFieldGroup, { items: unknown }>["items"];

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

/** A shared item; with `dates`, a number is a date (`d`). */
export function sharedItemXml(value: CellScalar, dates = false): string {
  if (value === null) return "<m/>";
  if (typeof value === "string") return `<s v="${escapeXml(encodeXstring(value))}"/>`;
  if (typeof value === "boolean") return `<b v="${value ? 1 : 0}"/>`;
  return dates ? `<d v="${serialIsoDate(value)}"/>` : `<n v="${value}"/>`;
}

/** Whether two values are one pivot item: text compares without case. */
export function samePivotItem(left: CellScalar, right: CellScalar): boolean {
  return typeof left === "string" && typeof right === "string"
    ? left.toLowerCase() === right.toLowerCase()
    : left === right;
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
  sort: ScalarSort,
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
  const places = new Map(sort(entries.map((entry) => entry.key)).map((key, place) => [key, place]));
  entries.sort((left, right) => (places.get(left.key) ?? 0) - (places.get(right.key) ?? 0));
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
