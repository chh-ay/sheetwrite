// Excel's Expand/Collapse for a pivot's items: the +/- buttons beside the
// labels of an outer field's items, a double-click on such a label, and the
// Expand/Collapse ▸ rows of the PivotTable menu. Each writes the pivot's
// `collapsed` entries, one undo step each; the engine lays the collapsed
// items out with their totals and without their inner items.
// https://support.microsoft.com/en-us/excel/expand-collapse-or-show-details-in-a-pivottable-or-pivotchart

import type { CellScalar } from "../types/cell.js";
import type { ContextMenuItem } from "../types/grid.js";
import type { PivotCollapsed, PivotDefinition } from "../types/pivot.js";
import type { PivotCell } from "./pivot-cell.js";

/** An item as the engine groups it: blank, `FALSE`, 0 and "" are one item, text without case. */
function item_key(value: CellScalar): string {
  if (value === null || value === false || value === 0 || value === "") return "";
  if (typeof value === "number") return `n${value}`;
  if (typeof value === "boolean") return "t";
  return `s${value.toLowerCase()}`;
}

/** Whether two items of a field are one item, as the engine groups them. */
export function isSamePivotItem(a: CellScalar, b: CellScalar): boolean {
  return item_key(a) === item_key(b);
}

/** Whether `item` of axis field `field` is collapsed in `pivot`. */
function is_item_collapsed(pivot: PivotDefinition, field: number, item: CellScalar): boolean {
  const entry = pivot.collapsed?.find((candidate) => candidate.field === field);
  if (entry === undefined) return false;
  const key = item_key(item);
  const listed = (entry.items ?? []).some((other) => item_key(other) === key);
  return entry.all === true ? !listed : listed;
}

/**
 * `pivot` with the collapsed entry of `field` replaced by `entry`, or dropped
 * for null.
 */
function with_entry(
  pivot: PivotDefinition,
  field: number,
  entry: PivotCollapsed | null,
): PivotDefinition {
  const others = (pivot.collapsed ?? []).filter((candidate) => candidate.field !== field);
  const collapsed = entry === null ? others : [...others, entry];
  const next: PivotDefinition = { ...pivot, collapsed };
  if (collapsed.length === 0) delete next.collapsed;
  return next;
}

/** `pivot` with `item` of axis field `field` collapsed, or expanded. */
function set_item_collapsed(
  pivot: PivotDefinition,
  field: number,
  item: CellScalar,
  collapsed: boolean,
): PivotDefinition {
  if (is_item_collapsed(pivot, field, item) === collapsed) return pivot;
  const entry = pivot.collapsed?.find((candidate) => candidate.field === field);
  const all = entry?.all === true;
  const key = item_key(item);
  // Under `all` the items are the expanded ones, so collapsing takes one out.
  const items =
    collapsed !== all
      ? [...(entry?.items ?? []), item]
      : (entry?.items ?? []).filter((other) => item_key(other) !== key);
  if (!all && items.length === 0) return with_entry(pivot, field, null);
  return with_entry(pivot, field, {
    field,
    ...(items.length > 0 ? { items } : {}),
    ...(all ? { all: true as const } : {}),
  });
}

/** `pivot` with every item of axis field `field` collapsed (Collapse Entire Field), or expanded. */
function set_field_collapsed(
  pivot: PivotDefinition,
  field: number,
  collapsed: boolean,
): PivotDefinition {
  return with_entry(pivot, field, collapsed ? { field, all: true } : null);
}

/** The fields of `cell`'s axis, outermost first, and its field's level among them. */
function axis_of(cell: PivotCell): { fields: readonly number[]; level: number } | null {
  if (cell.field === null) return null;
  const { axis, level } = cell.field;
  return { fields: axis === "rows" ? cell.pivot.rows : cell.pivot.columns, level };
}

/** The item a label shows: the last of its axis's items. */
function label_item(cell: PivotCell): CellScalar | undefined {
  if (cell.field === null) return undefined;
  return (cell.field.axis === "rows" ? cell.rowItems : cell.columnItems).at(-1)?.value;
}

/**
 * The pivot after toggling the item `cell` labels, or null when its field is
 * the innermost of its axis, which has nothing to expand: a +/- button or a
 * double-click on an outer item's label.
 */
export function togglePivotItem(cell: PivotCell): PivotDefinition | null {
  const axis = axis_of(cell);
  const item = label_item(cell);
  const field = axis?.fields[axis.level];
  if (!axis || field === undefined || item === undefined || axis.level >= axis.fields.length - 1) {
    return null;
  }
  return set_item_collapsed(cell.pivot, field, item, !is_item_collapsed(cell.pivot, field, item));
}

