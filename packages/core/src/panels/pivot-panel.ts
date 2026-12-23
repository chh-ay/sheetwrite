// The PivotTable Fields panel, laid out as Excel's: a searchable list of the
// source fields, each with a checkbox, above the Filters, Columns, Rows and
// Values areas, two by two (stacked on a phone). Ticking a field adds it where
// Excel does. Fields and area entries also move by drag and drop and, on touch
// screens and from the keyboard, through the ▾ menu each one has. Each change
// is ONE `setPivot`, so it is one undo step and the output updates at once,
// with Excel's update options (pivot-update.ts); Defer Layout Update holds
// the changes until Update.

import { cellLook } from "../cell-look.js";
import { hierarchyColumns } from "../data-model.js";
import { h } from "../dom.js";
import { dropdown } from "../dropdown.js";
import { isEngineFamilyLoaded } from "../engine.js";
import { iconNode } from "../icons/resolve.js";
import { patchSheetId } from "../operation-facts.js";
import { pivotValueCaption } from "../pivot-calculations.js";
import { pivotDialogsOf } from "../pivot-dialog-host.js";
import { type GroupItem, groupFieldItems } from "../pivot-group-items.js";
import { pivotFieldIsDate } from "../pivot-labels.js";
import { Scope } from "../scope.js";
import { storeEngine } from "../store/engine-registry.js";
import { sortScalars } from "../text-order.js";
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
import { modelTableDetail, modelTableEntries, type ModelTableEntry } from "./model-tables.js";
import {
  panelActions,
  panelButton,
  panelCheckbox,
  panelControl,
  panelField,
  panelNote,
  panelRow,
  panelRows,
  panelSection,
  panelStatus,
  panelSubmit,
  panelTextInput,
  rebuildPanel,
  rejectionMessage,
} from "./panel-dom.js";
import { menuButton, type PanelMenuItem } from "./panel-menu.js";
import { groupOf, withAutomaticDateGroups } from "./pivot-group-model.js";
import { pivotFieldItems } from "./pivot-items.js";
import {
  AREA_MENU_NAMES,
  areaFields,
  baseTable,
  defaultArea,
  isDescending,
  listedFields,
  MAX_FILTER_VALUES,
  PIVOT_AREAS,
  placeField,
  relatedTables,
  removeField,
  removeFieldEverywhere,
  pivotFieldCaption,
  scalarLabel,
  setFilterValues,
  setSortOrder,
  valuesType,
  hierarchyAxis,
  withHierarchyLevels,
  withMeasureValue,
  withModelField,
  withoutHierarchyLevels,
  type FieldFacts,
  type PivotArea,
  type PivotFieldKind,
  type PivotPlacement,
} from "./pivot-model.js";
import { updatePivot } from "./pivot-update.js";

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
  /**
   * Excel's Defer Layout Update: while it is ticked, edits change `deferred`,
   * which the panel shows, and Update commits it as one step.
   */
  let deferring = false;
  let deferred: PivotDefinition | null = null;
  const read = (): PivotDefinition | null =>
    deferred ?? grid.getPivots(sheet).find((pivot) => pivot.id === id) ?? null;
  const workbook_tables = (): ModelTableEntry[] => modelTableEntries(grid.store.getWorkbook());
  /**
   * A stored table's row over its fields, with its read-only mark and row
   * count; nothing for a workbook table.
   */
  const stored_table_mark = (table: ModelTableEntry | undefined): HTMLElement[] => {
    if (!table?.stored) return [];
    const list = panelRows(`${table.name} table`);
    list.append(
      panelRow({
        lead: iconNode("dataModel"),
        name: table.name,
        detail: modelTableDetail(grid.store, table).join(" · "),
      }),
    );
    return [list];
  };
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

  /** The items of `field`, a grouped field's from its source field's values. */
  const field_items = (pivot: PivotDefinition, field: number): GroupItem[] => {
    const group = groupOf(pivot, field);
    if (group !== undefined)
      return groupFieldItems(group, pivotFieldItems(grid, pivot, group.field));
    return pivotFieldItems(grid, pivot, field).map((value) => ({ key: value, label: value }));
  };
  const distinct_values = (pivot: PivotDefinition, field: number): CellScalar[] =>
    field_items(pivot, field).map((item) => item.key);

  /** The kind of a source field: a number field can hold dates (see {@link pivotFieldIsDate}). */
  const field_kind = (
    pivot: PivotDefinition,
    field: number,
    type: PivotFieldType,
  ): PivotFieldKind => {
    if (type !== "number") return type;
    const sheets = grid.store.getWorkbook().sheets;
    const format_at = (owner: SheetId, row: number, col: number): string | undefined => {
      const column = sheets.find((sheet) => sheet.id === owner)?.columns[col];
      return cellLook(column, grid.store.getCell({ sheet: owner, row, col }).style).numberFormat;
    };
    return pivotFieldIsDate(pivot, field, sheets, format_at) ? "date" : type;
  };

  /**
   * Commit one edit, then rebuild with focus on `focus_key` when given, and
   * announce `announcement` once the grid accepted the edit. While the
   * layout update is deferred, the edit waits for Update.
   */
  const commit = (next: PivotDefinition, focus_key?: string, announcement = ""): void => {
    if (deferring) {
      deferred = next;
      message = null;
    } else {
      message = rejectionMessage(updatePivot(grid, sheet, next));
    }
    settings = null;
    refresh(true);
    if (focus_key !== undefined) focus_on(focus_key);
    status.textContent = message === null ? announcement : "";
  };

  /** Commit the deferred edits as one step, as Excel's Update button does. */
  const update = (): void => {
    const next = deferred;
    deferred = null;
    if (next !== null) message = rejectionMessage(updatePivot(grid, sheet, next));
    refresh(true);
  };

  /**
   * `pivot` with `field` placed in `to`, or null when nothing changes. A new
   * filter that would keep more values than the limit is refused with a message.
   * A date field the list puts on Rows or Columns gets Excel's automatic
   * grouping.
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
    const source_field = fields.find((candidate) => candidate.index === field);
    const type = source_field?.type;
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
    if (next === pivot) return null;
    const automatic = source_field?.automaticDateGroups ?? [];
    const is_new_on_axis = from === null && (to === "rows" || to === "columns");
    if (
      is_new_on_axis &&
      automatic.length > 0 &&
      type !== undefined &&
      field_kind(pivot, field, type) === "date"
    ) {
      return withAutomaticDateGroups(next, field, automatic);
    }
    return next;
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
   * One section of the hierarchies of the base table and the tables it
   * reaches, each ticked while its levels sit side by side on an axis, as
   * Excel's Field List shows a hierarchy as one field. Ticking one puts its
   * levels on Rows, outermost first; unticking takes them out. A level whose
   * column is gone is skipped.
   */
  const append_hierarchies = (target: HTMLElement, pivot: PivotDefinition): void => {
    const base = baseTable(pivot.source);
    if (base === undefined) return;
    const workbook = grid.store.getWorkbook();
    const tables = workbook_tables();
    const reached = [
      base,
      ...relatedTables(base, tables, workbook.dataModel?.relationships ?? []).map(
        (table) => table.id,
      ),
    ];
    const section = panelSection("Hierarchies");
    const list = field_list("Hierarchies");
    for (const hierarchy of workbook.dataModel?.hierarchies ?? []) {
      const table = tables.find((candidate) => candidate.id === hierarchy.table);
      if (table === undefined || !reached.includes(table.id)) continue;
      const known = new Set(hierarchyColumns(workbook.dataModel, workbook.sheets, table.id));
      const levels = hierarchy.levels
        .filter((level) => known.has(level))
        .map((column): TableColumnRef => ({ table: table.id, column }));
      if (levels.length === 0) continue;
      const label = `${table.name} › ${hierarchy.name}`;
      const add = (axis: "rows" | "columns", focus_key: string): void => {
        const next = withHierarchyLevels(pivot, tables, levels, axis);
        if (next !== null) commit(next, focus_key, `${label} added to ${area_label(axis)}`);
      };
      const box_key = `hierarchy-${hierarchy.id}-box`;
      const shown = hierarchyAxis(pivot, tables, levels) !== null;
      const item = field_row(hierarchy.name, shown, box_key, (checked) => {
        if (checked) add("rows", box_key);
        else commit(withoutHierarchyLevels(pivot, tables, levels), box_key, `${label} removed`);
      });
      item.append(
        menuButton(
          `${label} hierarchy actions`,
          `hierarchy-${hierarchy.id}-menu`,
          () =>
            (["rows", "columns"] as const).map((axis) => ({
              label: `Add to ${area_label(axis)}`,
              run: () => add(axis, `hierarchy-${hierarchy.id}-menu`),
            })),
          lifetime.signal,
        ),
      );
      list.appendChild(item);
    }
    if (list.childElementCount === 0) return;
    section.appendChild(list);
    target.appendChild(section);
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
        item.append(h("span", "sheetwrite-panel-badge", MEASURE_BADGE), menu);
        list.appendChild(item);
      }
      section.appendChild(list);
      target.appendChild(section);
    }
  };

  /**
   * One section per table that the pivot's base table reaches through
   * relationships, with the columns the pivot does not read yet, calculated
   * ones included, and one before them for the base table's calculated
   * columns, which its own fields omit.
   */
  const append_related_tables = (target: HTMLElement, pivot: PivotDefinition): void => {
    const base = baseTable(pivot.source);
    if (base === undefined) return;
    const workbook = grid.store.getWorkbook();
    const tables = workbook_tables();
    const reads = "model" in pivot.source ? pivot.source.model.fields : [];
    const calculated = workbook.dataModel?.calculatedColumns ?? [];
    const base_table = tables.find((candidate) => candidate.id === base);
    const sections = [
      ...(base_table === undefined
        ? []
        : [{ title: `Calculated columns: ${base_table.name}`, table: base_table, columns: [] }]),
      ...relatedTables(base, tables, workbook.dataModel?.relationships ?? []).map((table) => ({
        title: `Related: ${table.name}`,
        table,
        columns: table.columns,
      })),
    ];
    for (const { title, table, columns } of sections) {
      const section = panelSection(title);
      section.append(...stored_table_mark(table));
      const list = field_list(`${table.name} fields`);
      const entries = [...columns, ...calculated.filter((column) => column.table === table.id)];
      for (const column of entries) {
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
    const source_header = (field: number): string => {
      const name =
        fields.find((candidate) => candidate.index === field)?.header ?? `Field ${field + 1}`;
      const ref = model?.fields[field];
      if (ref === undefined || ref.table === model?.table) return name;
      const table = tables.find((candidate) => candidate.id === ref.table);
      return `${table?.name ?? ref.table} › ${name}`;
    };
    const header = (field: number): string => pivotFieldCaption(pivot, field, source_header);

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
    const sources = fields.map((field) => field.index);
    for (const { field, source } of listedFields(pivot, sources, source_header)) {
      const name = header(field);
      const type =
        field === source ? fields.find((entry) => entry.index === source)?.type : undefined;
      // A grouped field's items are labels, which Excel puts in Rows.
      const kind = type === undefined ? "text" : field_kind(pivot, field, type);
      const placement = first_placement(pivot, field);
      const add = (to: PivotArea, focus_key?: string): void => {
        const next = place(pivot, fields, field, to, null);
        if (next === null) return;
        commit(
          next,
          focus_key ?? placed_key(next, to, field),
          `${name} added to ${area_label(to)}`,
        );
      };
      const box_key = `field-${field}-box`;
      const item = field_row(name, used.has(field), box_key, (checked) => {
        if (checked) add(defaultArea(kind), box_key);
        else commit(removeFieldEverywhere(pivot, field), box_key, `${name} removed`);
      });
      item.appendChild(
        menuButton(
          `${name} field actions`,
          `field-${field}-menu`,
          () => [
            ...AREA_MENU_NAMES.map(([area, area_name]) => ({
              label: `Add to ${area_name}`,
              disabled: area !== "values" && areaFields(pivot, area).includes(field),
              run: () => add(area),
            })),
            ...(kind === "date"
              ? [{ label: "Group…", run: () => pivotDialogsOf(grid)?.grouping(sheet, id, field) }]
              : []),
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
        drag = { field, from: null };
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
    const base = baseTable(pivot.source);
    field_section.append(
      ...stored_table_mark(tables.find((candidate) => candidate.id === base)),
      search,
    );
    // The fields scroll on their own between the search and the areas, so
    // the four areas stay in view, as in Excel's pane.
    const fields_pane = h("div", "sheetwrite-pivot-fields-pane", list);
    append_related_tables(fields_pane, pivot);
    append_measures(fields_pane, pivot);
    append_hierarchies(fields_pane, pivot);
    target.append(field_section, fields_pane);

    const areas = h("div", "sheetwrite-pivot-areas");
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
      items: (field) => field_items(pivot, field),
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
    // Excel's Defer Layout Update and Update, under the areas.
    const { element: defer_label, box: defer_box } = panelCheckbox(
      "Defer Layout Update",
      deferring,
      "defer-layout",
    );
    defer_box.addEventListener("change", () => {
      deferring = defer_box.checked;
      // Unticked, the edits made meanwhile apply at once.
      if (deferring) refresh(true);
      else update();
      focus_on("defer-layout");
    });
    const update_button = panelButton("Update", update, "defer-update");
    update_button.disabled = deferred === null;
    target.append(areas, panelActions(defer_label, update_button), status);
    apply_search(target);
  };

  /**
   * Open the settings of one area entry: Excel's Value Field Settings dialog
   * for a value field, else its form under the entry, with focus on its first
   * control.
   */
  const open_settings = (placement: PivotPlacement): void => {
    if (placement.area === "values") {
      // Excel's Value Field Settings dialog, which the grid loads.
      pivotDialogsOf(grid)?.valueFieldSettings(sheet, id, placement.index);
      return;
    }
    settings = placement;
    refresh(true);
    focus_on(`${placement.area}-${placement.index}-settings`);
  };

  /** Rebuild when the definition, its fields, the data model or the message changed, or on `force`. */
  const refresh = (force = false): void => {
    const pivot = read();
    const fields = pivot === null ? [] : grid.getPivotFields(sheet, id);
    // A stored table's rows arrive without a patch; its status line follows them.
    const stored = workbook_tables().flatMap((table) =>
      table.stored ? [modelTableDetail(grid.store, table)] : [],
    );
    const structure = JSON.stringify([pivot, grid.store.getWorkbook().dataModel, message, stored]);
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
  return h("ul", { class: "sheetwrite-list sheetwrite-panel-fields", "aria-label": label });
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
  const { element, box } = panelCheckbox(name, checked, focus_key);
  element.classList.add("sheetwrite-panel-field-name");
  box.addEventListener("change", () => toggle(box.checked));
  return h("li", "sheetwrite-list-row sheetwrite-panel-field-item", element);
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
    if (sources === null || sources.formulaOffsets.length > 0) return false;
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
  const element = panelNote(text);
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
  /** The items of a field, each with the text a filter lists it by. */
  items(field: number): GroupItem[];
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
  const section = h(
    "section",
    "sheetwrite-pivot-area",
    h("h3", "sheetwrite-panel-heading sheetwrite-heading", label),
  );
  const list = h("ul", {
    class: "sheetwrite-panel-area",
    "data-area": area,
    "aria-label": label,
  });

  const entries = areaFields(pivot, area);
  if (entries.length === 0) {
    list.append(
      h(
        "li",
        "sheetwrite-panel-area-empty",
        globalThis.matchMedia?.("(pointer: coarse)").matches ? EMPTY_AREA_TOUCH : EMPTY_AREA,
      ),
    );
  }

  const last = entries.length - 1;
  entries.forEach((field, index) => {
    const placement: PivotPlacement = { area, index };
    const item = h("li", { class: "sheetwrite-panel-area-item", draggable: true });
    const value = area === "values" ? pivot.values[index] : undefined;
    const measure = value && "measure" in value ? actions.measureName(value.measure) : undefined;
    const caption =
      value?.name ??
      measure ??
      (value && "aggregation" in value
        ? pivotValueCaption(value.aggregation, header(field))
        : header(field));

    // A narrow chip cuts its caption with an ellipsis; the tooltip has it whole.
    item.append(h("span", { class: "sheetwrite-panel-field-name", title: caption }, caption));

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
    if (area !== "values" && open?.area === area && open.index === index) {
      item.appendChild(
        settings_form(pivot, { area, index }, field, caption, header(field), actions),
      );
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

  section.append(list);
  return section;
}

/** Up, Down, Beginning and End keep an entry in its area, so it needs no type or values. */
const no_facts: FieldFacts = { type: undefined, distinctValues: () => [] };

/**
 * The settings of a row, column or filter entry, as Excel's Field Settings,
 * under the entry: a row or column field's sort order, a filter's kept
 * values. A value field opens Excel's Value Field Settings dialog instead.
 * OK commits ONE change; Cancel and Escape close it.
 */
function settings_form(
  pivot: PivotDefinition,
  placement: { readonly area: Exclude<PivotArea, "values">; readonly index: number },
  field: number,
  caption: string,
  field_name: string,
  actions: AreaActions,
): HTMLFormElement {
  const { area, index } = placement;
  const first_key = `${area}-${index}-settings`;
  const form = h("form", {
    class: "sheetwrite-pivot-settings",
    "aria-label": `${caption} settings`,
  });

  let apply: () => PivotDefinition;
  if (area === "filters") {
    apply = filter_settings(form, pivot, index, field, field_name, first_key, actions);
  } else {
    const select = panelControl(
      dropdown(SORT_OPTIONS, isDescending(pivot, area, field) ? "descending" : "ascending"),
    );
    select.setAttribute("aria-label", `Sort ${field_name}`);
    form.appendChild(panelField("Sort", select, first_key).element);
    apply = () => setSortOrder(pivot, area, field, select.value === "descending");
  }

  form.append(panelActions(panelSubmit("OK"), panelButton("Cancel", actions.closeSettings)));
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
  const labels = new Map(actions.items(field).map((item) => [item.key, item.label]));
  const all = sortScalars(new Set([...labels.keys(), ...kept]));
  const group = h("div", {
    class: "sheetwrite-pivot-filter-values",
    role: "group",
    "aria-label": `Values of ${field_name} to show`,
  });
  const boxes = all.map((value, position) => {
    const { element, box } = panelCheckbox(
      scalarLabel(labels.get(value) ?? value),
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
