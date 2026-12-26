// What a pivot's cells do in the grid, as Excel's PivotTable does: the
// right-click PivotTable menu, a double-click (Show Details on a value, Field
// Settings on a field's caption, expand or collapse on an outer item's
// label), typing over a caption or an item's label (its custom name), the
// +/- buttons and Generate GetPivotData while a formula points at a value.
// The panel chunk loads this with the field list; panel-loader.ts reaches it.
// https://support.microsoft.com/en-us/office/overview-of-pivottables-and-pivotcharts-527c8fa3-02c0-445a-a2db-7794676bce96

import { cellA1 } from "../a1.js";
import { serialToDate } from "../date-serial.js";
import { numberFormatDateKind } from "../number-texts.js";
import { AGGREGATION_LABELS, pivotValueCaption } from "../pivot-calculations.js";
import { pivotDialogsOf } from "../pivot-dialog-host.js";
import {
  chosenItems,
  itemChoice,
  LISTED_ITEMS_MAX,
  namedItems,
  withItemChoice,
  withTickedItems,
} from "../pivot-item-choice.js";
import { sourceFieldSpan } from "../pivot-source-cells.js";
import { storeEngine } from "../store/engine-registry.js";
import type { CellScalar } from "../types/cell.js";
import type { CellAddress, SheetId } from "../types/coordinates.js";
import type { ContextMenuItem, Grid } from "../types/grid.js";
import type { PivotDefinition } from "../types/pivot.js";
import { rejectionMessage } from "./panel-dom.js";
import { type PivotCell, pivotCellAt } from "./pivot-cell.js";
import { pivotFieldName } from "./pivot-dialog-model.js";
import { PIVOT_CANNOT_CHANGE, pivotAlert, showPivotDetails } from "./pivot-drill.js";
import {
  expandCollapseRows,
  isSamePivotItem,
  showDetailFields,
  togglePivotItem,
  withShowDetail,
} from "./pivot-expand.js";
import {
  canUngroup,
  groupOf,
  withFieldSort,
  withGroupSelection,
  withoutGroup,
} from "./pivot-group-model.js";
import { movedPivotItem } from "./pivot-item-order.js";
import { engineFieldItems } from "./pivot-items.js";
import {
  type PivotPlacement,
  placeField,
  removeField,
  setAggregation,
  setSortOrder,
  setValueName,
} from "./pivot-model.js";

/** Excel's message for a custom name that a source field already has. */
const NAME_EXISTS = "PivotTable field name already exists.";
/** One more than a filter lists, so an overflow is visible. */
const ITEM_LIMIT = LISTED_ITEMS_MAX + 1;
/** The aggregations Summarize Values By lists before More Options…, in Excel's order. */
const SUMMARIZE_BY = ["SUM", "COUNT", "AVERAGE", "MAX", "MIN"] as const;

/** The field list's parts the PivotTable menu drives. */
export interface PivotFieldListHooks {
  /** Open the field list of pivot `id`, at the settings of `placement` when given. */
  open(grid: Grid, sheet: SheetId, id: string, placement?: PivotPlacement): void;
  /** Whether the field list shows while a pivot cell is selected. */
  shown(grid: Grid): boolean;
  /** Show or hide the field list, as Show/Hide Field List does. */
  setShown(grid: Grid, shown: boolean): void;
}

/** Commit `next` for the pivot of `cell` as one undo step; a refusal is shown. */
function commit(grid: Grid, cell: PivotCell, next: PivotDefinition | string): void {
  const message =
    typeof next === "string" ? next : rejectionMessage(grid.setPivot(next, cell.sheet));
  if (message !== null) pivotAlert(grid, message);
}

/** The source field names of the pivot of `cell`, read without scanning its rows for types. */
function source_names(grid: Grid, cell: PivotCell): string[] {
  return storeEngine(grid.store)?.pivotSourceFieldNames(cell.pivot) ?? [];
}

