// What a choice of a pivot field's items means, in one place for the field
// list, the dropdowns, the menus and the slicers.

import { ownValue, type PlainRecord } from "./plain-data.js";
import type { CellScalar } from "./types/cell.js";
import type { PivotDefinition, PivotFilter, PivotItemChoice } from "./types/pivot.js";

/** The list that an unchecked filter holds: none at "(All)", or why it isn't a choice. */
export function listedItems(
  filter: PlainRecord,
): { key: "only" | "allBut"; items: unknown[] } | string | undefined {
  const only = ownValue(filter, "only");
  const all_but = ownValue(filter, "allBut");
  // The older `values` would otherwise read as "(All)".
  if (ownValue(filter, "values") !== undefined || (only !== undefined && all_but !== undefined)) {
    return "A filter lists its items in either only or allBut";
  }
  if (only === undefined && all_but === undefined) return undefined;

  const items = only ?? all_but;
  if (!Array.isArray(items)) return "The items of a filter must be an array";
  if (only !== undefined && items.length === 0) return "A filter must keep at least one item";
  return { key: only === undefined ? "allBut" : "only", items };
}

/** A copy that shares no list. */
export function copyFilter({ field, only, allBut }: PivotFilter): PivotFilter {
  if (only) return { field, only: only.slice() };
  return allBut ? { field, allBut: allBut.slice() } : { field };
}

/** The choice of `filter`; undefined at "(All)". */
export function choiceOf(filter: PivotFilter | undefined): PivotItemChoice | undefined {
  if (filter?.only) return { only: filter.only };
  return filter?.allBut ? { allBut: filter.allBut } : undefined;
}

/** The choice in `field` of `pivot`; undefined at "(All)" and without a filter. */
export function itemChoice(pivot: PivotDefinition, field: number): PivotItemChoice | undefined {
  return choiceOf(pivot.filters?.find((filter) => filter.field === field));
}

/** Most items that a filter lists, and that the field list and the dropdowns show. */
export const LISTED_ITEMS_MAX = 10_000;
/** Shown when the items that would have to be listed are more than that. */
export const TOO_MANY_ITEMS = `This field has more than ${LISTED_ITEMS_MAX.toLocaleString("en-US")} items, so single items can't be left out. Use a label filter instead.`;

/** Whether `choice` takes every item, also those that come later. */
export function takesAll(choice: PivotItemChoice | undefined): boolean {
  return choice === undefined || choice.allBut?.length === 0;
}

/** Those of `items` that `choice` takes. */
export function chosenItems(
  choice: PivotItemChoice | undefined,
  items: readonly CellScalar[],
): CellScalar[] {
  if (choice === undefined) return [...items];
  const listed = new Set(choice.only ?? choice.allBut);
  return items.filter((item) => listed.has(item) === (choice.only !== undefined));
}

/** Every item ticked: "(All)", or `allBut` nothing where new items were let in before. */
export function everyItem(before: PivotItemChoice | undefined): PivotItemChoice | undefined {
  return before?.allBut ? { allBut: [] } : undefined;
}

/**
 * The choice after somebody ticks `kept` of all the `items`. It stays of the
 * kind that `before` is, so new items stay in or out as they were.
 */
export function tickedItems(
  before: PivotItemChoice | undefined,
  items: readonly CellScalar[],
  kept: readonly CellScalar[],
): PivotItemChoice | undefined {
  // Without the items nobody knows whether these are all.
  if (items.length === 0) return { only: [...kept] };

  const ticked = new Set(kept);
  const unticked = items.filter((item) => !ticked.has(item));
  if (unticked.length === 0) return everyItem(before);
  return before?.allBut ? { allBut: unticked } : { only: [...kept] };
}

/** The choice after somebody names the `kept` ones themselves, as a click on one button of a slicer does. */
export function namedItems(
  before: PivotItemChoice | undefined,
  items: readonly CellScalar[],
  kept: readonly CellScalar[],
): PivotItemChoice | undefined {
  return before?.allBut ? tickedItems(before, items, kept) : { only: [...kept] };
}

/**
 * `pivot` after somebody ticks `kept` of the `items` of `field`, or why it
 * can't be. `items` has one more than {@link LISTED_ITEMS_MAX} when there are
 * more: nobody saw those, so they must not drop out silently.
 */
export function withTickedItems(
  pivot: PivotDefinition,
  field: number,
  items: readonly CellScalar[],
  kept: readonly CellScalar[],
): PivotDefinition | string {
  const before = itemChoice(pivot, field);
  const drops_unseen =
    items.length > LISTED_ITEMS_MAX && kept.length < items.length && before?.only === undefined;
  if (drops_unseen) return TOO_MANY_ITEMS;
  return withItemChoice(pivot, field, tickedItems(before, items, kept));
}

/**
 * `pivot` with `choice` as the item filter of `field`, in the place of the one
 * it had. At "(All)", a field on an axis has no filter, and one in the Filters
 * area stays there.
 */
export function withItemChoice(
  pivot: PivotDefinition,
  field: number,
  choice: PivotItemChoice | undefined,
): PivotDefinition {
  const filters = pivot.filters ?? [];
  if (choice === undefined && (pivot.rows.includes(field) || pivot.columns.includes(field))) {
    return { ...pivot, filters: filters.filter((filter) => filter.field !== field) };
  }

  const next: PivotFilter = { field, ...choice };
  return {
    ...pivot,
    filters: filters.some((filter) => filter.field === field)
      ? filters.map((filter) => (filter.field === field ? next : filter))
      : [...filters, next],
  };
}
