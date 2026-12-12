// Data › Data Tools: the data model panel. It lists the model's tables,
// workbook and stored (read-only), with each table's date table mark, and
// their relationships with each relationship's key status, and edits both
// through document operations, so undo, sync and the admission rules
// (among active relationships, no cycle and one per pair of tables) apply.

import type { ModelTableColumns } from "../data-model.js";
import { h } from "../dom.js";
import { dropdown, type Dropdown } from "../dropdown.js";
import { iconNode } from "../icons/resolve.js";
import type { DateColumnStatus } from "../store/data-engine.js";
import { storeEngine } from "../store/engine-registry.js";
import type { RelationshipStatus, TableColumnRef, TableRelationship } from "../types/data-model.js";
import type { DocumentOp } from "../types/document.js";
import type { Grid, GridPanel, IconOverrides } from "../types/grid.js";
import { countText } from "./field-words.js";
import {
  modelRowsLoaded,
  modelTableDetail,
  modelTableEntries,
  type ModelTableEntry,
  modelTableLabel,
} from "./model-tables.js";
import {
  panelActions,
  panelButton,
  panelCheckbox,
  panelField,
  panelIconButton,
  panelNote,
  panelRow,
  panelRows,
  panelSection,
  panelSubmit,
  rejectionMessage,
} from "./panel-dom.js";

/** Why the panel does not mark a table by a column, as Excel's Mark as Date Table refuses it. */
const DATE_COLUMN_PROBLEMS: Readonly<
  Record<Exclude<DateColumnStatus, "ok" | "unavailable">, string>
> = {
  notDates: "The date column must hold dates.",
  blanks: "The date column can't have blank rows.",
  repeats: "The date column must hold each date once.",
};

/** What `RelationshipStatus` means to a user; rows count from 1 below the header. */
function status_text(status: RelationshipStatus): string {
  switch (status.status) {
    case "ok":
      return status.unmatched === 0
        ? "Every key matches."
        : `No lookup row matches ${countText(status.unmatched, "key")}; those rows show blanks.`;
    case "missingTable":
      return "A table was removed.";
    case "missingColumn":
      return "A column was removed.";
    case "typeMismatch":
      return `Key row ${status.row + 1} of the ${status.side === "to" ? "lookup" : "data"} table is not the same type as the other keys.`;
    case "duplicateKey":
      return `The lookup table repeats a key in rows ${status.rows[0] + 1} and ${status.rows[1] + 1}.`;
    case "unavailable":
      // The engine checks keys once its pivot family loads; a custom store never does.
      return "The keys aren't checked yet.";
  }
}

/** `Table[Column]` for one side of a relationship. */
function column_label(
  tables: readonly ModelTableColumns[],
  table_id: string,
  column_id: string,
): string {
  const table = tables.find((candidate) => candidate.id === table_id);
  const column = table?.columns.find((candidate) => candidate.id === column_id);
  return `${table?.name ?? table_id}[${column?.name ?? column_id}]`;
}

/** The first `relationship-N` ID that no relationship uses. */
function next_relationship_id(relationships: readonly TableRelationship[]): string {
  const ids = new Set(relationships.map((relationship) => relationship.id));
  let index = 1;
  while (ids.has(`relationship-${index}`)) index += 1;
  return `relationship-${index}`;
}

/**
 * The data model panel. A form edits one relationship: the data (many) side
 * names the column that repeats keys, the lookup (one) side the column that
 * holds each key once, as in Excel's Create Relationship dialog. Its Active
 * box is Excel's: filters follow an inactive relationship only where a
 * measure's `USERELATIONSHIP` turns it on.
 */