/** The caption of value field `index`: its custom name, or "Sum of Field". */
function value_caption(grid: Grid, cell: PivotCell, index: number): string {
  const value = cell.pivot.values[index];
  if (value === undefined) return "";
  if (value.name !== undefined) return value.name;
  if ("measure" in value) {
    const model = grid.store.getWorkbook().dataModel;
    return model?.measures?.find((measure) => measure.id === value.measure)?.name ?? "";
  }
  return pivotValueCaption(value.aggregation, source_names(grid, cell)[value.field] ?? "");
}

/** Where the field `cell` names sits in the pivot's areas, or null. */
function placement_of(cell: PivotCell): PivotPlacement | null {
  if (cell.value !== null && (cell.area === "value" || cell.area === "valueHeader")) {
    return { area: "values", index: cell.value };
  }
  if (cell.field === null) return null;
  const { axis, field } = cell.field;
  const index = (axis === "rows" ? cell.pivot.rows : cell.pivot.columns).indexOf(field);
  return index < 0 ? null : { area: axis, index };
}

/** The distinct values of source field `field`, as the dropdown lists them. */
function field_values(grid: Grid, pivot: PivotDefinition, field: number): CellScalar[] {
  const engine = storeEngine(grid.store);
  const tables = grid.store.getWorkbook().sheets.flatMap((sheet) => sheet.tables ?? []);
  const span = sourceFieldSpan(pivot.source, field, tables);
  // A stored table's or a calculated column's field has no cells: the engine reads it.
  if (span === null) return engineFieldItems(grid, pivot, field, ITEM_LIMIT) ?? [];
  if (!engine || engine.queryCapability(span.sheet).status !== "complete") return [];
  const rows = { start: span.startRow, end: span.endRow + 1 };
  return engine.distinctEntries(span.sheet, span.col, ITEM_LIMIT, rows).values;
}

/**
 * The items of `cell`'s field in the selected cells of its pivot, its own
 * first, as Keep Only Selected Items and Hide Selected Items read them. A
 * row field's items are read down the clicked cell's column, a column
 * field's along its row, so a large selection costs one line of cells.
 */
function selected_items(grid: Grid, cell: PivotCell, address: CellAddress): CellScalar[] {
  const target = cell.field;
  if (target === null) return [];
  const on_rows = target.axis === "rows";
  const items_of = (other: PivotCell) => (on_rows ? other.rowItems : other.columnItems);
  const items = new Set<CellScalar>();
  const own = items_of(cell).at(-1);
  if (own) items.add(own.value);

  const selection = grid.getSelection();
  const ranges =
    selection?.kind === "range"
      ? [selection.range]
      : selection?.kind === "multi"
        ? selection.ranges
        : [];
  const { anchor, rows, cols } = cell.result;
  for (const range of ranges) {
    if (range.sheet !== cell.sheet) continue;
    const [start, end] = on_rows
      ? [Math.max(range.start.row, anchor.row), Math.min(range.end.row, anchor.row + rows - 1)]
      : [Math.max(range.start.col, anchor.col), Math.min(range.end.col, anchor.col + cols - 1)];
    const crosses = on_rows
      ? address.col >= range.start.col && address.col <= range.end.col
      : address.row >= range.start.row && address.row <= range.end.row;
    if (!crosses) continue;
    for (let at = start; at <= end; at++) {
      const other = pivotCellAt(grid, on_rows ? { ...address, row: at } : { ...address, col: at });
      if (other?.field?.field !== target.field) continue;
      const item = items_of(other).at(-1);
      if (item) items.add(item.value);
    }
  }
  return [...items];
}

