// The PivotTable Fields panel, laid out as Excel's: a searchable list of the
// source fields, each with a checkbox, above the Filters, Columns, Rows and
// Values areas, two by two (stacked on a phone). Ticking a field adds it where
// Excel does. Fields and area entries also move by drag and drop and, on touch
// screens and from the keyboard, through the ▾ menu each one has. Each change
// is ONE `grid.setPivot`, so it is one undo step and the output updates at once.

import { scanColumnValues } from "../data-window-reads.js";
import { dropdown, type Dropdown } from "../dropdown.js";
import { isEngineFamilyLoaded } from "../engine.js";
import { pivotFieldIsDate } from "../pivot-labels.js";
import { Scope } from "../scope.js";
import { storeEngine } from "../store/engine-registry.js";
import { patchSheetId } from "../store/ranges.js";
import type { CellScalar } from "../types/cell.js";
import type { SheetId } from "../types/coordinates.js";
import type { TableColumnRef } from "../types/data-model.js";
import type { DocumentOp } from "../types/document.js";
import type { Grid, GridPanel } from "../types/grid.js";
import type {
  PivotDefinition,
  PivotFieldType,
  PivotSource,
  PivotSourceField,
} from "../types/pivot.js";
import type { WorkbookTable } from "../types/table.js";
import {
  panelButton,
  panelCheckbox,
  panelControl,
  panelField,
  panelSection,
  panelStatus,
  panelSubmit,
  panelTextInput,
  rebuildPanel,
  rejectionMessage,
} from "./panel-dom.js";
import { menuButton, type PanelMenuItem } from "./panel-menu.js";
import {
  AGGREGATION_LABELS,
  AREA_MENU_NAMES,
  areaFields,
  baseTable,
  compareScalars,
  defaultArea,
  isDescending,
  MAX_FILTER_VALUES,
  PIVOT_AREAS,
  placeField,
  relatedTables,
  removeField,
  removeFieldEverywhere,
  scalarLabel,
  setAggregation,
  setFilterValues,
  setNumberFormat,
  setSortOrder,
  setValueName,
  sourceFieldSpan,
  VALUE_NUMBER_FORMATS,
  valuesType,
  withMeasureValue,
  withModelField,
  type FieldFacts,
  type PivotArea,
  type PivotFieldKind,
  type PivotPlacement,
} from "./pivot-model.js";

/** The badge of a measure in the field list, as Excel marks measures with fx. */
const MEASURE_BADGE = "fx";

const SORT_OPTIONS: readonly (readonly [string, string])[] = [
  ["ascending", "Ascending"],
  ["descending", "Descending"],
];

const FIELDS_UNAVAILABLE = "PivotTable fields can't be edited in this app.";
/** Shown until the engine's pivot family loads; its arrival refreshes the panel. */
const FIELDS_LOADING = "Loading the PivotTable fields…";
const MISSING_PIVOT = "This PivotTable no longer exists.";
const TOO_MANY_VALUES = `This field has more than ${MAX_FILTER_VALUES.toLocaleString("en-US")} values, so it cannot be a filter.`;
const EMPTY_AREA = "Drag fields here";
/** A touch screen does not drag here; fields arrive through the ▾ menus. */
const EMPTY_AREA_TOUCH = "No fields";

/** What a drag carries: a source field, or an entry that leaves its place. */
interface DragState {
  readonly field: number;
  readonly from: PivotPlacement | null;
}

/** The field list for the pivot `id` on `sheet`; `grid.openPanel` shows it. */
export function pivotPanel(grid: Grid, sheet: SheetId, id: string, focus = true): GridPanel {
  return {
    title: "PivotTable Fields",
    focus,
    render: (body) => render_pivot_panel(body, grid, sheet, id),
  };
}

function area_label(area: PivotArea): string {
  return PIVOT_AREAS.find(([candidate]) => candidate === area)?.[1] ?? area;
}

