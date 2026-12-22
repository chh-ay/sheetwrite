// A PivotTable field's header dropdown, loaded on first use with the
// AutoFilter dropdown and opened in its menu: Excel's Select field, sort,
// Label (or Date) Filters, Value Filters and item list. Each choice changes
// the pivot's definition, as the field list does, in one transaction that
// one undo reverts.

import { type AutoFilterHost, filterColumnKind, filterMenuOf } from "./autofilter-actions.js";
import type { AutoFilterMenuRequest } from "./autofilter-menu.js";
import { parseCellInput } from "./cell-input.js";
import { findMeasure } from "./data-model.js";
import { findPivot } from "./find-pivot.js";
import { formatNumber } from "./number-format.js";
import { pivotValueCaptions } from "./panels/chart-model.js";
import { engineFieldItems } from "./panels/pivot-items.js";
import { setSortOrder } from "./panels/pivot-model.js";
import type { PivotFieldButton } from "./pivot-buttons.js";
import { sourceDataRange } from "./pivot-source-cells.js";
import { storeEngine } from "./store/engine-registry.js";
import type { CellScalar } from "./types/cell.js";
import type { PivotDefinition } from "./types/pivot.js";

/** Most items a dropdown lists, as Excel's list shows at most 10,000. */
const PIVOT_ITEM_LIMIT = 10_000;

/** Where a dropdown opens, in client coordinates: under `bottom`, from `left`. */
interface DropdownAnchor {
  readonly left: number;
  readonly top: number;
  readonly bottom: number;
}

/**
 * Open the dropdown of `button`, as a click on it or Alt+Down on its cell
 * does, showing field `choice` of the fields it stands for. `at` opens it
 * under a PivotChart's field button instead of the header cell.
 */
export function openPivotDropdown(
  host: AutoFilterHost,
  button: PivotFieldButton,
  choice = 0,
  at?: DropdownAnchor,
): void {
  const request = pivot_request(host, button, choice, at);
  if (request) filterMenuOf(host).open(request);
}

/**
 * The distinct items of source field `field` of `pivot`, with the number
 * format of each one's first cell: the field's column in the source range or
 * table, or a model field's column in its own table.
 */
function field_items(
  host: AutoFilterHost,
  pivot: PivotDefinition,
  field: number,
): { values: CellScalar[]; formats: (string | undefined)[] } {
  const none = { values: [], formats: [] };
  const engine = storeEngine(host.grid.store);
  const tables = host.grid.store.getWorkbook().sheets.flatMap((sheet) => sheet.tables ?? []);
  const model_field = "model" in pivot.source ? pivot.source.model.fields[field] : undefined;
  const range = sourceDataRange(model_field ? { table: model_field.table } : pivot.source, tables);
  const offset = model_field
    ? (tables
        .find((table) => table.id === model_field.table)
        ?.columns.findIndex((column) => column.id === model_field.column) ?? -1)
    : field;
  // A stored table's or a calculated column's field has no cells: the engine reads it.
  if (model_field && (range === null || offset < 0)) {
    const values = engineFieldItems(host.grid, pivot, field, PIVOT_ITEM_LIMIT) ?? [];
    return { values, formats: values.map(() => undefined) };
  }
  if (!engine || range === null || engine.queryCapability(range.sheet).status !== "complete") {
    return none;
  }
  if (offset < 0) return none;
  const rows = { start: range.start.row, end: range.end.row + 1 };
  return engine.distinctEntries(range.sheet, range.start.col + offset, PIVOT_ITEM_LIMIT, rows);
}

/** `pivot` without the item list, date, label or value filter of `field`, as Clear Filter From leaves it. */
function cleared(pivot: PivotDefinition, field: number): PivotDefinition {
  return {
    ...pivot,
    filters: (pivot.filters ?? []).filter((filter) => filter.field !== field),
    labelFilters: (pivot.labelFilters ?? []).filter((filter) => filter.field !== field),
    dateFilters: (pivot.dateFilters ?? []).filter((filter) => filter.field !== field),
    valueFilters: (pivot.valueFilters ?? []).filter((filter) => filter.field !== field),
  };
}