/**
 * The fields Show Detail offers for an item of the innermost field of
 * `cell`'s axis: every source field on neither axis, by `names`. None for a
 * pivot without values, where Excel's double-click does nothing.
 */
export function showDetailFields(
  cell: PivotCell,
  names: readonly string[],
): { field: number; name: string }[] {
  const axis = axis_of(cell);
  const { pivot } = cell;
  if (!axis || axis.level < axis.fields.length - 1 || pivot.values.length === 0) return [];
  const placed = new Set([...pivot.rows, ...pivot.columns]);
  return names.flatMap((name, field) => (placed.has(field) ? [] : [{ field, name }]));
}

/**
 * Show Detail's change: `added` becomes the innermost field of `cell`'s
 * axis, and of the items of the field that was innermost only the one
 * `cell` labels shows its detail, as Excel expands just that item.
 */
export function withShowDetail(cell: PivotCell, added: number): PivotDefinition | null {
  const axis = axis_of(cell);
  const item = label_item(cell);
  const field = axis?.fields[axis.level];
  if (!axis || field === undefined || item === undefined || cell.field === null) return null;
  const { pivot } = cell;
  const on_rows = cell.field.axis === "rows";
  const rows = pivot.rows.filter((candidate) => candidate !== added);
  const columns = pivot.columns.filter((candidate) => candidate !== added);
  const placed: PivotDefinition = {
    ...pivot,
    rows: on_rows ? [...rows, added] : rows,
    columns: on_rows ? columns : [...columns, added],
  };
  return with_entry(placed, field, { field, items: [item], all: true });
}

/**
 * Excel's Expand/Collapse ▸ rows for the item label `cell`: Expand and
 * Collapse the item, Expand and Collapse Entire Field, then Collapse to each
 * outer field and Expand to each field past the next inner one. On an item
 * of the innermost field, Expand is Show Detail, `showDetail`, which is
 * undefined when there is no field to add. `name` names a field; `commit`
 * applies one change as one undo step.
 */
export function expandCollapseRows(
  cell: PivotCell,
  name: (field: number) => string,
  commit: (next: PivotDefinition) => void,
  showDetail?: () => void,
): ContextMenuItem[] {
  const axis = axis_of(cell);
  const item = label_item(cell);
  const field = axis?.fields[axis.level];
  if (!axis || field === undefined || item === undefined) return [];
  const { pivot } = cell;
  const inner = axis.level < axis.fields.length - 1;
  const collapsed = is_item_collapsed(pivot, field, item);
  const entry = pivot.collapsed?.find((candidate) => candidate.field === field);
  const rows: ContextMenuItem[] = [
    {
      id: "pivotExpand",
      label: "Expand",
      icon: "pivotExpand",
      disabled: inner ? !collapsed : showDetail === undefined,
      onClick: () =>
        inner ? commit(set_item_collapsed(pivot, field, item, false)) : showDetail?.(),
    },
    {
      id: "pivotCollapse",
      label: "Collapse",
      icon: "pivotCollapse",
      disabled: !inner || collapsed,
      onClick: () => commit(set_item_collapsed(pivot, field, item, true)),
    },
    { action: "separator" },
    {
      id: "pivotExpandField",
      label: "Expand Entire Field",
      icon: "pivotExpandField",
      disabled: !inner || entry === undefined,
      onClick: () => commit(set_field_collapsed(pivot, field, false)),
    },
    {
      id: "pivotCollapseField",
      label: "Collapse Entire Field",
      icon: "pivotCollapseField",
      disabled: !inner || (entry?.all === true && entry.items === undefined),
      onClick: () => commit(set_field_collapsed(pivot, field, true)),
    },
  ];
  const outer = axis.fields.slice(0, axis.level);
  const deeper = axis.fields.slice(axis.level + 2);
  if (outer.length + deeper.length > 0) rows.push({ action: "separator" });
  for (const [level, target] of outer.entries()) {
    rows.push({
      id: `pivotCollapseTo${level}`,
      label: `Collapse to "${name(target)}"`,
      icon: "pivotCollapseField",
      onClick: () => commit(set_field_collapsed(pivot, target, true)),
    });
  }
  for (const [offset, target] of deeper.entries()) {
    // Expanding to a field shows it: every field outside it expands.
    const through = axis.fields.slice(0, axis.level + 2 + offset);
    rows.push({
      id: `pivotExpandTo${axis.level + 2 + offset}`,
      label: `Expand to "${name(target)}"`,
      icon: "pivotExpandField",
      onClick: () =>
        commit(
          through.reduce(
            (next, outer_field) => set_field_collapsed(next, outer_field, false),
            pivot,
          ),
        ),
    });
  }
  return rows;
}