function render_pivot_panel(body: HTMLElement, grid: Grid, sheet: SheetId, id: string): () => void {
  const read = (): PivotDefinition | null =>
    grid.getPivots(sheet).find((pivot) => pivot.id === id) ?? null;
  const workbook_tables = (): WorkbookTable[] =>
    grid.store.getWorkbook().sheets.flatMap((candidate) => candidate.tables ?? []);
  // The panel's lifetime: its grid listener and the document listener of an open menu.
  const lifetime = new Scope();
  // Announces each change, so a screen reader hears what a tick or a menu did.
  // It is the same element across rebuilds, so the text set after one is read.
  const status = panelStatus();
  status.classList.add("sheetwrite-pivot-status");

  let drag: DragState | null = null;
  let message: string | null = null;
  /** The area entry whose settings form is open. */
  let settings: PivotPlacement | null = null;
  /** The field search; it outlives rebuilds, as the typed text does. */
  let query = "";
  /** Definition, data model and message the panel was built from, as JSON. */
  let rendered_structure = "";
  let rendered_fields: readonly PivotSourceField[] = [];
  /** Sheets the pivot reads cells from, as of the last definition read; empty without a pivot. */
  let source_sheets: ReadonlySet<SheetId> = new Set();
  /**
   * Whether the source sheets hold literal cells only, so that only writes to
   * them change the fields. Undefined until checked; a write to one clears it.
   */
  let sources_are_literal: boolean | undefined;

  const focus_on = (focus_key: string): void => {
    body.querySelector<HTMLElement>(`[data-focus-key="${focus_key}"]`)?.focus();
  };

  /**
   * Distinct values of one source field, at most one more than a filter may
   * keep, so an overflow is visible without reading every row twice.
   */
  const distinct_values = (pivot: PivotDefinition, field: number): CellScalar[] => {
    const span = sourceFieldSpan(pivot.source, field, workbook_tables());
    if (span === null) return [];

    // Related fields can be blank because a fact key has no matching row.
    const is_model_field =
      "model" in pivot.source && pivot.source.model.fields[field] !== undefined;
    const seen = new Set<CellScalar>(is_model_field ? [null] : []);
    const keep = (value: CellScalar): boolean => {
      seen.add(value);
      return seen.size <= MAX_FILTER_VALUES;
    };

    // The engine scans the source rows in one call; a custom store, or a
    // paged sheet that is not fully loaded, is read through data windows.
    const engine = storeEngine(grid.store);
    if (engine && engine.queryCapability(span.sheet).status === "complete") {
      const rows = { start: span.startRow, end: span.endRow + 1 };
      // The engine keeps 0 and -0 apart and the Set merges them, so one more
      // value still shows an overflow.
      const limit = MAX_FILTER_VALUES + 2;
      for (const value of engine.distinctValues(span.sheet, span.col, limit, rows)) {
        if (!keep(value)) break;
      }
    } else {
      scanColumnValues(grid.store, span, keep);
    }

    return [...seen].sort(compareScalars);
  };

  /** The kind of a source field: a number field can hold dates (see {@link pivotFieldIsDate}). */
  const field_kind = (
    pivot: PivotDefinition,
    field: number,
    type: PivotFieldType,
  ): PivotFieldKind => {
    if (type !== "number") return type;
    const sheets = grid.store.getWorkbook().sheets;
    const own_format = (owner: SheetId, row: number, col: number): string | undefined =>
      grid.store.getCell({ sheet: owner, row, col }).style.numberFormat;
    return pivotFieldIsDate(pivot, field, sheets, own_format) ? "date" : type;
  };

  /**
   * Commit one edit, then rebuild with focus on `focus_key` when given, and
   * announce `announcement` once the grid accepted the edit.
   */
  const commit = (next: PivotDefinition, focus_key?: string, announcement = ""): void => {
    message = rejectionMessage(grid.setPivot(next, sheet));
    settings = null;
    refresh(true);
    if (focus_key !== undefined) focus_on(focus_key);
    status.textContent = message === null ? announcement : "";
  };

  /**
   * `pivot` with `field` placed in `to`, or null when nothing changes. A new
   * filter that would keep more values than the limit is refused with a message.
   */
  const place = (
    pivot: PivotDefinition,
    fields: readonly PivotSourceField[],
    field: number,
    to: PivotArea,
    from: PivotPlacement | null,
    at?: number,
  ): PivotDefinition | null => {
    // Only a new filter reads the source; a moved filter keeps its keep-list.
    const values =
      to === "filters" && from?.area !== "filters" ? distinct_values(pivot, field) : [];
    if (values.length > MAX_FILTER_VALUES) {
      message = TOO_MANY_VALUES;
      refresh(true);
      return null;
    }
    const type = fields.find((candidate) => candidate.index === field)?.type;
    // Only a new value field reads the kind, for its default aggregation.
    const kind =
      to === "values" && from === null && type !== undefined
        ? field_kind(pivot, field, type)
        : type;
    const next = placeField(
      pivot,
      field,
      to,
      { type: kind, distinctValues: () => values },
      from,
      at,
    );
    return next === pivot ? null : next;
  };

  /** The focus key of the menu of the entry `field` became in `to`. */
  const placed_key = (next: PivotDefinition, to: PivotArea, field: number, at?: number): string => {
    const index =
      to === "values" ? (at ?? next.values.length - 1) : areaFields(next, to).lastIndexOf(field);
    return `${to}-${index}-menu`;
  };

  /**
   * Add `column` of a related table to `to`, or where Excel puts a ticked
   * field of its kind when `to` is null. A table source becomes a model
   * source in the same change, so it stays one undo step.
   */
  const add_related = (
    pivot: PivotDefinition,
    column: TableColumnRef,
    name: string,
    to: PivotArea | null,
    focus_key?: string,
  ): void => {
    const added = withModelField(pivot, workbook_tables(), column);
    if (added === null) return;
    const values = distinct_values(added.pivot, added.field);
    const kind = field_kind(added.pivot, added.field, valuesType(values));
    const area = to ?? defaultArea(kind);
    if (area === "filters" && values.length > MAX_FILTER_VALUES) {
      message = TOO_MANY_VALUES;
      refresh(true);
      return;
    }
    const facts = { type: kind, distinctValues: () => values };
    const next = placeField(added.pivot, added.field, area, facts, null);
    commit(
      next,
      focus_key ?? placed_key(next, area, added.field),
      `${name} added to ${area_label(area)}`,
    );
  };

  /**
   * One section per table that holds measures, with each measure ticked
   * while the pivot shows it, as Excel's Field List lists measures under
   * their home table. A measure goes to Values only.
   */
  const append_measures = (target: HTMLElement, pivot: PivotDefinition): void => {
    if (baseTable(pivot.source) === undefined) return;
    const workbook = grid.store.getWorkbook();
    const tables = workbook_tables();
    const shown = new Set(
      pivot.values.flatMap((value) => ("measure" in value ? [value.measure] : [])),
    );
    for (const table of tables) {
      const measures = (workbook.dataModel?.measures ?? []).filter(
        (measure) => measure.table === table.id,
      );
      if (measures.length === 0) continue;
      const section = panelSection(`Measures: ${table.name}`);
      const list = field_list(`${table.name} measures`);
      for (const measure of measures) {
        const add = (focus_key: string): void => {
          const next = withMeasureValue(pivot, tables, measure.id);
          if (next !== null) commit(next, focus_key, `${measure.name} added to Values`);
        };
        const menu = menuButton(
          `${measure.name} measure actions`,
          `measure-${measure.id}-menu`,
          () => [
            {
              label: "Add to Values",
              disabled: shown.has(measure.id),
              run: () => add(`values-${pivot.values.length}-menu`),
            },
          ],
          lifetime.signal,
        );
        const box_key = `measure-${measure.id}-box`;
        const item = field_row(measure.name, shown.has(measure.id), box_key, (checked) => {
          if (checked) {
            add(box_key);
            return;
          }
          const values = pivot.values.filter(
            (value) => !("measure" in value) || value.measure !== measure.id,
          );
          commit({ ...pivot, values }, box_key, `${measure.name} removed`);
        });
        const badge = document.createElement("span");
        badge.className = "sheetwrite-panel-badge";
        badge.textContent = MEASURE_BADGE;
        item.append(badge, menu);
        list.appendChild(item);
      }
      section.appendChild(list);
      target.appendChild(section);
    }
  };

  /**
   * One section per table that the pivot's base table reaches through
   * relationships, with the columns the pivot does not read yet.
   */
  const append_related_tables = (target: HTMLElement, pivot: PivotDefinition): void => {
    const base = baseTable(pivot.source);
    if (base === undefined) return;
    const workbook = grid.store.getWorkbook();
    const reads = "model" in pivot.source ? pivot.source.model.fields : [];
    for (const table of relatedTables(
      base,
      workbook_tables(),
      workbook.dataModel?.relationships ?? [],
    )) {
      const section = panelSection(`Related: ${table.name}`);
      const list = field_list(`${table.name} fields`);
      for (const column of table.columns) {
        const ref = { table: table.id, column: column.id };
        if (reads.some((field) => field.table === ref.table && field.column === ref.column))
          continue;
        const label = `${table.name} › ${column.name}`;
        const box_key = `related-${table.id}-${column.id}-box`;
        const item = field_row(column.name, false, box_key, () =>
          add_related(pivot, ref, label, null, box_key),
        );
        item.appendChild(
          menuButton(
            `${label} field actions`,
            `related-${table.id}-${column.id}-menu`,
            () =>
              AREA_MENU_NAMES.map(([area, area_name]) => ({
                label: `Add to ${area_name}`,
                run: () => add_related(pivot, ref, label, area),
              })),
            lifetime.signal,
          ),
        );
        list.appendChild(item);
      }
      if (list.childElementCount === 0) continue;
      section.appendChild(list);
      target.appendChild(section);
    }
  };

  /** Hide the fields whose names do not contain the search, and the sections left empty. */
  const apply_search = (target: HTMLElement): void => {
    const needle = query.trim().toLocaleLowerCase();
    for (const list of target.querySelectorAll<HTMLElement>(".sheetwrite-panel-fields")) {
      let any_shown = false;
      for (const item of list.children) {
        if (!(item instanceof HTMLElement)) continue;
        const name = item.querySelector("label")?.textContent ?? "";
        item.hidden = !name.toLocaleLowerCase().includes(needle);
        any_shown ||= !item.hidden;
      }
      // The source fields have no section of their own; a related table's or
      // measures' section goes when the search leaves it empty.
      const section = list.closest<HTMLElement>(".sheetwrite-panel-section");
      if (section !== null) section.hidden = !any_shown;
    }
  };

  const build = (target: HTMLElement): void => {
    const pivot = read();
    if (pivot === null) {
      target.appendChild(note(MISSING_PIVOT));
      return;
    }
    const fields = grid.getPivotFields(sheet, id);
    if (message !== null) target.appendChild(note(message, true));
    if (fields.length === 0) {
      const loading = storeEngine(grid.store) !== null && !isEngineFamilyLoaded("pivot");
      target.appendChild(note(loading ? FIELDS_LOADING : FIELDS_UNAVAILABLE));
      return;
    }
    const tables = workbook_tables();
    const model = "model" in pivot.source ? pivot.source.model : undefined;
    // A related field names its table, since two tables can share a column name.
    const header = (field: number): string => {
      const name =
        fields.find((candidate) => candidate.index === field)?.header ?? `Field ${field + 1}`;
      const ref = model?.fields[field];
      if (ref === undefined || ref.table === model?.table) return name;
      const table = tables.find((candidate) => candidate.id === ref.table);
      return `${table?.name ?? ref.table} › ${name}`;
    };

    // Source fields, as Excel's "Choose fields to add to report". Dropping an
    // area entry here removes it from its area.
    const field_section = panelSection("Choose fields to add to report");
    const search = panelControl(panelTextInput(query));
    search.type = "search";
    search.classList.add("sheetwrite-pivot-search");
    search.placeholder = "Search";
    search.setAttribute("aria-label", "Search fields");
    search.dataset.focusKey = "search";
    search.addEventListener("input", () => {
      query = search.value;
      apply_search(target);
    });
    const list = field_list("Fields");
    const used = new Set(PIVOT_AREAS.flatMap(([area]) => areaFields(pivot, area)));
    for (const field of fields) {
      const name = header(field.index);
      const placement = first_placement(pivot, field.index);
      const add = (to: PivotArea, focus_key?: string): void => {
        const next = place(pivot, fields, field.index, to, null);
        if (next === null) return;
        commit(
          next,
          focus_key ?? placed_key(next, to, field.index),
          `${name} added to ${area_label(to)}`,
        );
      };
      const box_key = `field-${field.index}-box`;
      const item = field_row(name, used.has(field.index), box_key, (checked) => {
        if (checked) add(defaultArea(field_kind(pivot, field.index, field.type)), box_key);
        else commit(removeFieldEverywhere(pivot, field.index), box_key, `${name} removed`);
      });
      item.appendChild(
        menuButton(
          `${name} field actions`,
          `field-${field.index}-menu`,
          () => [
            ...AREA_MENU_NAMES.map(([area, area_name]) => ({
              label: `Add to ${area_name}`,
              disabled: area !== "values" && areaFields(pivot, area).includes(field.index),
              run: () => add(area),
            })),
            {
              label: "Field Settings…",
              disabled: placement === null,
              run: () => {
                if (placement !== null) open_settings(placement);
              },
            },
          ],
          lifetime.signal,
        ),
      );
      item.draggable = true;
      item.addEventListener("dragstart", (event) => {
        drag = { field: field.index, from: null };
        event.dataTransfer?.setData("text/plain", name);
      });
      item.addEventListener("dragend", () => {
        drag = null;
      });
      list.appendChild(item);
    }
    list.addEventListener("dragover", (event) => {
      if (drag !== null && drag.from !== null) event.preventDefault();
    });
    list.addEventListener("drop", (event) => {
      const source = drag;
      drag = null;
      if (source?.from == null) return;
      event.preventDefault();
      commit(removeField(pivot, source.from), undefined, `${header(source.field)} removed`);
    });
    field_section.appendChild(search);
    // The fields scroll on their own between the search and the areas, so
    // the four areas stay in view, as in Excel's pane.
    const fields_pane = document.createElement("div");
    fields_pane.className = "sheetwrite-pivot-fields-pane";
    fields_pane.appendChild(list);
    append_related_tables(fields_pane, pivot);
    append_measures(fields_pane, pivot);
    target.append(field_section, fields_pane);

    const areas = document.createElement("div");
    areas.className = "sheetwrite-pivot-areas";
    const actions: AreaActions = {
      dragState: () => drag,
      startDrag: (state) => {
        drag = state;
      },
      endDrag: () => {
        const state = drag;
        drag = null;
        return state;
      },
      move: (field, to, from, at, caption) => {
        const next = place(pivot, fields, field, to, from, at);
        if (next !== null) {
          commit(next, placed_key(next, to, field, at), `${caption} moved to ${area_label(to)}`);
        }
      },
      commit,
      distinctValues: (field) => distinct_values(pivot, field),
      settings: () => settings,
      openSettings: open_settings,
      closeSettings: () => {
        const closed = settings;
        settings = null;
        refresh(true);
        if (closed !== null) focus_on(`${closed.area}-${closed.index}-menu`);
      },
      measureName: (measure_id) =>
        grid.store.getWorkbook().dataModel?.measures?.find((measure) => measure.id === measure_id)
          ?.name ?? measure_id,
      signal: lifetime.signal,
    };
    for (const [area, label] of PIVOT_AREAS) {
      areas.appendChild(area_section(area, label, pivot, header, actions));
    }
    target.append(areas, status);
    apply_search(target);
  };

  /** Open the settings form of one area entry, with focus on its first control. */
  const open_settings = (placement: PivotPlacement): void => {
    settings = placement;
    refresh(true);
    focus_on(`${placement.area}-${placement.index}-settings`);
  };

  /** Rebuild when the definition, its fields, the data model or the message changed, or on `force`. */
  const refresh = (force = false): void => {
    const pivot = read();
    const fields = pivot === null ? [] : grid.getPivotFields(sheet, id);
    const structure = JSON.stringify([pivot, grid.store.getWorkbook().dataModel, message]);
    source_sheets = pivot === null ? new Set() : pivot_source_sheets(grid, pivot.source);
    sources_are_literal = undefined;
    if (!force && structure === rendered_structure && same_fields(fields, rendered_fields)) return;
    rendered_structure = structure;
    rendered_fields = fields;
    rebuildPanel(body, build);
  };

  /**
   * After a commit that only wrote cells. The definition, tables and data
   * model are as they were, so only the fields' names and types can change,
   * and only when a written cell or a formula is on a source sheet.
   */
  const refresh_fields = (patches: readonly DocumentOp[]): void => {
    if (source_sheets.size === 0) return;
    const writes_source = patches.some((patch) => {
      const written = patchSheetId(patch);
      return written === null || source_sheets.has(written);
    });
    if (writes_source) {
      sources_are_literal = undefined;
    } else {
      sources_are_literal ??= holds_literals_only(grid, source_sheets, { sheet, id });
      if (sources_are_literal) return;
    }
    const fields = grid.getPivotFields(sheet, id);
    if (same_fields(fields, rendered_fields)) return;
    rendered_fields = fields;
    rebuildPanel(body, build);
  };

  refresh(true);
  lifetime.add(
    grid.on("change", (event) => {
      const { patches } = event.transaction;
      // A commit without patches is a recalculation, such as the arrival of
      // the engine's pivot family, which computes pivots and their fields.
      if (patches.length > 0 && patches.every(writes_cells_only)) refresh_fields(patches);
      else refresh();
    }),
  );
  return () => lifetime.close();
}