/** What the dropdown of `button` shows and does; `null` when its pivot or cell is gone. */
function pivot_request(
  host: AutoFilterHost,
  button: PivotFieldButton,
  choice: number,
  at: DropdownAnchor | undefined,
): AutoFilterMenuRequest | null {
  const { grid } = host;
  // A chart's field button can belong to a pivot on another sheet.
  const owner = findPivot(grid.store.getWorkbook().sheets, button.pivot);
  const field = button.fields[choice];
  const anchor = at ?? host.anchor(button.row, button.col);
  if (!owner || field === undefined || !anchor) return null;
  const { sheet, pivot } = owner;

  // The source's field names, which every engine reads, as the field list shows them.
  const engine = storeEngine(grid.store);
  const names = engine?.pivotSourceFieldNames(pivot) ?? [];
  const caption = (index: number): string => names[index] ?? `Column${index + 1}`;
  const { values, formats } = field_items(host, pivot, field);
  // An item shows as its pivot label does: in its first cell's format, else
  // its field's source format (pivot-labels.ts), so a date field lists dates.
  const axis_formats = engine?.pivotAxisFormats(pivot);
  const axis = button.axis === "columns" ? pivot.columns : pivot.rows;
  const field_format = (button.axis === "columns" ? axis_formats?.columns : axis_formats?.rows)?.[
    axis.indexOf(field)
  ];
  const item_formats = formats.map((code) => code ?? field_format);
  const kind = filterColumnKind(undefined, values, item_formats);
  const format_of = new Map<CellScalar, string | undefined>();
  for (const [index, value] of values.entries()) format_of.set(value, item_formats[index]);
  const format = (value: CellScalar): string => {
    if (typeof value === "number") return formatNumber(value, format_of.get(value) ?? field_format);
    if (typeof value === "boolean") return value ? "TRUE" : "FALSE";
    return value ?? "";
  };
  const keep = pivot.filters?.find((filter) => filter.field === field);
  const named = keep ? new Set(keep.values) : null;

  // Every choice is one setPivot: one transaction, one undo, synced.
  const change = (next: PivotDefinition): void => {
    const result = grid.setPivot(next, sheet.id);
    if (result.status === "rejected") host.alert("PivotTable", result.issues[0]?.message ?? "");
  };
  const others = cleared(pivot, field);
  if (button.axis === "filters") {
    // A report filter keeps its field in the Filters area: its list always
    // stays, and it has no sort, label or value filters, as Excel's.
    return {
      anchor,
      header: caption(field),
      kind,
      values,
      kept: named ? values.filter((value) => named.has(value)) : null,
      filter: undefined,
      format,
      isDate: () => kind === "date",
      parse: (text) => text,
      canSort: false,
      sort: () => {},
      apply: (filter) =>
        change({
          ...others,
          filters: [
            ...(others.filters ?? []),
            { field, values: filter?.kind === "values" ? [...filter.values] : values.slice() },
          ],
        }),
      closed: () => host.host.focus({ preventScroll: true }),
    };
  }
  const label_filter = pivot.labelFilters?.find((filter) => filter.field === field);
  const value_filter = pivot.valueFilters?.find((filter) => filter.field === field);
  return {
    anchor,
    header: caption(field),
    kind,
    values,
    kept: named ? values.filter((value) => named.has(value)) : null,
    filter: undefined,
    format,
    isDate: () => kind === "date",
    parse: (text) => {
      const value = parseCellInput(text, kind === "date" ? "date" : "number");
      return value.kind === "literal" && typeof value.value === "number" ? value.value : text;
    },
    // A read-only grid sorts nothing, as its Sort commands are off.
    canSort: !grid.getCommandState("sortAsc").disabled,
    sort: (ascending) =>
      change(
        setSortOrder(pivot, button.axis === "columns" ? "columns" : "rows", field, !ascending),
      ),
    // As Excel allows one filter per field, a list of items replaces a label
    // or value filter; a list that keeps everything drops only the list.
    apply: (filter) =>
      change(
        filter?.kind === "values"
          ? {
              ...others,
              filters: [...(others.filters ?? []), { field, values: [...filter.values] }],
            }
          : { ...pivot, filters: others.filters ?? [] },
      ),
    pivot: {
      fields: button.fields.map(caption),
      field: choice,
      selectField: (index) => openPivotDropdown(host, button, index, at),
      source: field,
      valueFields: pivotValueCaptions(
        pivot.values,
        caption,
        (id) => findMeasure(grid.store.getWorkbook().dataModel, id)?.name,
      ),
      labelFilter: label_filter,
      valueFilter: value_filter,
      filtered: keep !== undefined || label_filter !== undefined || value_filter !== undefined,
      clear: () => change(others),
      applyLabel: (filter) =>
        change({ ...others, labelFilters: [...(others.labelFilters ?? []), filter] }),
      applyValue: (filter) =>
        change({ ...others, valueFilters: [...(others.valueFilters ?? []), filter] }),
    },
    closed: () => host.host.focus({ preventScroll: true }),
  };
}