/** The Filter ▸ rows of an item label. */
function filter_rows(
  grid: Grid,
  cell: PivotCell,
  address: CellAddress,
  name: string,
): ContextMenuItem[] {
  const { pivot } = cell;
  const field = cell.field?.field;
  if (field === undefined) return [];
  const filtered =
    (pivot.filters ?? []).some((filter) => filter.field === field) ||
    (pivot.labelFilters ?? []).some((filter) => filter.field === field) ||
    (pivot.valueFilters ?? []).some((filter) => filter.field === field);
  const choice = itemChoice(pivot, field);
  return [
    {
      id: "pivotClearFilter",
      label: `Clear Filter From "${name}"`,
      icon: "clearFilter",
      disabled: !filtered,
      onClick: () =>
        commit(grid, cell, {
          ...pivot,
          filters: (pivot.filters ?? []).filter((filter) => filter.field !== field),
          labelFilters: (pivot.labelFilters ?? []).filter((filter) => filter.field !== field),
          valueFilters: (pivot.valueFilters ?? []).filter((filter) => filter.field !== field),
        }),
    },
    {
      id: "pivotKeepSelected",
      label: "Keep Only Selected Items",
      icon: "filter",
      onClick: () => {
        const items = field_values(grid, pivot, field);
        const kept = namedItems(choice, items, selected_items(grid, cell, address));
        commit(grid, cell, withItemChoice(pivot, field, kept));
      },
    },
    {
      id: "pivotHideSelected",
      label: "Hide Selected Items",
      icon: "pivotHideItems",
      onClick: () => {
        const hidden = new Set(selected_items(grid, cell, address));
        const items = field_values(grid, pivot, field);
        const kept = chosenItems(choice, items).filter((value) => !hidden.has(value));
        commit(grid, cell, withTickedItems(pivot, field, items, kept));
      },
    },
  ];
}

/** Sort ▸ of an item label: A to Z for text, Smallest to Largest for numbers, Oldest to Newest for dates. */
function sort_rows(grid: Grid, cell: PivotCell): ContextMenuItem[] {
  const target = cell.field;
  if (target === null) return [];
  const item = (target.axis === "rows" ? cell.rowItems : cell.columnItems).at(-1)?.value;
  const formats = storeEngine(grid.store)?.pivotAxisFormats(cell.pivot);
  const format = (target.axis === "rows" ? formats?.rows : formats?.columns)?.[target.level];
  const [up, down] =
    typeof item !== "number"
      ? ["Sort A to Z", "Sort Z to A"]
      : numberFormatDateKind(format) === "date"
        ? ["Sort Oldest to Newest", "Sort Newest to Oldest"]
        : ["Sort Smallest to Largest", "Sort Largest to Smallest"];
  const sort = (descending: boolean): void =>
    commit(grid, cell, setSortOrder(cell.pivot, target.axis, target.field, descending));
  return [
    { id: "pivotSortAscending", label: up, icon: "sortAsc", onClick: () => sort(false) },
    { id: "pivotSortDescending", label: down, icon: "sortDesc", onClick: () => sort(true) },
    { action: "separator" },
    more_sort_options(grid, cell, target.axis, target.field),
  ];
}

/** Sort ▸ More Sort Options…: the Sort (field) dialog, which the grid loads. */
function more_sort_options(
  grid: Grid,
  cell: PivotCell,
  axis: "rows" | "columns",
  field: number,
  column?: readonly CellScalar[],
): ContextMenuItem {
  return {
    id: "pivotSortMore",
    label: "More Sort Options…",
    icon: "sortCustom",
    onClick: () => pivotDialogsOf(grid)?.fieldSort(cell.sheet, cell.pivot.id, axis, field, column),
  };
}

/**
 * The field a value cell's Sort sorts, as Excel: the innermost row field of
 * its row, by the values in its column; in the grand total row, the
 * innermost column field, by that row. Null in the grand total cell.
 */
function value_sort_target(
  cell: PivotCell,
): { axis: "rows" | "columns"; field: number; column: CellScalar[] } | null {
  const row = cell.rowItems.at(-1);
  if (row !== undefined) {
    return { axis: "rows", field: row.field, column: cell.columnItems.map((item) => item.value) };
  }
  const column = cell.columnItems.at(-1);
  return column === undefined ? null : { axis: "columns", field: column.field, column: [] };
}