/** The first area entry of `field`, in the order Field Settings looks: Rows, Columns, Filters, Values. */
function first_placement(pivot: PivotDefinition, field: number): PivotPlacement | null {
  for (const area of ["rows", "columns", "filters", "values"] as const) {
    const index = areaFields(pivot, area).indexOf(field);
    if (index >= 0) return { area, index };
  }
  return null;
}

/** A list of field rows; the search reads the names of its rows. */
function field_list(label: string): HTMLUListElement {
  const list = document.createElement("ul");
  list.className = "sheetwrite-panel-fields";
  list.setAttribute("aria-label", label);
  return list;
}

/**
 * One row of a field list: a checkbox named by the field, which Space
 * toggles, as in Excel's field list. The caller appends the row's menu.
 */
function field_row(
  name: string,
  checked: boolean,
  focus_key: string,
  toggle: (checked: boolean) => void,
): HTMLLIElement {
  const item = document.createElement("li");
  item.className = "sheetwrite-panel-field-item";
  const { element, box } = panelCheckbox(name, checked, focus_key);
  element.classList.add("sheetwrite-panel-field-name");
  box.addEventListener("change", () => toggle(box.checked));
  item.appendChild(element);
  return item;
}

/**
 * Sheets whose cells `source` reads. A table or model source reads its base
 * table and, through relationships, other tables, so it counts every sheet
 * that holds a table.
 */
