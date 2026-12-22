// The rows and columns of a PivotTable as Excel saves them (`rowItems` and
// `colItems`). Without both, Excel drops the series formats of its PivotChart
// when it refreshes the file (verified in Excel 16.0.20625).

import type { CellScalar, PivotAxisLine, PivotCollapsed } from "@sheetwrite/core";

import type { PivotAreaFields } from "./pivot-area.js";
import { samePivotItem } from "./pivot-groups.js";

/** An axis as the definition has it. */
interface PivotAxisFields {
  /** The definition's fields on the axis, outermost first. */
  readonly fields: readonly number[];
  /** The place of Σ Values among them, or -1. */
  readonly valuesAt: number;
}

/** One entry: the attributes that say what it is, and the position of each item it names. */
interface AxisEntry {
  readonly type: "" | "default" | "grand" | "blank";
  /** The data field it shows. */
  readonly data: number;
  /** One per axis field down to the line's own; {@link NO_ITEM} for a hidden one above Σ Values. */
  readonly positions: readonly number[];
}

/** The position Excel writes for a field that has no item on the line, hidden by a collapsed one. */
const NO_ITEM = 1_048_832;

const LINE_TYPES = { item: "", total: "default", blank: "blank" } as const;

/** How many leading items `entry` shares with the one before it; Excel writes those once. */
function repeated_items({ positions }: AxisEntry, before: AxisEntry | undefined): number {
  if (before === undefined) return 0;

  // After the collapsed item's own line, the hidden fields count as shared.
  const differs = positions.findIndex(
    (position, at) => position !== (before.positions[at] ?? NO_ITEM),
  );
  // An entry names its own item even when all are shared, as a second value's subtotal does.
  return differs < 0 ? Math.max(0, positions.length - 1) : differs;
}

function entry_xml(entry: AxisEntry, before: AxisEntry | undefined): string {
  const { type, data, positions } = entry;
  const repeated = repeated_items(entry, before);
  const attributes = [
    type === "" ? "" : ` t="${type}"`,
    repeated > 0 ? ` r="${repeated}"` : "",
    data > 0 ? ` i="${data}"` : "",
  ].join("");
  const items = positions
    .slice(repeated)
    .map((position) => (position === 0 ? "<x/>" : `<x v="${position}"/>`))
    .join("");

  return items === "" ? `<i${attributes}/>` : `<i${attributes}>${items}</i>`;
}

/**
 * The `lines` of an axis as element `name`. Empty when the file lists no
 * position for an item: Excel then lays the axis out when it refreshes.
 */
export function axisItemsXml(
  name: "rowItems" | "colItems",
  { fields, valuesAt }: PivotAxisFields,
  lines: readonly PivotAxisLine[],
  areas: PivotAreaFields,
): string {
  const entries = lines.map(({ kind, items, value }): AxisEntry => {
    const data = value === null ? 0 : (areas.dataIndex(value) ?? -1);
    if (kind === "total" && items.length === 0) return { type: "grand", data, positions: [0] };

    const positions = items.map((item, at) => areas.position(fields[at] ?? -1, item));
    // A subtotal names what is above its own field, so Σ Values only there.
    const names_value = value !== null && (kind === "item" || valuesAt < items.length);
    if (names_value) {
      while (positions.length < valuesAt) positions.push(NO_ITEM);
      positions.splice(valuesAt, 0, data);
    }

    return { type: LINE_TYPES[kind], data, positions };
  });

  const is_unknown = ({ data, positions }: AxisEntry) =>
    data < 0 || positions.some((position) => position < 0);
  if (entries.length === 0 || entries.some(is_unknown)) return "";

  const xml = entries.map((entry, at) => entry_xml(entry, entries[at - 1]));
  return `<${name} count="${xml.length}">${xml.join("")}</${name}>`;
}

/** Whether `item` is collapsed: with `all`, the listed items are the ones that stay open. */
export function isCollapsedItem({ all, items = [] }: PivotCollapsed, item: CellScalar): boolean {
  return (all === true) !== items.some((entry) => samePivotItem(entry, item));
}