/** Sort ▸ of a value cell: its field by this value field, smallest or largest first. */
function value_sort_rows(grid: Grid, cell: PivotCell): ContextMenuItem[] {
  const target = value_sort_target(cell);
  const value = cell.value;
  if (target === null || value === null) return [];
  const sort = (descending: boolean): void =>
    commit(
      grid,
      cell,
      withFieldSort(
        cell.pivot,
        target.axis,
        target.field,
        { order: descending ? "descending" : "ascending", by: value },
        target.column,
      ),
    );
  return [
    {
      id: "pivotSortValueAscending",
      label: "Sort Smallest to Largest",
      icon: "sortAsc",
      onClick: () => sort(false),
    },
    {
      id: "pivotSortValueDescending",
      label: "Sort Largest to Smallest",
      icon: "sortDesc",
      onClick: () => sort(true),
    },
    { action: "separator" },
    more_sort_options(grid, cell, target.axis, target.field, target.column),
  ];
}

/** Excel's refusal of a Group or Ungroup where the selection has no item to group. */
const CANNOT_GROUP = "Cannot group that selection.";

/**
 * Group… on an item label, as Excel: a date or number field opens the
 * Grouping dialog; on text, the selected items become a group at once.
 */
function group_item(grid: Grid, cell: PivotCell, address: CellAddress, names: string[]): void {
  const target = cell.field;
  if (target === null) return;
  const item = (target.axis === "rows" ? cell.rowItems : cell.columnItems).at(-1)?.value;
  const group = groupOf(cell.pivot, target.field);
  if (typeof item === "number" || (group !== undefined && !("items" in group))) {
    pivotDialogsOf(grid)?.grouping(cell.sheet, cell.pivot.id, target.field);
    return;
  }
  const items = selected_items(grid, cell, address);
  commit(grid, cell, withGroupSelection(cell.pivot, target.field, items, names));
}

/** The item label at `address`, on a grid that may change its pivot; null elsewhere. */
function item_label_at(grid: Grid, address: CellAddress): PivotCell | null {
  const cell = pivotCellAt(grid, address);
  if (cell === null || grid.getCommandState("clearFormat").disabled) return null;
  return cell.field !== null && (cell.area === "rowLabel" || cell.area === "columnLabel")
    ? cell
    : null;
}

/** Analyze › Group Selection on the item label at `address`, as the PivotTable menu's Group…. */
export function groupPivotSelectionAt(grid: Grid, address: CellAddress): void {
  const cell = item_label_at(grid, address);
  if (cell === null) {
    if (pivotCellAt(grid, address) !== null) pivotAlert(grid, CANNOT_GROUP);
    return;
  }
  group_item(grid, cell, address, source_names(grid, cell));
}

/** Analyze › Ungroup on the item label or field caption at `address`, as the PivotTable menu's Ungroup…. */
export function ungroupPivotAt(grid: Grid, address: CellAddress): void {
  const cell = pivotCellAt(grid, address);
  if (cell === null || cell.field === null || grid.getCommandState("clearFormat").disabled) return;
  const { field, axis } = cell.field;
  if (!canUngroup(cell.pivot, field)) return;
  const item = (axis === "rows" ? cell.rowItems : cell.columnItems).at(-1)?.value;
  commit(grid, cell, withoutGroup(cell.pivot, field, item));
}

/** Move ▸ of a row or column field: within its area, then to the other axis. */
function move_rows(
  grid: Grid,
  cell: PivotCell,
  placement: PivotPlacement,
  name: string,
): ContextMenuItem[] {
  const { pivot } = cell;
  const { area, index } = placement;
  if (area !== "rows" && area !== "columns") return [];
  const fields = area === "rows" ? pivot.rows : pivot.columns;
  const field = fields[index];
  if (field === undefined) return [];
  const facts = { type: undefined };
  const last = fields.length - 1;
  const move = (to: number) => () =>
    commit(grid, cell, placeField(pivot, field, area, facts, placement, to));
  const other = area === "rows" ? "columns" : "rows";
  return [
    {
      id: "pivotMoveFirst",
      label: `Move "${name}" to Beginning`,
      disabled: index === 0,
      onClick: move(0),
    },
    {
      id: "pivotMoveUp",
      label: `Move "${name}" Up`,
      disabled: index === 0,
      onClick: move(index - 1),
    },
    {
      id: "pivotMoveDown",
      label: `Move "${name}" Down`,
      disabled: index === last,
      onClick: move(index + 1),
    },
    {
      id: "pivotMoveLast",
      label: `Move "${name}" to End`,
      disabled: index === last,
      onClick: move(last),
    },
    { action: "separator" },
    {
      id: "pivotMoveAxis",
      label: `Move "${name}" to ${other === "rows" ? "Rows" : "Columns"}`,
      onClick: () => commit(grid, cell, placeField(pivot, field, other, facts, placement)),
    },
  ];
}