function pivot_source_sheets(grid: Grid, source: PivotSource): Set<SheetId> {
  if ("range" in source) return new Set([source.range.sheet]);
  const sheets = grid.store.getWorkbook().sheets;
  return new Set(
    sheets.filter((candidate) => (candidate.tables?.length ?? 0) > 0).map(({ id }) => id),
  );
}

/**
 * Whether `sheets` hold literal cells only: fully loaded, with no formula,
 * reference or other pivot's output. Their values then change only through
 * writes to them. `own` is the panel's pivot, whose output follows its source.
 */
function holds_literals_only(
  grid: Grid,
  sheets: ReadonlySet<SheetId>,
  own: { readonly sheet: SheetId; readonly id: string },
): boolean {
  const engine = storeEngine(grid.store);
  if (!engine) return false;
  for (const sheet of sheets) {
    if (engine.isPaged(sheet)) return false;
    const other_pivot = grid
      .getPivots(sheet)
      .some((pivot) => sheet !== own.sheet || pivot.id !== own.id);
    if (other_pivot) return false;
    const sources = engine.captureSheetSources(sheet);
    if (
      sources === null ||
      sources.formulaOffsets.length > 0 ||
      sources.referenceOffsets.length > 0
    ) {
      return false;
    }
  }
  return true;
}

