// The data parts of Excel's Create PivotTable dialog, around the ribbon's
// "Choose where to place" choices: "Choose the data that you want to
// analyze" with its Table/Range box or "Use this workbook's Data Model", and
// "Add this data to the Data Model". The box starts filled the way Excel
// fills it (`pivotSourceText`).

import { h } from "../dom.js";
import { pivotSourceText, type PivotSourceChoice } from "../panels/pivot-source.js";
import type { Grid } from "../types/grid.js";
import { focusInSurface } from "./ribbon-popup.js";

/** The source choices of one open dialog. */
export interface PivotInsertForm {
  /** "Choose the data that you want to analyze", first in the dialog. */
  readonly data: HTMLFieldSetElement;
  /** "Choose whether you want to analyze multiple tables", last before OK. */
  readonly model: HTMLFieldSetElement;
  /** The Table/Range box, which takes focus back after a source error. */
  readonly sourceField: HTMLInputElement;
  /** What the dialog chose to analyze now. */
  choice(): PivotSourceChoice;
}

function choice_row(
  fieldset: HTMLFieldSetElement,
  text: string,
  input: HTMLInputElement,
): HTMLInputElement {
  fieldset.append(h("label", "sheetwrite-choice", input, text));
  return input;
}

function radio(group: string, checked: boolean): HTMLInputElement {
  return h("input", { type: "radio", class: "sheetwrite-radio", name: group, checked });
}

/** Builds the source parts of the dialog for `grid`; `group` names its radio set. */
export function pivotInsertForm(grid: Grid, group: string): PivotInsertForm {
  const data = h(
    "fieldset",
    "sheetwrite-ribbon-choices",
    h("legend", null, "Choose the data that you want to analyze"),
  );

  const range_choice = choice_row(data, "Select a table or range", radio(group, true));
  const field = h("input", {
    class: "sheetwrite-input",
    autocomplete: "off",
    spellcheck: false,
    value: pivotSourceText(grid),
  });
  data.append(h("label", null, "Table/Range", field));

  const workbook = grid.store.getWorkbook();
  const has_tables =
    workbook.sheets.some((sheet) => (sheet.tables?.length ?? 0) > 0) ||
    (workbook.dataModel?.storedTables?.length ?? 0) > 0;
  const model_choice = choice_row(data, "Use this workbook's Data Model", radio(group, false));
  model_choice.disabled = !has_tables;

  const model = h(
    "fieldset",
    "sheetwrite-ribbon-choices",
    h("legend", null, "Choose whether you want to analyze multiple tables"),
  );
  const add_to_model = choice_row(
    model,
    "Add this data to the Data Model",
    h("input", { type: "checkbox", class: "sheetwrite-check" }),
  );

  // As in Excel, a model source is already in the Data Model.
  const pick = (): void => {
    field.disabled = !range_choice.checked;
    add_to_model.disabled = model_choice.checked;
    if (range_choice.checked) focusInSurface(data, field);
  };
  range_choice.addEventListener("change", pick);
  model_choice.addEventListener("change", pick);

  return {
    data,
    model,
    sourceField: field,
    choice: () => ({
      data: model_choice.checked ? { kind: "model" } : { kind: "range", text: field.value },
      addToDataModel: add_to_model.checked && !model_choice.checked,
    }),
  };
}