/**
 * Excel's PivotTable menu for the pivot cell at `address`, or null outside
 * every computed pivot. It replaces the cell menu, so Insert, Delete and
 * Clear Contents, which a pivot's output refuses, are not offered. A
 * read-only grid offers only Copy.
 */
export function pivotMenuItems(
  grid: Grid,
  address: CellAddress,
  hooks: PivotFieldListHooks,
): ContextMenuItem[] | null {
  const cell = pivotCellAt(grid, address);
  if (cell === null) return null;
  if (grid.getCommandState("clearFormat").disabled) return [{ action: "copy" }];

  const { pivot } = cell;
  const placement = placement_of(cell);
  const names = source_names(grid, cell);
  const is_value = cell.area === "value" || cell.area === "valueHeader";
  const value_index = is_value ? cell.value : null;
  const value = value_index === null ? undefined : pivot.values[value_index];
  const caption =
    value_index !== null
      ? value_caption(grid, cell, value_index)
      : cell.field === null
        ? ""
        : pivotFieldName(pivot, names, cell.field.field);
  const is_item = cell.field !== null && (cell.area === "rowLabel" || cell.area === "columnLabel");
  const item_field = is_item ? cell.field : null;
  const item_group = item_field === null ? undefined : groupOf(pivot, item_field.field);
  const own_item =
    item_field === null
      ? undefined
      : (item_field.axis === "rows" ? cell.rowItems : cell.columnItems).at(-1)?.value;
  const settings = (): void => hooks.open(grid, cell.sheet, pivot.id, placement ?? undefined);
  const outer =
    cell.field !== null &&
    cell.field.level < (cell.field.axis === "rows" ? pivot.rows : pivot.columns).length - 1;
  // One subtotal flag covers every field, so Subtotal "Field" is offered when
  // this is the only field that has subtotals.
  const only_outer =
    outer && Math.max(0, pivot.rows.length - 1) + Math.max(0, pivot.columns.length - 1) === 1;

  const items: ContextMenuItem[] = [
    { action: "copy" },
    { action: "formatCells" },
    {
      id: "pivotNumberFormat",
      label: "Number Format…",
      icon: "pivotNumberFormat",
      visible: value_index !== null,
      onClick: settings,
    },
    {
      id: "pivotRefresh",
      label: "Refresh",
      icon: "refreshAll",
      onClick: () => refresh_pivot(grid, cell),
    },
    { action: "separator" },
  ];
  if (is_item) {
    items.push(
      { id: "pivotSort", label: "Sort", icon: "sortAsc", items: sort_rows(grid, cell) },
      {
        id: "pivotFilter",
        label: "Filter",
        icon: "filter",
        items: filter_rows(grid, cell, address, caption),
      },
      {
        id: "pivotExpandCollapse",
        label: "Expand/Collapse",
        icon: "pivotExpand",
        items: expandCollapseRows(
          cell,
          (field) => pivotFieldName(pivot, names, field),
          (next) => commit(grid, cell, next),
          showDetailFields(cell, names).length > 0
            ? () => void show_detail(grid, cell, address)
            : undefined,
        ),
      },
      {
        id: "pivotSubtotal",
        label: `Subtotal "${caption}"`,
        checked: pivot.subtotals !== false,
        visible: only_outer,
        onClick: () => commit(grid, cell, { ...pivot, subtotals: pivot.subtotals === false }),
      },
      { action: "separator" },
      {
        id: "pivotGroup",
        label: "Group…",
        icon: "groupRows",
        // A Group Selection's grouped field is grouped no further here.
        visible: item_group === undefined || !("items" in item_group),
        onClick: () => group_item(grid, cell, address, names),
      },
      {
        id: "pivotUngroup",
        label: "Ungroup…",
        icon: "ungroupRows",
        visible: item_field !== null && canUngroup(pivot, item_field.field),
        onClick: () => {
          if (item_field !== null) {
            commit(grid, cell, withoutGroup(pivot, item_field.field, own_item));
          }
        },
      },
      { action: "separator" },
    );
  }
  if (cell.area === "value") {
    items.push(
      { id: "pivotSort", label: "Sort", icon: "sortAsc", items: value_sort_rows(grid, cell) },
      { action: "separator" },
    );
  }
  if (placement !== null && placement.area !== "values") {
    items.push({
      id: "pivotMove",
      label: "Move",
      icon: "pivotMoveField",
      items: move_rows(grid, cell, placement, caption),
    });
  }
  if (placement !== null) {
    items.push({
      id: "pivotRemoveField",
      label: `Remove "${caption}"`,
      icon: "pivotRemoveField",
      onClick: () => commit(grid, cell, removeField(pivot, placement)),
    });
  }
  if (value !== undefined && value_index !== null && "aggregation" in value) {
    items.push(
      { action: "separator" },
      {
        id: "pivotSummarize",
        label: "Summarize Values By",
        icon: "autoSum",
        items: [
          ...SUMMARIZE_BY.map((aggregation): ContextMenuItem => ({
            id: `pivotSummarize${aggregation}`,
            label: AGGREGATION_LABELS.find(([key]) => key === aggregation)?.[1] ?? aggregation,
            checked: value.aggregation === aggregation,
            onClick: () => commit(grid, cell, setAggregation(pivot, value_index, aggregation)),
          })),
          { action: "separator" },
          {
            id: "pivotSummarizeMore",
            label: "More Options…",
            icon: "pivotFieldSettings",
            onClick: settings,
          },
        ],
      },
    );
  }
  items.push({ action: "separator" });
  if (cell.area === "value") {
    items.push({
      id: "pivotShowDetails",
      label: "Show Details",
      icon: "pivotShowDetails",
      disabled: cell.value === null || pivot.enableShowDetails === false,
      onClick: () => showPivotDetails(grid, address),
    });
  }
  if (placement !== null) {
    items.push({
      id: "pivotFieldSettings",
      label: placement.area === "values" ? "Value Field Settings…" : "Field Settings…",
      icon: "pivotFieldSettings",
      onClick: settings,
    });
  }
  const shown = hooks.shown(grid);
  items.push(
    { action: "separator" },
    {
      id: "pivotFieldList",
      label: shown ? "Hide Field List" : "Show Field List",
      icon: "pivotTable",
      onClick: () => hooks.setShown(grid, !shown),
    },
  );
  return items;
}