/**
 * Whether `patch` changes only cell content or formatting. Such a commit
 * leaves pivot definitions, tables and the data model as they were.
 */
function writes_cells_only(patch: DocumentOp): boolean {
  switch (patch.op) {
    case "set":
    case "setRange":
    case "setBlock":
    case "restoreBlock":
    case "clearRange":
    case "setRangeStyle":
    case "setNote":
    case "setHyperlink":
    case "removeHyperlink":
      return true;
    default:
      return false;
  }
}

function same_fields(
  left: readonly PivotSourceField[],
  right: readonly PivotSourceField[],
): boolean {
  return (
    left.length === right.length &&
    left.every((field, index) => {
      const other = right[index];
      return (
        other !== undefined &&
        field.index === other.index &&
        field.header === other.header &&
        field.type === other.type
      );
    })
  );
}

function note(text: string, alert = false): HTMLElement {
  const element = document.createElement("p");
  element.className = "sheetwrite-panel-note";
  element.textContent = text;
  if (alert) element.setAttribute("role", "alert");
  return element;
}

interface AreaActions {
  dragState(): DragState | null;
  startDrag(state: DragState): void;
  endDrag(): DragState | null;
  /** Move an entry, or place a dragged field; `caption` names it in the announcement. */
  move(
    field: number,
    to: PivotArea,
    from: PivotPlacement | null,
    at: number | undefined,
    caption: string,
  ): void;
  commit(next: PivotDefinition, focusKey?: string, announcement?: string): void;
  distinctValues(field: number): CellScalar[];
  /** The saved name of a measure, or its ID when the measure was removed. */
  measureName(id: string): string;
  /** The entry whose settings form is open, or null. */
  settings(): PivotPlacement | null;
  openSettings(placement: PivotPlacement): void;
  closeSettings(): void;
  /** The panel's signal, for {@link menuButton}. */
  signal: AbortSignal;
}

