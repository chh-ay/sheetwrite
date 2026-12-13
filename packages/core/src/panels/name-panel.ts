import { colToA1 } from "../a1.js";
import { isExcelName } from "../defined-name.js";
import { h } from "../dom.js";
import { dropdown } from "../dropdown.js";
import { iconNode } from "../icons/resolve.js";
import { formulaNameKey } from "../name-key.js";
import type { Range } from "../types/coordinates.js";
import type { DocumentOp, NamedRangeSnapshot } from "../types/document.js";
import type { Grid, GridPanel, IconOverrides } from "../types/grid.js";
import { selectionRange } from "./chart-model.js";
import {
  panelActions,
  panelButton as button,
  panelField,
  panelIconButton,
  panelNote,
  panelRow,
  panelRows,
  panelSection,
  panelSubmit,
  panelTextInput as text_input,
  rejectionMessage,
} from "./panel-dom.js";

/** Names list A to Z ignoring letter case and accents, as Excel's Name Manager lists them. */
const NAME_ORDER = new Intl.Collator(undefined, { sensitivity: "base" });

function absolute_formula(grid: Grid, range: Range): string {
  const sheet = grid.store.getWorkbook().sheets.find((sheet) => sheet.id === range.sheet);
  if (sheet === undefined) return "=#REF!";
  const start = `$${colToA1(range.start.col)}$${range.start.row + 1}`;
  const end = `$${colToA1(range.end.col)}$${range.end.row + 1}`;
  return `='${sheet.name.replaceAll("'", "''")}'!${start}:${end}`;
}

/**
 * The Name Manager panel. With `define`, Refers to starts with the selection
 * as an absolute reference. Changes use document transactions, so undo and
 * sync apply to them.
 */
export function namePanel(grid: Grid, define = false, icons?: IconOverrides): GridPanel {
  return {
    title: "Name Manager",
    render(body) {
      const list = panelSection("Defined names");
      const empty = panelNote("No names yet. Name a cell, a range or a formula below.");
      const entries = panelRows("Defined names");
      list.append(empty, entries);
      const editor = panelSection("Define name");
      const form = h("form", "sheetwrite-panel-form");
      const name = panelField("Name", text_input(), "defined-name");
      const scope = panelField("Scope", dropdown([], ""), "name-scope");
      const formula = panelField("Refers to", text_input(), "name-formula");
      let editing: NamedRangeSnapshot | undefined;

      const reset = (): void => {
        editing = undefined;
        name.control.value = "";
        scope.control.value = "";
        formula.control.value = "=";
        formula.setError(null);
        draw();
        name.control.focus();
      };
      const save = panelSubmit("Save", "save-name");
      const note = panelNote(
        "References without $ signs are relative to cell A1. A name can hold a LAMBDA that calls itself up to 64 levels deep.",
      );
      form.append(
        name.element,
        scope.element,
        formula.element,
        note,
        panelActions(save, button("New name", reset)),
      );
      editor.append(form);
      body.append(list, editor);

      // The name being edited is the selected row, and the form opens inside
      // it; a new name's form is the Define name section's.
      const draw = (): void => {
        const workbook = grid.store.getWorkbook();
        scope.control.setOptions([
          ["", "Workbook"],
          ...workbook.sheets.map((sheet): [string, string] => [sheet.id, sheet.name]),
        ]);
        editor.append(form);
        editor.hidden = false;
        entries.replaceChildren();
        empty.hidden = (workbook.namedRanges?.length ?? 0) > 0;
        // `namedRanges` keeps the order names were defined in, and an undone
        // removal defines its name again: sorted, a name keeps its row.
        // The workbook's definition of a name comes before a sheet's.
        const tab_of = (definition: NamedRangeSnapshot): number =>
          workbook.sheets.findIndex((sheet) => sheet.id === definition.scope);
        const listed = [...(workbook.namedRanges ?? [])].sort(
          (left, right) =>
            NAME_ORDER.compare(left.name, right.name) || tab_of(left) - tab_of(right),
        );
        for (const definition of listed) {
          const scope_label =
            definition.scope === undefined
              ? "Workbook"
              : (workbook.sheets.find((sheet) => sheet.id === definition.scope)?.name ??
                definition.scope);
          const label = `${definition.name} (${scope_label})`;
          const definition_source =
            definition.range === undefined
              ? definition.formula
              : absolute_formula(grid, definition.range);
          const edit = (): void => {
            editing = definition;
            name.control.value = definition.name;
            scope.control.value = definition.scope ?? "";
            formula.control.value = definition_source;
            formula.setError(null);
            draw();
            name.control.focus();
          };
          const remove = (): void => {
            const result = grid.applyTransaction({
              patches: [
                {
                  op: "removeNamedRange",
                  name: definition.name,
                  ...(definition.scope === undefined ? {} : { scope: definition.scope }),
                },
              ],
            });
            formula.setError(rejectionMessage(result));
          };
          const row = panelRow({
            lead: iconNode("defineName", icons),
            name: definition.name,
            detail: `${scope_label} · ${definition_source}`,
            pick: { label: `Edit ${label}`, run: edit },
            end: [panelIconButton("delete", `Delete ${label}`, remove, icons)],
          });
          if (
            editing !== undefined &&
            formulaNameKey(editing.name) === formulaNameKey(definition.name) &&
            editing.scope === definition.scope
          ) {
            row.setAttribute("aria-selected", "true");
            row.append(h("div", "sheetwrite-list-editor", form));
            editor.hidden = true;
          }
          entries.append(row);
        }
      };
      form.addEventListener("submit", (event) => {
        event.preventDefault();
        const next_name = name.control.value.trim();
        const next_scope = scope.control.value || undefined;
        const source = formula.control.value.trim();
        if (next_name === "" || source === "" || source === "=") {
          formula.setError("Enter a name and a formula or reference.");
          return;
        }
        const same_identity = (definition: NamedRangeSnapshot): boolean =>
          formulaNameKey(definition.name) === formulaNameKey(next_name) &&
          definition.scope === next_scope;
        // A new name follows Excel's rule; a name an older document kept
        // (such as `R`) can still be edited under its own name.
        if (!isExcelName(next_name) && (editing === undefined || !same_identity(editing))) {
          formula.setError("The name that you entered is not valid.");
          return;
        }
        const collision = grid.store.getWorkbook().namedRanges?.find(same_identity);
        if (collision !== undefined && (editing === undefined || !same_identity(editing))) {
          formula.setError("A name already exists in this scope. Edit that name instead.");
          return;
        }
        const definition: NamedRangeSnapshot = {
          name: next_name,
          ...(next_scope === undefined ? {} : { scope: next_scope }),
          formula: source.startsWith("=") ? source : `=${source}`,
        };
        const patches: DocumentOp[] = [];
        if (editing !== undefined && !same_identity(editing)) {
          patches.push({
            op: "removeNamedRange",
            name: editing.name,
            ...(editing.scope === undefined ? {} : { scope: editing.scope }),
          });
        }
        patches.push({ op: "setNamedRange", namedRange: definition });
        const message = rejectionMessage(grid.applyTransaction({ patches }));
        formula.setError(message);
        if (message === null) editing = definition;
      });
      draw();
      const range = define
        ? selectionRange(grid.getSelection(), grid.store.getWorkbook().sheets)
        : null;
      formula.control.value = range === null ? "=" : absolute_formula(grid, range);
      return grid.on("change", draw);
    },
  };
}