/**
 * Refresh: the pivot recomputes as its source changes, so it is current; a
 * pivot that still shows the output a file saved drops it and shows the
 * engine's own.
 */
function refresh_pivot(grid: Grid, cell: PivotCell): void {
  if (cell.pivot.savedOutput === undefined) return;
  commit(grid, cell, { ...cell.pivot });
}

/**
 * A double-click on a pivot cell, as Excel: Show Details on a value, Field
 * Settings or Value Field Settings on a field's or a value's caption, and
 * expand or collapse on the label of an outer field's item. Other labels
 * keep the selection. Never the cell editor: the output is read-only.
 */
export function pivotDoubleClick(
  grid: Grid,
  address: CellAddress,
  hooks: PivotFieldListHooks,
): void {
  const cell = pivotCellAt(grid, address);
  if (cell === null || grid.getCommandState("clearFormat").disabled) return;
  if (cell.area === "value") {
    showPivotDetails(grid, address);
    return;
  }
  if (cell.area === "rowLabel" || cell.area === "columnLabel") {
    const next = togglePivotItem(cell);
    if (next !== null) commit(grid, cell, next);
    // An item of the innermost field asks which field to show under it.
    else void show_detail(grid, cell, address);
    return;
  }
  const placement = placement_of(cell);
  const header =
    cell.area === "valueHeader" || cell.area === "rowHeader" || cell.area === "columnHeader";
  if (header && placement !== null) hooks.open(grid, cell.sheet, cell.pivot.id, placement);
}