function area_section(
  area: PivotArea,
  label: string,
  pivot: PivotDefinition,
  header: (field: number) => string,
  actions: AreaActions,
): HTMLElement {
  const section = document.createElement("section");
  section.className = "sheetwrite-pivot-area";
  const heading = document.createElement("h3");
  heading.className = "sheetwrite-panel-heading sheetwrite-heading";
  heading.textContent = label;
  const list = document.createElement("ul");
  list.className = "sheetwrite-panel-area";
  list.dataset.area = area;
  list.setAttribute("aria-label", label);

  const entries = areaFields(pivot, area);
  if (entries.length === 0) {
    const empty = document.createElement("li");
    empty.className = "sheetwrite-panel-area-empty";
    empty.textContent = globalThis.matchMedia?.("(pointer: coarse)").matches
      ? EMPTY_AREA_TOUCH
      : EMPTY_AREA;
    list.appendChild(empty);
  }

  const last = entries.length - 1;
  entries.forEach((field, index) => {
    const placement: PivotPlacement = { area, index };
    const item = document.createElement("li");
    item.className = "sheetwrite-panel-area-item";
    item.draggable = true;
    const value = area === "values" ? pivot.values[index] : undefined;
    const measure = value && "measure" in value ? actions.measureName(value.measure) : undefined;
    const caption =
      value?.name ??
      measure ??
      (value && "aggregation" in value
        ? value_caption(value.aggregation, header(field))
        : header(field));

    const name = document.createElement("span");
    name.className = "sheetwrite-panel-field-name";
    name.textContent = caption;
    // A narrow chip cuts its caption with an ellipsis; the tooltip has it whole.
    name.title = caption;
    item.appendChild(name);

    // Up, Down, Beginning and End keep the entry in its area, so it needs no
    // type or values; a measure value moves this way too.
    const shift = (entry: string, at: number, disabled: boolean, where: string): PanelMenuItem => ({
      label: entry,
      disabled,
      run: () =>
        actions.commit(
          placeField(pivot, field, area, no_facts, placement, at),
          `${area}-${at}-menu`,
          `${caption} moved ${where}`,
        ),
    });
    const menu_items = (): PanelMenuItem[] => [
      shift("Move Up", index - 1, index === 0, "up"),
      shift("Move Down", index + 1, index === last, "down"),
      shift("Move to Beginning", 0, index === 0, "to the beginning"),
      shift("Move to End", last, index === last, "to the end"),
      ...AREA_MENU_NAMES.map(([to, to_name]) => ({
        label: `Move to ${to_name}`,
        // A measure value has no source field, so it stays in Values.
        disabled: to === area || measure !== undefined,
        run: () => actions.move(field, to, placement, undefined, caption),
      })),
      {
        label: "Remove Field",
        run: () =>
          actions.commit(
            removeField(pivot, placement),
            `${area}-${index}-menu`,
            `${caption} removed`,
          ),
      },
      {
        label: area === "values" ? "Value Field Settings…" : "Field Settings…",
        run: () => actions.openSettings(placement),
      },
    ];
    // The area is part of the name: a field can sit in two areas at once.
    item.appendChild(
      menuButton(
        `${caption} in ${label} actions`,
        `${area}-${index}-menu`,
        menu_items,
        actions.signal,
      ),
    );

    const open = actions.settings();
    if (open?.area === area && open.index === index) {
      item.appendChild(settings_form(pivot, placement, field, caption, header(field), actions));
    }

    item.addEventListener("dragstart", (event) => {
      actions.startDrag({ field, from: placement });
      event.dataTransfer?.setData("text/plain", caption);
    });
    item.addEventListener("dragend", () => actions.endDrag());
    list.appendChild(item);
  });

  list.addEventListener("dragover", (event) => {
    if (actions.dragState() === null) return;
    event.preventDefault();
    list.dataset.dropping = "";
  });
  list.addEventListener("dragleave", () => {
    delete list.dataset.dropping;
  });
  list.addEventListener("drop", (event) => {
    delete list.dataset.dropping;
    const state = actions.endDrag();
    if (state === null) return;
    event.preventDefault();

    // Insert before the first entry whose middle is below the pointer.
    const items = [...list.querySelectorAll<HTMLElement>(".sheetwrite-panel-area-item")];
    let at = items.findIndex((candidate) => {
      const rect = candidate.getBoundingClientRect();
      return event.clientY < rect.top + rect.height / 2;
    });
    if (at === -1) at = items.length;
    // The entry leaves its place first, so later slots move up by one.
    if (state.from?.area === area && state.from.index < at) at -= 1;
    actions.move(state.field, area, state.from, at, header(state.field));
  });

  section.append(heading, list);
  return section;
}

