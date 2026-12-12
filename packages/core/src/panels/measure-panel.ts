// Data › Data Tools › Measures and Calculated Columns: the data model's
// formulas under their home tables, and a form that edits one through
// `setMeasure` or `setCalculatedColumn` and removes one through their
// `remove` twins, so undo, sync and the admission rules (unique names, an
// existing home table) apply. Both kinds share the panel: a measure is a
// name, a table and a DAX formula, and so is a calculated column.

import { h } from "../dom.js";
import { dropdown } from "../dropdown.js";
import type { IconName } from "../icons/icon-names.js";
import { iconNode } from "../icons/resolve.js";
import type { SheetwriteStore } from "../store.js";
import type { DataModel, Measure, MeasureStatus } from "../types/data-model.js";
import type { DocumentOp } from "../types/document.js";
import type { Grid, GridPanel, IconOverrides } from "../types/grid.js";
import type { Store } from "../types/store.js";
import type { WorkbookTable } from "../types/table.js";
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

const NEEDS_NAME_AND_FORMULA = "Enter a name and a formula.";
const NAME_TAKEN = "A column of this table, a measure or a calculated column has this name.";

/**
 * Whether `name` is the name, ignoring case, of a column of `table`, of a
 * measure, or of a calculated column (any table's for a measure,
 * else of `table`), other than the entry with ID `editing`: names the model
 * refuses.
 */
function name_taken(
  model: DataModel | undefined,
  sheets: readonly { readonly tables?: readonly WorkbookTable[] }[],
  entry: { readonly table: string; readonly name: string; readonly isMeasure: boolean },
  editing: string | null,
): boolean {
  const key = entry.name.toLowerCase();
  const named = (candidate: { readonly id: string; readonly name: string }) =>
    candidate.id !== editing && candidate.name.toLowerCase() === key;
  const columns = sheets
    .flatMap((sheet) => sheet.tables ?? [])
    .find((candidate) => candidate.id === entry.table)?.columns;
  return (
    (columns ?? []).some((column) => column.name.toLowerCase() === key) ||
    (model?.measures ?? []).some(named) ||
    (model?.calculatedColumns ?? []).some(
      (column) => (entry.isMeasure || column.table === entry.table) && named(column),
    )
  );
}

/** What differs between the panel of measures and the panel of calculated columns. */
interface FormulaKind {
  readonly title: string;
  /** The editor's section, its fields' focus keys and the ID prefix, in one word. */
  readonly singular: string;
  readonly key: string;
  /** The glyph before each entry, the ribbon command's. */
  readonly icon: IconName;
  readonly empty: string;
  readonly needs_table: string;
  readonly entries: (model: DataModel | undefined) => readonly Measure[];
  readonly set: (entry: Measure) => DocumentOp;
  readonly remove: (id: string) => DocumentOp;
  /** How the list names an entry of `table`. */
  readonly label: (table: string, entry: Measure) => string;
  /** Whether the list shows each entry's status from the store. */
  readonly reports_status: boolean;
}

const MEASURES: FormulaKind = {
  title: "Measures",
  singular: "Measure",
  key: "measure",
  icon: "measure",
  empty: "No measures yet. Name a formula over table columns below.",
  needs_table: "Create a table first: each measure belongs to a table.",
  entries: (model) => model?.measures ?? [],
  set: (measure) => ({ op: "setMeasure", measure }),
  remove: (id) => ({ op: "removeMeasure", id }),
  // A measure is named by its home table, as Excel's Manage Measures lists them.
  label: (table, measure) => `${table} › ${measure.name}`,
  reports_status: true,
};

const CALCULATED_COLUMNS: FormulaKind = {
  title: "Calculated Columns",
  singular: "Calculated column",
  key: "calculated-column",
  icon: "calculatedColumn",
  empty: "No calculated columns yet. Name a formula for each row of a table below.",
  needs_table: "Create a table first: each calculated column belongs to a table.",
  entries: (model) => model?.calculatedColumns ?? [],
  set: (column) => ({ op: "setCalculatedColumn", column }),
  remove: (id) => ({ op: "removeCalculatedColumn", id }),
  // A calculated column is named as DAX reads it.
  label: (table, column) => `${table}[${column.name}]`,
  reports_status: false,
};

/** What a measure's status means to a user; null when it is ok. */
function measure_status_text(status: MeasureStatus): string | null {
  switch (status.status) {
    case "ok":
      return null;
    case "syntax":
      return "The formula has a syntax error.";
    case "missingTable":
      return "Its table was removed.";
    case "unavailable":
      return "This measure no longer exists.";
  }
}

/**
 * Whether `store` reports each measure's status, as `SheetwriteStore` does.
 * It checks the method instead of the class, so the panel's lazy chunk does
 * not import the store module.
 */
function reports_measure_status(
  store: Store,
): store is Store & Pick<SheetwriteStore, "getMeasureStatus"> {
  return "getMeasureStatus" in store && typeof store.getMeasureStatus === "function";
}

/** The first `<prefix>-N` ID that no entry uses. */
function next_id(entries: readonly Measure[], prefix: string): string {
  const ids = new Set(entries.map((entry) => entry.id));
  let index = 1;
  while (ids.has(`${prefix}-${index}`)) index += 1;
  return `${prefix}-${index}`;
}

/**
 * The entries of each table that holds some, in table order, then the
 * entries whose table is gone, under a null table.
 */