/**
 * Excel's Show Detail on an item of the innermost field of `cell`'s axis:
 * its dialog asks for a field among those on neither axis, which becomes
 * the axis's innermost field, shown under this item only. Nothing for a
 * pivot without values or without a field to add.
 */
async function show_detail(grid: Grid, cell: PivotCell, address: CellAddress): Promise<void> {
  const fields = showDetailFields(cell, source_names(grid, cell));
  if (fields.length === 0) return;
  const chosen = await pivotDialogsOf(grid)?.showDetail(fields);
  if (chosen === null || chosen === undefined) return;
  // The pivot may have changed while the dialog was open.
  const now = pivotCellAt(grid, address);
  const next = now === null ? null : withShowDetail(now, chosen);
  if (now !== null && next !== null) commit(grid, now, next);
}

/**
 * A press on the +/- button of the item label at `address`: the item
 * expands or collapses, as Excel's button does.
 */
export function togglePivotItemAt(grid: Grid, address: CellAddress): void {
  const cell = pivotCellAt(grid, address);
  if (cell === null || grid.getCommandState("clearFormat").disabled) return;
  const next = togglePivotItem(cell);
  if (next !== null) commit(grid, cell, next);
}

/** `pivot` with the custom name of item `item` of field `field` set, or removed for "". */
function set_item_name(
  pivot: PivotDefinition,
  field: number,
  item: CellScalar,
  name: string,
): PivotDefinition {
  const others = (pivot.itemNames ?? []).filter(
    (entry) => entry.field !== field || !isSamePivotItem(entry.item, item),
  );
  const item_names = name === "" ? others : [...others, { field, item, name }];
  const next: PivotDefinition = { ...pivot, itemNames: item_names };
  if (item_names.length === 0) delete next.itemNames;
  return next;
}

/** `pivot` with the custom name of axis field `field` set, or removed for "". */
function set_field_name(pivot: PivotDefinition, field: number, name: string): PivotDefinition {
  const own = pivot.fields?.find((entry) => entry.field === field);
  const rest = (pivot.fields ?? []).filter((entry) => entry.field !== field);
  const { name: _old, ...kept } = own ?? { field };
  const entry = name === "" ? kept : { ...kept, name };
  const fields = Object.keys(entry).length > 1 ? [...rest, entry] : rest;
  const next: PivotDefinition = { ...pivot, fields };
  if (fields.length === 0) delete next.fields;
  return next;
}

/**
 * Typing over a pivot cell, as Excel renames in place: a value field's
 * caption takes the text as its custom name, unless a source field has that
 * name; an item's label as the item's name, and empty text gives the item
 * its value back, but the name of another item of the field moves that item
 * there (a manual order, see pivot-item-order.ts); an outline or tabular field caption as
 * the field's name; a compact "Row Labels" or "Column Labels" as that
 * caption. Values and totals cannot change.
 * https://support.microsoft.com/en-us/excel/rename-a-field-or-item-in-a-pivottable-or-pivotchart
 */
export function editPivotCell(grid: Grid, address: CellAddress, text: string): void {
  const cell = pivotCellAt(grid, address);
  const name = text.trim();
  const next = cell === null ? null : renamed(grid, cell, address, name);
  if (cell === null || next === null) {
    pivotAlert(grid, PIVOT_CANNOT_CHANGE);
    return;
  }
  if (typeof next === "string") {
    pivotAlert(grid, next);
    return;
  }
  commit(grid, cell, next);
}