/** Excel's caption of a value field without a custom name: "Sum of Amount". */
function value_caption(aggregation: string, field_name: string): string {
  const word = AGGREGATION_LABELS.find(([key]) => key === aggregation)?.[1] ?? aggregation;
  return `${word} of ${field_name}`;
}

/** Up, Down, Beginning and End keep an entry in its area, so it needs no type or values. */
const no_facts: FieldFacts = { type: undefined, distinctValues: () => [] };

/**
 * The settings of one area entry, as Excel's Field Settings and Value Field
 * Settings dialogs, under the entry: a value field's custom name,
 * aggregation and number format; a row or column field's sort order; a
 * filter's kept values. OK commits ONE change; Cancel and Escape close it.
 */
function settings_form(
  pivot: PivotDefinition,
  placement: PivotPlacement,
  field: number,
  caption: string,
  field_name: string,
  actions: AreaActions,
): HTMLFormElement {
  const { area, index } = placement;
  const first_key = `${area}-${index}-settings`;
  const form = document.createElement("form");
  form.className = "sheetwrite-pivot-settings";
  form.setAttribute("aria-label", `${caption} settings`);

  let apply: () => PivotDefinition;
  if (area === "values") {
    apply = value_settings(form, pivot, index, caption, field_name, first_key);
  } else if (area === "filters") {
    apply = filter_settings(form, pivot, index, field, field_name, first_key, actions);
  } else {
    const select = panelControl(
      dropdown(SORT_OPTIONS, isDescending(pivot, area, field) ? "descending" : "ascending"),
    );
    select.setAttribute("aria-label", `Sort ${field_name}`);
    form.appendChild(panelField("Sort", select, first_key).element);
    apply = () => setSortOrder(pivot, area, field, select.value === "descending");
  }

  const buttons = document.createElement("div");
  buttons.className = "sheetwrite-panel-actions";
  buttons.append(panelSubmit("OK"), panelButton("Cancel", actions.closeSettings));
  form.appendChild(buttons);
  form.addEventListener("submit", (event) => {
    event.preventDefault();
    actions.commit(apply(), `${area}-${index}-menu`);
  });
  form.addEventListener("keydown", (event) => {
    if (event.key !== "Escape") return;
    // Handled here, so the panel's own Escape (close the panel) does not run.
    event.preventDefault();
    actions.closeSettings();
  });
  return form;
}