export function relationshipPanel(grid: Grid, icons?: IconOverrides): GridPanel {
  return {
    title: "Data Model",
    render(body) {
      const tables_section = panelSection("Tables");
      const table_list = panelRows("Tables");
      tables_section.append(table_list);

      // Excel's Mark as Date Table: a table's date column, or none.
      const date_form = h("form", "sheetwrite-panel-form");
      const date_column = panelField("Date column", dropdown([], ""), "date-column");
      date_form.append(
        date_column.element,
        panelNote(
          "Filters on a date table's date column, such as a year to date, replace the table's other filters.",
        ),
        panelActions(panelSubmit("Save", "save-date-table")),
      );
      let marking: string | undefined;

      const list_section = panelSection("Relationships");
      const empty = panelNote("No relationships yet. Pick two tables and their key columns below.");
      const entries = panelRows("Relationships");
      list_section.append(empty, entries);

      const editor_section = panelSection("Relationship");
      const form = h("form", "sheetwrite-panel-form");
      const from_table = panelField("Data table", dropdown([], ""), "from-table");
      const from_column = panelField("Key column", dropdown([], ""), "from-column");
      const to_table = panelField("Lookup table", dropdown([], ""), "to-table");
      const to_column = panelField("Key column", dropdown([], ""), "to-column");
      const active = panelCheckbox("Active", true, "relationship-active");
      const save = panelSubmit("Save", "save-relationship");
      let editing: string | undefined;

      const tables = (): ModelTableEntry[] => modelTableEntries(grid.store.getWorkbook());
      const relationships = (): TableRelationship[] =>
        grid.store.getWorkbook().dataModel?.relationships ?? [];
      const date_tables = (): TableColumnRef[] =>
        grid.store.getWorkbook().dataModel?.dateTables ?? [];

      /** Fill a column picker from the table that `table` selects, keeping a valid choice. */
      const fill_columns = (table: Dropdown, column: Dropdown): void => {
        const chosen = tables().find((candidate) => candidate.id === table.value);
        column.setOptions(
          (chosen?.columns ?? []).map((entry): [string, string] => [entry.id, entry.name]),
        );
      };

      const fill_tables = (): void => {
        const options = tables().map((table): [string, string] => [
          table.id,
          modelTableLabel(table),
        ]);
        for (const picker of [from_table.control, to_table.control]) picker.setOptions(options);
        if (to_table.control.value === from_table.control.value && options[1] !== undefined) {
          to_table.control.value = options[1][0];
        }
        fill_columns(from_table.control, from_column.control);
        fill_columns(to_table.control, to_column.control);
      };

      const edit = (relationship: TableRelationship | undefined): void => {
        editing = relationship?.id;
        active.box.checked = relationship?.active !== false;
        draw();
        if (relationship !== undefined) {
          from_table.control.value = relationship.from.table;
          fill_columns(from_table.control, from_column.control);
          from_column.control.value = relationship.from.column;
          to_table.control.value = relationship.to.table;
          fill_columns(to_table.control, to_column.control);
          to_column.control.value = relationship.to.column;
        }
        to_column.setError(null);
        from_table.control.focus();
      };

      from_table.control.addEventListener("change", () =>
        fill_columns(from_table.control, from_column.control),
      );
      to_table.control.addEventListener("change", () =>
        fill_columns(to_table.control, to_column.control),
      );
      form.append(
        from_table.element,
        from_column.element,
        to_table.element,
        to_column.element,
        active.element,
        panelActions(
          save,
          panelButton("New relationship", () => edit(undefined), "new-relationship"),
        ),
      );
      editor_section.append(form);
      body.append(tables_section, list_section, editor_section);

      // The relationship being edited is the selected row, and the form
      // opens inside it; a new relationship's form is its own section's.
      const draw = (): void => {
        const workbook_tables = tables();
        table_list.replaceChildren(
          ...workbook_tables.map((table) => {
            const mark = date_tables().find((candidate) => candidate.table === table.id);
            const marked_column = table.columns.find((column) => column.id === mark?.column);
            const row = panelRow({
              lead: iconNode(table.stored ? "dataModel" : "table", icons),
              name: table.name,
              detail: [
                ...modelTableDetail(grid.store, table),
                ...(marked_column ? [`Date table by ${marked_column.name}`] : []),
              ].join(" · "),
              pick: {
                label: `Date table settings of ${table.name}`,
                run: () => {
                  marking = table.id;
                  draw();
                  date_column.control.value = marked_column?.id ?? "";
                  date_column.setError(null);
                  date_column.control.focus();
                },
              },
            });
            // A redraw keeps the column being chosen; opening the row shows the mark.
            if (table.id === marking) {
              date_column.control.setOptions([
                ["", "Not a date table"],
                ...table.columns.map((column): [string, string] => [column.id, column.name]),
              ]);
              row.setAttribute("aria-selected", "true");
              row.append(h("div", "sheetwrite-list-editor", date_form));
            }
            return row;
          }),
        );

        const engine = storeEngine(grid.store);
        editor_section.append(form);
        editor_section.hidden = false;
        entries.replaceChildren();
        empty.hidden = relationships().length > 0;
        for (const relationship of relationships()) {
          const label = `${column_label(workbook_tables, relationship.from.table, relationship.from.column)} → ${column_label(workbook_tables, relationship.to.table, relationship.to.column)}`;
          const remove = (): void => {
            const result = grid.applyTransaction({
              patches: [{ op: "removeRelationship", id: relationship.id }],
            });
            to_column.setError(rejectionMessage(result));
          };
          const workbook = grid.store.getWorkbook();
          const checked = [relationship.from.table, relationship.to.table].every((id) =>
            modelRowsLoaded(grid.store, workbook, id),
          );
          const status = status_text(
            (checked ? engine?.getRelationshipStatus(relationship.id) : undefined) ?? {
              status: "unavailable",
            },
          );
          const row = panelRow({
            lead: iconNode("relationships", icons),
            name: label,
            detail: relationship.active === false ? `Inactive · ${status}` : status,
            pick: { label: `Edit ${label}`, run: () => edit(relationship) },
            end: [panelIconButton("delete", `Delete ${label}`, remove, icons)],
          });
          if (relationship.id === editing) {
            row.setAttribute("aria-selected", "true");
            row.append(h("div", "sheetwrite-list-editor", form));
            editor_section.hidden = true;
          }
          entries.append(row);
        }
        fill_tables();
      };

      form.addEventListener("submit", (event) => {
        event.preventDefault();
        const relationship: TableRelationship = {
          id: editing ?? next_relationship_id(relationships()),
          from: { table: from_table.control.value, column: from_column.control.value },
          to: { table: to_table.control.value, column: to_column.control.value },
          ...(active.box.checked ? {} : { active: false }),
        };
        if (relationship.from.table === relationship.to.table) {
          to_column.setError("Choose two different tables.");
          return;
        }

        // As in Excel, the panel does not keep a relationship whose keys
        // cannot resolve; the API admits one, because cells change later. The
        // keys are checked before the commit, so a refused one leaves no trace.
        // A stored table's keys wait for its rows, as keys wait for the engine.
        const workbook = grid.store.getWorkbook();
        const checkable = [relationship.from.table, relationship.to.table].every((id) =>
          modelRowsLoaded(grid.store, workbook, id),
        );
        const status = checkable
          ? storeEngine(grid.store)?.getRelationshipKeyStatus(relationship)
          : undefined;
        if (status !== undefined && status.status !== "ok" && status.status !== "unavailable") {
          to_column.setError(status_text(status));
          return;
        }

        const patch: DocumentOp = { op: "setRelationship", relationship };
        const message = rejectionMessage(grid.applyTransaction({ patches: [patch] }));
        if (message !== null) {
          to_column.setError(
            "Two tables can have only one active relationship, and active relationships can't form a loop.",
          );
          return;
        }

        to_column.setError(null);
        editing = relationship.id;
      });

      date_form.addEventListener("submit", (event) => {
        event.preventDefault();
        const table = marking;
        if (table === undefined) return;
        const column = date_column.control.value;
        // As Excel's Mark as Date Table does, the panel keeps only a column
        // of dates, each once; the API keeps any, because cells change later.
        const status =
          column === ""
            ? "ok"
            : (storeEngine(grid.store)?.dateColumnStatus({ table, column }) ?? "unavailable");
        if (status !== "ok" && status !== "unavailable") {
          date_column.setError(DATE_COLUMN_PROBLEMS[status]);
          return;
        }
        const marked = date_tables().some((candidate) => candidate.table === table);
        const patch: DocumentOp | null =
          column !== ""
            ? { op: "setDateTable", dateTable: { table, column } }
            : marked
              ? { op: "removeDateTable", table }
              : null;
        const message =
          patch === null ? null : rejectionMessage(grid.applyTransaction({ patches: [patch] }));
        date_column.setError(message);
        if (message === null) marking = undefined;
        draw();
      });

      draw();
      return grid.on("change", draw);
    },
  };
}