/** The pivot after renaming what `cell` shows to `name`, an alert to show, or null when it cannot. */
function renamed(
  grid: Grid,
  cell: PivotCell,
  address: CellAddress,
  name: string,
): PivotDefinition | string | null {
  const { pivot, field } = cell;
  const taken = (names: readonly string[]) =>
    names.some((other) => other.toLowerCase() === name.toLowerCase());
  if (cell.area === "valueHeader" && cell.value !== null) {
    if (name === "") return null;
    return taken(source_names(grid, cell)) ? NAME_EXISTS : setValueName(pivot, cell.value, name);
  }
  if ((cell.area === "rowLabel" || cell.area === "columnLabel") && field !== null) {
    const item = (field.axis === "rows" ? cell.rowItems : cell.columnItems).at(-1);
    if (item === undefined) return null;
    // Another item's name moves that item here; other text names this one.
    const moved =
      name === ""
        ? null
        : movedPivotItem(grid, cell, address, name, field_values(grid, pivot, field.field));
    return moved ?? set_item_name(pivot, field.field, item.value, name);
  }
  if (cell.area === "rowHeader" || cell.area === "columnHeader") {
    if (field !== null) {
      if (name !== "" && taken(source_names(grid, cell).filter((_, at) => at !== field.field))) {
        return NAME_EXISTS;
      }
      return set_field_name(pivot, field.field, name);
    }
    const key = cell.area === "rowHeader" ? "rowHeaderCaption" : "columnHeaderCaption";
    const next: PivotDefinition = { ...pivot, [key]: name };
    if (name === "") delete next[key];
    return next;
  }
  return null;
}

/** An item as GETPIVOTDATA takes it: text in quotes, a date as DATE(), a number, TRUE or FALSE. */
function item_argument(value: CellScalar, format: string | undefined): string {
  if (typeof value === "number") {
    if (numberFormatDateKind(format) !== "date") return String(value);
    const date = serialToDate(value);
    return `DATE(${date.getUTCFullYear()},${date.getUTCMonth() + 1},${date.getUTCDate()})`;
  }
  if (typeof value === "boolean") return value ? "TRUE" : "FALSE";
  return `"${(value ?? "").replaceAll('"', '""')}"`;
}

/** A sheet name as a reference writes it: quoted unless plain. */
function sheet_prefix(name: string): string {
  return /^[A-Za-z_][A-Za-z0-9_.]*$/.test(name) ? `${name}!` : `'${name.replaceAll("'", "''")}'!`;
}

/**
 * Generate GetPivotData: the `GETPIVOTDATA(...)` call that a formula gets
 * when it points at the pivot value at `address`, as Excel writes it: the
 * value field (its source field's name, its caption when another value
 * field summarizes the same field, or its custom name), the pivot's
 * top-left cell as an absolute reference, then each row and column field
 * and item of the value. Null for any other cell, where the formula gets
 * the plain reference. `from` is the sheet of the formula's cell.
 * https://support.microsoft.com/en-us/excel/getpivotdata-function
 */
export function pivotDataFormula(grid: Grid, address: CellAddress, from: SheetId): string | null {
  const cell = pivotCellAt(grid, address);
  if (cell === null || cell.area !== "value" || cell.value === null) return null;
  const value = cell.pivot.values[cell.value];
  if (value === undefined) return null;

  // The source field's name names the value unless another value field
  // summarizes the same field; then the caption tells them apart.
  const names = source_names(grid, cell);
  const field = "field" in value ? value.field : undefined;
  const shared =
    field !== undefined &&
    cell.pivot.values.filter((other) => "field" in other && other.field === field).length > 1;
  const data_field =
    value.name ??
    (field === undefined || shared ? value_caption(grid, cell, cell.value) : (names[field] ?? ""));
  const sheet = grid.store.getWorkbook().sheets.find((candidate) => candidate.id === cell.sheet);
  const { anchor } = cell.result;
  const corner = cellA1(anchor.row, anchor.col).replace(/^([A-Z]+)(\d+)$/, "$$$1$$$2");
  const table = `${sheet && cell.sheet !== from ? sheet_prefix(sheet.name) : ""}${corner}`;

  const formats = storeEngine(grid.store)?.pivotAxisFormats(cell.pivot);
  const pairs = [
    ...cell.rowItems.map((item, level) => ({ ...item, format: formats?.rows[level] })),
    ...cell.columnItems.map((item, level) => ({ ...item, format: formats?.columns[level] })),
  ].map(
    (item) =>
      `,${item_argument(names[item.field] ?? "", undefined)},${item_argument(item.value, item.format)}`,
  );
  return `GETPIVOTDATA(${item_argument(data_field ?? "", undefined)},${table}${pairs.join("")})`;
}
