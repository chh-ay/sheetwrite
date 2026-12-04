// The data parts of Excel's Create PivotTable dialog, around the ribbon's
// "Choose where to place" choices: "Choose the data that you want to
// analyze" with its Table/Range box or "Use this workbook's Data Model", and
// "Add this data to the Data Model". The box starts filled the way Excel
// fills it (`pivotSourceText`).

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
  const label = document.createElement("label");
  label.className = "sheetwrite-choice";
  label.append(input, text);
  fieldset.appendChild(label);
  return input;
}

function radio(group: string, checked: boolean): HTMLInputElement {
  const input = document.createElement("input");
  input.type = "radio";
  input.className = "sheetwrite-radio";
  input.name = group;
  input.checked = checked;
  return input;
}

/** Builds the source parts of the dialog for `grid`; `group` names its radio set. */
export function pivotInsertForm(grid: Grid, group: string): PivotInsertForm {
  const data = document.createElement("fieldset");
  data.className = "sheetwrite-ribbon-choices";
  const legend = document.createElement("legend");
  legend.textContent = "Choose the data that you want to analyze";
  data.appendChild(legend);

  const range_choice = choice_row(data, "Select a table or range", radio(group, true));
  const box = document.createElement("label");
  box.textContent = "Table/Range";
  const field = document.createElement("input");
  field.className = "sheetwrite-input";
  field.autocomplete = "off";
  field.spellcheck = false;
  field.value = pivotSourceText(grid);
  box.appendChild(field);
  data.appendChild(box);

  const has_tables = grid.store
    .getWorkbook()
    .sheets.some((sheet) => (sheet.tables?.length ?? 0) > 0);
  const model_choice = choice_row(data, "Use this workbook's Data Model", radio(group, false));
  model_choice.disabled = !has_tables;

  const model = document.createElement("fieldset");
  model.className = "sheetwrite-ribbon-choices";
  const model_legend = document.createElement("legend");
  model_legend.textContent = "Choose whether you want to analyze multiple tables";
  model.appendChild(model_legend);
  const add_to_model = document.createElement("input");
  add_to_model.type = "checkbox";
  add_to_model.className = "sheetwrite-check";
  choice_row(model, "Add this data to the Data Model", add_to_model);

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