function entries_by_table(
  entries: readonly Measure[],
  tables: readonly WorkbookTable[],
): Array<[WorkbookTable | null, Measure[]]> {
  const groups: Array<[WorkbookTable | null, Measure[]]> = [];
  for (const table of tables) {
    const own = entries.filter((entry) => entry.table === table.id);
    if (own.length > 0) groups.push([table, own]);
  }
  const orphans = entries.filter((entry) => !tables.some((table) => table.id === entry.table));
  if (orphans.length > 0) groups.push([null, orphans]);
  return groups;
}

/** The Measures panel. Selecting Edit loads a measure into the form; New measure clears it. */
export function measurePanel(grid: Grid, icons?: IconOverrides): GridPanel {
  return formula_panel(grid, MEASURES, icons);
}

/**
 * The Calculated Columns panel: Power Pivot's calculated columns, each a
 * formula computed for every row of its table and read as `Table[Name]`.
 */
export function calculatedColumnPanel(grid: Grid, icons?: IconOverrides): GridPanel {
  return formula_panel(grid, CALCULATED_COLUMNS, icons);
}

function formula_panel(grid: Grid, kind: FormulaKind, icons: IconOverrides | undefined): GridPanel {
  return {
    title: kind.title,
    render(body) {
      const list_section = panelSection(kind.title);
      const empty = panelNote(kind.empty);
      const entries = panelRows(kind.title);
      list_section.append(empty, entries);

      const editor_section = panelSection(kind.singular);
      const form = h("form", "sheetwrite-panel-form");
      const name = panelField("Name", text_input(), `${kind.key}-name`);
      const table = panelField("Table", dropdown([], ""), `${kind.key}-table`);
      const formula = panelField("Formula", text_input(), `${kind.key}-formula`);
      const save = panelSubmit(`Save ${kind.singular.toLowerCase()}`);
      form.append(
        name.element,
        table.element,
        formula.element,
        panelActions(
          save,
          button(`New ${kind.singular.toLowerCase()}`, () => edit(null), `new-${kind.key}`),
        ),
      );
      editor_section.append(form);

      const note = panelStatus();
      note.hidden = true;
      body.append(note, list_section, editor_section);

      /** The ID of the entry the form edits; null for a new one. */
      let editing: string | null = null;
      const store = kind.reports_status && reports_measure_status(grid.store) ? grid.store : null;

      const edit = (entry: Measure | null): void => {
        editing = entry?.id ?? null;
        name.control.value = entry?.name ?? "";
        formula.control.value = entry?.formula ?? "=";
        if (entry !== null) table.control.value = entry.table;
        name.setError(null);
        formula.setError(null);
        name.control.focus();
      };

      const remove = (entry: Measure): void => {
        const result = grid.applyTransaction({ patches: [kind.remove(entry.id)] });
        note.textContent = rejectionMessage(result) ?? "";
        note.hidden = note.textContent === "";
        if (editing === entry.id) edit(null);
      };

      form.addEventListener("submit", (event) => {
        event.preventDefault();
        const next_name = name.control.value.trim();
        const source = formula.control.value.trim();
        if (next_name === "" || source === "" || source === "=") {
          formula.setError(NEEDS_NAME_AND_FORMULA);
          return;
        }
        if (table.control.value === "") {
          formula.setError(kind.needs_table);
          return;
        }
        const workbook = grid.store.getWorkbook();
        const wanted = {
          table: table.control.value,
          name: next_name,
          isMeasure: kind.key === MEASURES.key,
        };
        if (name_taken(workbook.dataModel, workbook.sheets, wanted, editing)) {
          name.setError(NAME_TAKEN);
          return;
        }
        const entry: Measure = {
          id: editing ?? next_id(kind.entries(workbook.dataModel), kind.key),
          name: next_name,
          table: table.control.value,
          // Saved formulas keep their leading `=`.
          formula: source.startsWith("=") ? source : `=${source}`,
        };
        const message = rejectionMessage(grid.applyTransaction({ patches: [kind.set(entry)] }));
        formula.setError(message);
        if (message === null) editing = entry.id;
      });

      const show = (): void => {
        const workbook = grid.store.getWorkbook();
        const current = workbook.sheets.flatMap((sheet) => sheet.tables ?? []);
        const options = current.map((candidate): [string, string] => [
          candidate.id,
          candidate.name,
        ]);
        table.control.setOptions(options);

        const groups = entries_by_table(kind.entries(workbook.dataModel), current);
        entries.replaceChildren();
        empty.hidden = groups.length > 0;
        for (const [home, own] of groups) {
          for (const entry of own) {
            const label = kind.label(home?.name ?? "Removed table", entry);
            const status = measure_status_text(
              store?.getMeasureStatus(entry.id) ?? { status: "ok" },
            );
            const removal = panelIconButton(
              "delete",
              `Remove ${label}`,
              () => remove(entry),
              icons,
            );
            removal.dataset.focusKey = `remove-${entry.id}`;
            // As the Name Manager lists names: the row edits, its icon removes.
            entries.append(
              panelRow({
                lead: iconNode(kind.icon, icons),
                name: label,
                detail: status === null ? entry.formula : `${entry.formula} · ${status}`,
                pick: {
                  label: `Edit ${label}`,
                  run: () => edit(entry),
                  focusKey: `edit-${entry.id}`,
                },
                end: [removal],
              }),
            );
          }
        }
      };

      edit(null);
      show();
      return grid.on("change", show);
    },
  };
}