/**
 * Excel's Value Field Settings: Custom Name, Summarize value field by (a
 * field value; a measure has its own formula), and Number Format as a
 * category or a typed code. Returns what OK commits.
 */
function value_settings(
  form: HTMLFormElement,
  pivot: PivotDefinition,
  index: number,
  caption: string,
  field_name: string,
  first_key: string,
): () => PivotDefinition {
  const value = pivot.values[index];
  const custom_name = panelControl(panelTextInput(caption));
  form.appendChild(panelField("Custom Name", custom_name, first_key).element);

  let summarize: Dropdown | null = null;
  if (value !== undefined && "aggregation" in value) {
    summarize = panelControl(dropdown(AGGREGATION_LABELS, value.aggregation));
    summarize.setAttribute("aria-label", `Summarize ${field_name} by`);
    form.appendChild(panelField("Summarize value field by", summarize, `${first_key}-by`).element);
  }

  const current = value?.numberFormat;
  const preset = VALUE_NUMBER_FORMATS.find(([code]) => code === (current ?? ""));
  const category = panelControl(
    dropdown([...VALUE_NUMBER_FORMATS, ["custom", "Custom"]], preset?.[0] ?? "custom"),
  );
  const code = panelControl(panelTextInput(current ?? ""));
  category.addEventListener("change", () => {
    if (category.value !== "custom") code.value = category.value;
  });
  code.addEventListener("input", () => {
    const match = VALUE_NUMBER_FORMATS.find(([candidate]) => candidate === code.value);
    category.value = match?.[0] ?? "custom";
  });
  form.append(
    panelField("Number Format", category, `${first_key}-format`).element,
    panelField("Format code", code, `${first_key}-code`).element,
  );

  return () => {
    const aggregation = AGGREGATION_LABELS.find(([key]) => key === summarize?.value)?.[0];
    let next = aggregation === undefined ? pivot : setAggregation(pivot, index, aggregation);
    // The caption the entry shows without a custom name: an unchanged or
    // empty name keeps following the aggregation, as Excel's does.
    const typed = custom_name.value.trim();
    const automatic = value !== undefined && value.name === undefined && typed === caption;
    next = setValueName(next, index, typed === "" || automatic ? undefined : typed);
    const format = code.value.trim();
    return setNumberFormat(next, index, format === "" ? undefined : format);
  };
}

/** A filter's kept values as checkboxes, as Excel's report filter list. Returns what OK commits. */
function filter_settings(
  form: HTMLFormElement,
  pivot: PivotDefinition,
  index: number,
  field: number,
  field_name: string,
  first_key: string,
  actions: AreaActions,
): () => PivotDefinition {
  const kept = new Set(pivot.filters?.[index]?.values ?? []);
  const all = [...new Set([...actions.distinctValues(field), ...kept])].sort(compareScalars);
  const group = document.createElement("div");
  group.className = "sheetwrite-pivot-filter-values";
  group.setAttribute("role", "group");
  group.setAttribute("aria-label", `Values of ${field_name} to show`);
  const boxes = all.map((value, position) => {
    const { element, box } = panelCheckbox(
      scalarLabel(value),
      kept.has(value),
      position === 0 ? first_key : `${first_key}-${position}`,
    );
    group.appendChild(element);
    return box;
  });
  form.appendChild(group);
  return () =>
    setFilterValues(
      pivot,
      index,
      all.filter((_, position) => boxes[position]?.checked === true),
    );
}
