// Data › Measures › Hierarchies: the data model's hierarchies under their
// tables, and a form that edits one through `setHierarchy` and removes one
// through `removeHierarchy`, so undo, sync and the admission rules (a name
// new in its table, levels that are its table's columns) apply. A hierarchy
// is a name, a table and its levels in order, as Power Pivot's Create
// Hierarchy makes one in Diagram View.

import { h } from "../dom.js";
import { dropdown } from "../dropdown.js";
import type { IconName } from "../icons/icon-names.js";
import { iconNode } from "../icons/resolve.js";
import type { DataModel, ModelHierarchy } from "../types/data-model.js";
import type { Grid, GridPanel, IconOverrides } from "../types/grid.js";
import { modelTableEntries, type ModelTableEntry, modelTableLabel } from "./model-tables.js";
import {
  panelActions,
  panelButton as button,
  panelField,
  panelIconButton,
  panelNote,
  panelRow,
  panelRows,
  panelSection,
  panelStatus,
  panelSubmit,
  panelTextInput as text_input,
  rejectionMessage,
} from "./panel-dom.js";

const NEEDS_NAME_AND_LEVEL = "Enter a name and add at least one level.";
const NEEDS_TABLE = "Create a table first: each hierarchy belongs to a table.";
const NAME_TAKEN = "A column or a hierarchy of this table has this name.";

/** One column a level can name: a worksheet column or a calculated column of the table. */
interface LevelColumn {
  readonly id: string;
  readonly name: string;
}

/** The columns of `table` a level can name, worksheet columns first. */
function level_columns(model: DataModel | undefined, table: ModelTableEntry | undefined) {
  if (table === undefined) return [];
  const calculated = (model?.calculatedColumns ?? []).filter((column) => column.table === table.id);
  return [...table.columns, ...calculated].map((column): LevelColumn => ({
    id: column.id,
    name: column.name,
  }));
}

/**
 * Whether `name` is the name, ignoring case, of a column of `table` or of
 * another of its hierarchies than the one with ID `editing`: names the
 * model refuses.
 */
function name_taken(
  model: DataModel | undefined,
  table: ModelTableEntry,
  name: string,
  editing: string | null,
): boolean {
  const key = name.toLowerCase();
  return (
    level_columns(model, table).some((column) => column.name.toLowerCase() === key) ||
    (model?.hierarchies ?? []).some(
      (hierarchy) =>
        hierarchy.id !== editing &&
        hierarchy.table === table.id &&
        hierarchy.name.toLowerCase() === key,
    )
  );
}

/** The first `hierarchy-N` ID that no hierarchy uses. */
function next_id(hierarchies: readonly ModelHierarchy[]): string {
  const ids = new Set(hierarchies.map((hierarchy) => hierarchy.id));
  let index = 1;
  while (ids.has(`hierarchy-${index}`)) index += 1;
  return `hierarchy-${index}`;
}

/** `levels` with the entry at `index` swapped with its neighbour `by` away. */
function moved(levels: readonly string[], index: number, by: -1 | 1): string[] {
  const next = [...levels];
  const other = index + by;
  const here = next[index];
  const there = next[other];
  if (here === undefined || there === undefined) return next;
  next[index] = there;
  next[other] = here;
  return next;
}

/**
 * The Hierarchies panel. Edit loads a hierarchy into the form; New
 * hierarchy clears it. The form's levels change before Save, which
 * commits the whole hierarchy as one undo step.
 */
