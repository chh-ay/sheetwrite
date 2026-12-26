import type { CellScalar, PivotFilter, PivotItemChoice } from "@sheetwrite/core";
import { sortScalars } from "@sheetwrite/core/codec";

import { type XmlElement, xmlAttribute, xmlBoolean } from "./xml.js";

/*
 * The item filter of a pivot field in its `pivotField` (ECMA-376 Part 1,
 * 18.10.1.69): hidden items have `h`, and with `includeNewItemsInFilter` new
 * items count. A report filter on one item names it in its page field instead
 * (verified in Excel 16.0.20625).
 */

/** Tells whether `filter` counts an item, with text compared without case. */
export function chosenItemTest(filter: PivotFilter | undefined): (item: CellScalar) => boolean {
  const list = filter?.only ?? filter?.allBut;
  if (list === undefined) return () => true;
  const key = (item: CellScalar) => (typeof item === "string" ? item.toLowerCase() : item);
  const listed = new Set(list.map(key));
  const is_kept = filter?.only !== undefined;
  return (item) => listed.has(key(item)) === is_kept;
}

/** How a `pivotField` with `items` says the choice of `filter`; `is_page` for a report filter. */
export function writtenItemChoice(
  filter: PivotFilter | undefined,
  items: readonly CellScalar[],
  is_page: boolean,
) {
  const is_chosen = chosenItemTest(filter);
  const names_item = is_page && filter?.only?.length === 1 && items.some(is_chosen);
  const hides_items = !names_item && (filter?.only ?? filter?.allBut ?? []).length > 0;
  const is_hidden = (item: CellScalar) => hides_items && !is_chosen(item);
  let loss: string | undefined;
  if (filter?.only && !names_item && !items.some(is_hidden)) {
    loss = "its source has no others now; Excel opens that filter with every item";
  } else if (items.length > 0 && items.every(is_hidden)) {
    // Verified for a report filter in Excel 16.0.20625: it ticks the first item.
    loss = "its source has none of them now; Excel can show another item instead";
  }
  return {
    attributes: `${is_page && hides_items ? ' multipleItemSelectionAllowed="1"' : ""}${filter?.allBut ? ' includeNewItemsInFilter="1"' : ""}`,
    isHidden: is_hidden,
    /** Whether the page field names this item. */
    isPageItem: (item: CellScalar) => names_item && is_chosen(item),
    /** What Excel shows instead, when it can't show this choice. */
    loss,
  };
}

/**
 * The choice of `pivot_field`: undefined at "(All)", or why it can't be read.
 * `page_item` is the position that its page field names, and `value_of` the
 * value of an item.
 */
export function readItemChoice(
  pivot_field: XmlElement,
  items: readonly XmlElement[],
  page_item: string | undefined,
  value_of: (item: XmlElement) => CellScalar | undefined,
): PivotItemChoice | string | undefined {
  const values_of = (listed: readonly XmlElement[]): CellScalar[] | null => {
    const values = listed.map(value_of);
    return values.includes(undefined) ? null : sortScalars(values as CellScalar[]);
  };
  const unknown_item = "its filter names an item Sheetwrite cannot represent";

  if (page_item !== undefined) {
    const item = items[Number(page_item)];
    if (!item || xmlAttribute(item, "t") !== undefined) {
      return "its page filter names a missing item";
    }
    const only = values_of([item]);
    return only ? { only } : unknown_item;
  }

  const data_items = items.filter((item) => xmlAttribute(item, "t") === undefined);
  const is_hidden = (item: XmlElement) => xmlBoolean(xmlAttribute(item, "h"));
  const hidden = data_items.filter(is_hidden);
  if (xmlBoolean(xmlAttribute(pivot_field, "includeNewItemsInFilter"))) {
    const all_but = values_of(hidden);
    return all_but ? { allBut: all_but } : unknown_item;
  }
  if (hidden.length === 0) return undefined;
  if (hidden.length === data_items.length) return "it filters out every value";
  const only = values_of(data_items.filter((item) => !is_hidden(item)));
  return only ? { only } : unknown_item;
}