export function hierarchyPanel(grid: Grid, icons?: IconOverrides): GridPanel {
  /** A row's icon action, found again after a rebuild by `focus_key`. */
  const icon_button = (icon: IconName, label: string, run: () => void, focus_key: string) => {
    const control = panelIconButton(icon, label, run, icons);
    control.dataset.focusKey = focus_key;
    return control;
  };
  return {
    title: "Hierarchies",
    render(body) {
      const list_section = panelSection("Hierarchies");
      const empty = panelNote("No hierarchies yet. Order some columns of a table below.");
      const entries = panelRows("Hierarchies");
      list_section.append(empty, entries);

      const editor_section = panelSection("Hierarchy");
      const form = h("form", "sheetwrite-panel-form");
      const name = panelField("Name", text_input(), "hierarchy-name");
      const table = panelField("Table", dropdown([], ""), "hierarchy-table");
      const levels_list = panelRows("Levels");
      const levels_note = panelNote("No levels yet. Add the outermost level first.");
      const column = panelField("Column", dropdown([], ""), "hierarchy-column");
      const add_level = button("Add level", () => add(), "add-hierarchy-level");
      const save = panelSubmit("Save hierarchy");
      form.append(
        name.element,
        table.element,
        h("span", "sheetwrite-panel-label", "Levels"),
        levels_note,
        levels_list,
        column.element,
        panelActions(add_level),
        panelActions(
          save,
          button("New hierarchy", () => edit(null), "new-hierarchy"),
        ),
      );
      editor_section.append(form);

      const note = panelStatus();
      note.hidden = true;
      body.append(note, list_section, editor_section);

      /** The ID of the hierarchy the form edits; null for a new one. */
      let editing: string | null = null;
      /** The form's levels, outermost first, as column IDs of the chosen table. */
      let levels: string[] = [];

      const tables = (): ModelTableEntry[] => modelTableEntries(grid.store.getWorkbook());
      const chosen_table = (): ModelTableEntry | undefined =>
        tables().find((candidate) => candidate.id === table.control.value);

      /** Shows the form's levels, and the columns not yet a level in the picker. */
      const show_levels = (): void => {
        const columns = level_columns(grid.store.getWorkbook().dataModel, chosen_table());
        const name_of = (id: string) => columns.find((entry) => entry.id === id)?.name ?? id;
        levels_list.replaceChildren(
          ...levels.map((id, index) => {
            const label = name_of(id);
            const up = icon_button(
              "moveUp",
              `Move ${label} up`,
              () => set_levels(moved(levels, index, -1)),
              `level-${id}-up`,
            );
            up.disabled = index === 0;
            const down = icon_button(
              "moveDown",
              `Move ${label} down`,
              () => set_levels(moved(levels, index, 1)),
              `level-${id}-down`,
            );
            down.disabled = index === levels.length - 1;
            const remove_level = icon_button(
              "delete",
              `Remove level ${label}`,
              () => set_levels(levels.filter((level) => level !== id)),
              `level-${id}-remove`,
            );
            return panelRow({ name: label, end: [up, down, remove_level] });
          }),
        );
        levels_list.hidden = levels.length === 0;
        levels_note.hidden = levels.length > 0;
        const free = columns.filter((entry) => !levels.includes(entry.id));
        column.control.setOptions(
          free.map((entry): [string, string] => [entry.id, entry.name]),
          free[0]?.id ?? "",
        );
        add_level.disabled = free.length === 0;
      };

      const set_levels = (next: string[]): void => {
        levels = next;
        show_levels();
      };

      const add = (): void => {
        const id = column.control.value;
        if (id === "" || levels.includes(id)) return;
        name.setError(null);
        set_levels([...levels, id]);
      };

      const edit = (hierarchy: ModelHierarchy | null): void => {
        editing = hierarchy?.id ?? null;
        name.control.value = hierarchy?.name ?? "";
        if (hierarchy !== null) table.control.value = hierarchy.table;
        name.setError(null);
        set_levels(hierarchy === null ? [] : [...hierarchy.levels]);
        name.control.focus();
      };

      // Another table's columns are no levels of this one.
      table.control.addEventListener("change", () => set_levels([]));

      const remove = (hierarchy: ModelHierarchy): void => {
        const result = grid.applyTransaction({
          patches: [{ op: "removeHierarchy", id: hierarchy.id }],
        });
        note.textContent = rejectionMessage(result) ?? "";
        note.hidden = note.textContent === "";
        if (editing === hierarchy.id) edit(null);
      };

      form.addEventListener("submit", (event) => {
        event.preventDefault();
        const next_name = name.control.value.trim();
        const home = chosen_table();
        if (home === undefined) {
          name.setError(NEEDS_TABLE);
          return;
        }
        if (next_name === "" || levels.length === 0) {
          name.setError(NEEDS_NAME_AND_LEVEL);
          return;
        }
        const model = grid.store.getWorkbook().dataModel;
        if (name_taken(model, home, next_name, editing)) {
          name.setError(NAME_TAKEN);
          return;
        }
        const hierarchy: ModelHierarchy = {
          id: editing ?? next_id(model?.hierarchies ?? []),
          name: next_name,
          table: home.id,
          levels: [...levels],
        };
        const result = grid.applyTransaction({ patches: [{ op: "setHierarchy", hierarchy }] });
        const message = rejectionMessage(result);
        name.setError(message);
        if (message === null) editing = hierarchy.id;
      });

      const show = (): void => {
        const workbook = grid.store.getWorkbook();
        const current = tables();
        table.control.setOptions(
          current.map((candidate): [string, string] => [candidate.id, modelTableLabel(candidate)]),
        );
        const hierarchies = workbook.dataModel?.hierarchies ?? [];
        entries.replaceChildren();
        empty.hidden = hierarchies.length > 0;
        for (const home of [...current, null]) {
          const own = hierarchies.filter((hierarchy) =>
            home === null
              ? !current.some((candidate) => candidate.id === hierarchy.table)
              : hierarchy.table === home.id,
          );
          const columns = level_columns(workbook.dataModel, home ?? undefined);
          for (const hierarchy of own) {
            const label = `${home?.name ?? "Removed table"} › ${hierarchy.name}`;
            // A level whose column is gone is skipped, as the field list skips it.
            const names = hierarchy.levels.flatMap((id) => {
              const found = columns.find((entry) => entry.id === id);
              return found === undefined ? [] : [found.name];
            });
            // As the Name Manager lists names: the row edits, its icon removes.
            const row = panelRow({
              lead: iconNode("hierarchy", icons),
              name: label,
              detail: names.join(" › "),
              pick: {
                label: `Edit ${label}`,
                run: () => edit(hierarchy),
                focusKey: `edit-${hierarchy.id}`,
              },
              end: [
                icon_button(
                  "delete",
                  `Remove ${label}`,
                  () => remove(hierarchy),
                  `remove-${hierarchy.id}`,
                ),
              ],
            });
            entries.append(row);
          }
        }
        show_levels();
      };

      edit(null);
      show();
      return grid.on("change", show);
    },
  };
}
