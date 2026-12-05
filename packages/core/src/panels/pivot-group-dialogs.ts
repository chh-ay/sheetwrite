// Excel's Grouping, Insert Calculated Field and Sort (field) dialogs. Part of
// the pivot dialogs' chunk: pivot-dialogs.ts re-exports them, and the grid
// loads that chunk on first use (pivot-dialog-host.ts). Each change is one
// undo step through the public Grid API.
// https://support.microsoft.com/en-us/office/group-or-ungroup-data-in-a-pivottable-c9d1ddd0-6580-47d1-82bc-c84a5a340725
// https://support.microsoft.com/en-us/office/calculate-values-in-a-pivottable-11f41417-da80-435c-a5c6-b0185e59da77
// https://support.microsoft.com/en-us/office/sort-data-in-a-pivottable-or-pivotchart-e41f7107-b92d-44ef-861f-24430830450a

import {
  dialogCheckbox,
  dialogField,
  dialogListbox,
  dialogRadios,
  dialogTextBox,
} from "../dialog-fields.js";
import { alertDialog, openDialog } from "../dialog.js";
import { dropdown } from "../dropdown.js";
import { parseGeneralNumber, shortDateFormat } from "../general-entry.js";
import { numberFormatDateKind } from "../number-format-kind.js";
import { formatNumber } from "../number-format.js";
import { storeEngine } from "../store/engine-registry.js";
import type { CellScalar } from "../types/cell.js";
import type { SheetId } from "../types/coordinates.js";
import type { Grid } from "../types/grid.js";
import type { PivotDateGroupBy, PivotDefinition } from "../types/pivot.js";
import {
  commitPivot,
  dialogGroup,
  measureNames,
  OK_CANCEL,
  type PivotContext,
  pivotContextOf,
  refusalOf,
  statusLine,
} from "./pivot-dialog-kit.js";
import { MAX_PIVOT_NAME, pivotFieldName, valueCaption } from "./pivot-dialog-model.js";
import {
  CALCULATED_NAME_TAKEN,
  DATE_PARTS,
  type FieldSort,
  fieldSortOf,
  formulaFieldName,
  groupOf,
  sourceFieldOf,
  withCalculatedField,
  withDateGroups,
  withFieldSort,
  withNumberGroups,
  withoutCalculatedField,
} from "./pivot-group-model.js";
import { pivotFieldItems } from "./pivot-items.js";
import { updatePivot } from "./pivot-update.js";

const GROUPING = "Grouping";
/** Excel's refusal of a field it cannot group by dates or numbers. */
const CANNOT_GROUP = "Cannot group that selection.";
/** Excel's refusal of an end before the start. */
const END_BEFORE_START = "The ending value must be greater than the starting value.";
/** Excel's refusal of a By or number of days that is not a positive number. */
const BAD_BY = "Enter a number greater than 0.";
/** The longest typed number or date the boxes take. */
const MAX_NUMBER_TEXT = 40;

/** Whether field `field` of `pivot`, on its axis, shows dates: its output number format is a date's. */
function shows_dates(grid: Grid, pivot: PivotDefinition, field: number): boolean {
  const group = groupOf(pivot, field);
  if (group !== undefined && "dates" in group) return true;
  const formats = storeEngine(grid.store)?.pivotAxisFormats(pivot);
  const level = pivot.rows.indexOf(field);
  const format = level >= 0 ? formats?.rows[level] : formats?.columns[pivot.columns.indexOf(field)];
  return numberFormatDateKind(format) === "date";
}

/** The smallest and largest number among `items`, or null when there is none. */
function number_bounds(items: readonly CellScalar[]): { min: number; max: number } | null {
  let min = Number.POSITIVE_INFINITY;
  let max = Number.NEGATIVE_INFINITY;
  for (const item of items) {
    if (typeof item !== "number") continue;
    min = Math.min(min, item);
    max = Math.max(max, item);
  }
  return min <= max ? { min, max } : null;
}

/** A checked "Auto" box beside a value box, as the Grouping dialog's Starting at and Ending at. */
function auto_bound(label: string, shown: string, auto: boolean) {
  const box = dialogCheckbox(label, auto);
  const field = dialogTextBox(shown, MAX_NUMBER_TEXT) as HTMLInputElement;
  field.setAttribute("aria-label", label.replace(/:$/, ""));
  field.disabled = auto;
  box.input.addEventListener("change", () => {
    field.disabled = box.input.checked;
  });
  const row = document.createElement("div");
  row.className = "sheetwrite-dialog-row";
  row.append(box.wrapper, field);
  return { row, box: box.input, field };
}

/**
 * Excel's Grouping dialog for row or column field `field` of pivot `id`: for
 * dates, Starting at, Ending at, the parts to group By and a number of
 * days; for numbers, Starting at, Ending at and By. The values Auto
 * leaves out are the field's first and last. A text field cannot be
 * grouped this way, as Excel says.
 */
export async function openGrouping(
  grid: Grid,
  sheet: SheetId,
  id: string,
  field: number,
): Promise<void> {
  const context = pivotContextOf(grid, sheet, id);
  if (context === null) return;
  const { pivot, headers } = context;
  const source = sourceFieldOf(pivot, field);
  const bounds = number_bounds(pivotFieldItems(grid, pivot, source));
  if (bounds === null) {
    await alertDialog(context.host, { title: GROUPING, message: CANNOT_GROUP });
    return;
  }
  const dates = shows_dates(grid, pivot, field);
  const existing = (pivot.groups ?? []).filter(
    (group) => group.field === source && !("items" in group),
  );
  const first = existing[0];
  const rule =
    first !== undefined && "dates" in first
      ? first.dates
      : first !== undefined && "numbers" in first
        ? first.numbers
        : undefined;
  const date_format = shortDateFormat();
  const show = (value: number): string =>
    dates ? formatNumber(value, date_format) : String(value);
  const read = (text: string): number | null => {
    const parsed = parseGeneralNumber(text.trim());
    return parsed === null ? null : parsed.value;
  };

  const body = document.createElement("div");
  body.className = "sheetwrite-dialog-section";
  const start = auto_bound(
    "Starting at:",
    show(rule?.start ?? bounds.min),
    rule?.start === undefined,
  );
  const end = auto_bound("Ending at:", show(rule?.end ?? bounds.max), rule?.end === undefined);
  body.append(dialogGroup("Auto", [start.row, end.row]));

  const status = statusLine();
  let read_by: () => { parts?: PivotDateGroupBy[]; days?: number; by?: number } | string;
  if (dates) {
    const chosen = new Set(existing.flatMap((group) => ("dates" in group ? [group.dates.by] : [])));
    if (chosen.size === 0) chosen.add("months");
    const days_value = existing.flatMap((group) =>
      "dates" in group && group.dates.days !== undefined ? [group.dates.days] : [],
    )[0];
    const checks = DATE_PARTS.map(([part, label]) => ({
      part,
      ...dialogCheckbox(label, chosen.has(part)),
    }));
    const days = dialogTextBox(String(days_value ?? 1), 4) as HTMLInputElement;
    days.inputMode = "numeric";
    const days_only = (): boolean =>
      checks.every((check) => check.input.checked === (check.part === "days"));
    const enable = (): void => {
      days.disabled = !days_only();
    };
    for (const check of checks) check.input.addEventListener("change", enable);
    enable();
    const list = document.createElement("div");
    list.className = "sheetwrite-dialog-choices";
    list.setAttribute("role", "group");
    list.setAttribute("aria-label", "By");
    list.append(...checks.map((check) => check.wrapper));
    body.append(dialogGroup("By", [list, dialogField("Number of days:", days)]));
    read_by = () => {
      const parts = checks.filter((check) => check.input.checked).map((check) => check.part);
      if (parts.length === 0) return "You must select at least one grouping type.";
      if (!days_only()) return { parts };
      const count = Number(days.value.trim());
      if (!Number.isInteger(count) || count < 1 || count > 32_767) return BAD_BY;
      return { parts, days: count };
    };
  } else {
    const by_value =
      rule !== undefined && "by" in rule && typeof rule.by === "number" ? rule.by : 10;
    const by = dialogTextBox(String(by_value), MAX_NUMBER_TEXT) as HTMLInputElement;
    by.inputMode = "decimal";
    body.append(dialogField("By:", by));
    read_by = () => {
      const value = read(by.value);
      return value === null || value <= 0 ? BAD_BY : { by: value };
    };
  }
  body.append(status);

  let next: PivotDefinition | null = null;
  const dialog = openDialog(context.host, {
    title: GROUPING,
    size: "small",
    body,
    buttons: OK_CANCEL,
    cancel: "cancel",
    accept: () => {
      const start_value = start.box.checked ? undefined : read(start.field.value);
      const end_value = end.box.checked ? undefined : read(end.field.value);
      const by = read_by();
      let problem: string | null = null;
      if (start_value === null || end_value === null) problem = CANNOT_GROUP;
      else if ((start_value ?? bounds.min) >= (end_value ?? bounds.max)) problem = END_BEFORE_START;
      else if (typeof by === "string") problem = by;
      status.textContent = problem ?? "";
      if (problem !== null || typeof by === "string") return false;
      const range = {
        ...(start_value === undefined || start_value === null ? {} : { start: start_value }),
        ...(end_value === undefined || end_value === null ? {} : { end: end_value }),
      };
      next =
        by.parts !== undefined
          ? withDateGroups(
              pivot,
              field,
              { parts: by.parts, ...(by.days === undefined ? {} : { days: by.days }), ...range },
              headers,
            )
          : withNumberGroups(pivot, field, { by: by.by ?? 1, ...range });
      return true;
    },
  });
  if ((await dialog.result) !== "ok" || next === null) return;
  await commitPivot(context, next, GROUPING);
}

const CALCULATED_FIELD = "Insert Calculated Field";
/** Excel's first name for a new calculated field: Field1, Field2, … */
const NEW_FIELD = "Field";
/** Excel's formula for a new calculated field. */
const NEW_FORMULA = "= 0";
/** The longest formula a calculated field takes, as the definition's limit. */
const MAX_FORMULA = 8_192;

/** The next "FieldN" no field and no calculated field of `context` has. */
function next_field_name(context: PivotContext, pivot: PivotDefinition): string {
  const taken = new Set(
    [...context.headers, ...(pivot.calculatedFields ?? []).map((field) => field.name)].map((name) =>
      name.toLowerCase(),
    ),
  );
  for (let n = 1; ; n++) {
    if (!taken.has(`${NEW_FIELD}${n}`.toLowerCase())) return `${NEW_FIELD}${n}`;
  }
}

/**
 * Excel's Insert Calculated Field: Name (a new name, or an existing
 * calculated field's), Formula, and the Fields list whose Insert Field puts
 * a field's name in the formula. Add (Modify for an existing name) and
 * Delete apply at once, each one undo step, and the dialog stays open; OK
 * adds or modifies, then closes.
 */
export async function openCalculatedField(grid: Grid, sheet: SheetId, id: string): Promise<void> {
  const context = pivotContextOf(grid, sheet, id);
  if (context === null) return;
  let pivot = context.pivot;
  const current = (): PivotDefinition =>
    grid.getPivots(sheet).find((candidate) => candidate.id === id) ?? pivot;
  const existing = (name: string) =>
    (pivot.calculatedFields ?? []).find(
      (field) => field.name.toLowerCase() === name.trim().toLowerCase(),
    );

  const body = document.createElement("div");
  body.className = "sheetwrite-dialog-section";
  const name = dialogTextBox(next_field_name(context, pivot), MAX_PIVOT_NAME) as HTMLInputElement;
  name.spellcheck = false;
  const names = document.createElement("datalist");
  names.id = `sheetwrite-calculated-fields-${sheet}-${id}`;
  name.setAttribute("list", names.id);
  const formula = dialogTextBox(NEW_FORMULA, MAX_FORMULA) as HTMLInputElement;
  formula.spellcheck = false;
  const add = document.createElement("button");
  add.type = "button";
  add.className = "sheetwrite-button";
  const remove = document.createElement("button");
  remove.type = "button";
  remove.className = "sheetwrite-button";
  remove.textContent = "Delete";

  let field_value = context.headers[0] ?? "";
  const fields = dialogListbox(
    `sheetwrite-calculated-field-list-${sheet}-${id}`,
    "Fields:",
    context.headers.map((header) => [header, header] as const),
    field_value,
    (value) => {
      field_value = value;
    },
  );
  fields.list.style.setProperty("--sheetwrite-rows", String(Math.min(8, context.headers.length)));
  const insert = document.createElement("button");
  insert.type = "button";
  insert.className = "sheetwrite-button";
  insert.textContent = "Insert Field";
  const insert_field = (): void => {
    if (field_value === "") return;
    const text = formulaFieldName(field_value);
    const at = formula.selectionStart ?? formula.value.length;
    const until = formula.selectionEnd ?? at;
    formula.value = `${formula.value.slice(0, at)}${text}${formula.value.slice(until)}`;
    formula.focus();
    formula.setSelectionRange(at + text.length, at + text.length);
  };
  insert.addEventListener("click", insert_field);
  fields.list.addEventListener("dblclick", insert_field);

  const status = statusLine();
  const refresh = (): void => {
    const match = existing(name.value);
    add.textContent = match === undefined ? "Add" : "Modify";
    remove.disabled = match === undefined;
    names.replaceChildren(
      ...(pivot.calculatedFields ?? []).map((field) => {
        const option = document.createElement("option");
        option.value = field.name;
        return option;
      }),
    );
  };
  name.addEventListener("input", () => {
    const match = existing(name.value);
    if (match !== undefined) formula.value = match.formula;
    refresh();
  });
  refresh();

  const name_row = document.createElement("div");
  name_row.className = "sheetwrite-dialog-row";
  name_row.append(dialogField("Name:", name), add, remove);
  const field_row = document.createElement("div");
  field_row.className = "sheetwrite-dialog-row";
  field_row.append(fields.element, insert);
  body.append(name_row, names, dialogField("Formula:", formula), field_row, status);

  /** Apply `next`, or show why the pivot refused it; returns whether it applied. */
  const apply = (next: PivotDefinition): boolean => {
    const problem = refusalOf(updatePivot(grid, sheet, next));
    status.textContent = problem ?? "";
    if (problem !== null) return false;
    pivot = current();
    return true;
  };
  /** Add or Modify the typed field; returns whether the dialog may close. */
  const add_or_modify = (): boolean => {
    const typed = name.value.trim();
    const text = formula.value.trim();
    const taken = context.headers.some((header) => header.toLowerCase() === typed.toLowerCase());
    const problem =
      typed === ""
        ? "Enter a name for the field."
        : taken
          ? CALCULATED_NAME_TAKEN
          : text === ""
            ? "Enter a formula."
            : null;
    status.textContent = problem ?? "";
    if (problem !== null) return false;
    const match = existing(typed);
    if (match !== undefined && match.formula === text) return true;
    return apply(withCalculatedField(pivot, typed, text.startsWith("=") ? text : `= ${text}`));
  };
  add.addEventListener("click", () => {
    if (add_or_modify()) refresh();
  });
  remove.addEventListener("click", () => {
    const match = existing(name.value);
    if (match === undefined || !apply(withoutCalculatedField(pivot, match.name))) return;
    name.value = next_field_name(context, pivot);
    formula.value = NEW_FORMULA;
    refresh();
  });

  const dialog = openDialog(context.host, {
    title: CALCULATED_FIELD,
    size: "medium",
    body,
    buttons: [
      { label: "OK", value: "ok", default: true },
      { label: "Close", value: "cancel" },
    ],
    cancel: "cancel",
    initialFocus: name,
    accept: () => add_or_modify(),
  });
  name.select();
  await dialog.result;
}

/** Excel's Sort (field) dialog title: "Sort (Region)". */
const sort_title = (name: string): string => `Sort (${name})`;

/**
 * Excel's Sort (field) dialog for row or column field `field` on `axis`:
 * Manual, or Ascending or Descending by the field's labels or a value
 * field. `column` names the other axis's items whose values sort the field,
 * as a value cell's More Sort Options keeps them; absent sorts by the
 * Grand Total.
 */
export async function openFieldSort(
  grid: Grid,
  sheet: SheetId,
  id: string,
  axis: "rows" | "columns",
  field: number,
  column?: readonly CellScalar[],
): Promise<void> {
  const context = pivotContextOf(grid, sheet, id);
  if (context === null) return;
  const { pivot, headers } = context;
  const caption = pivotFieldName(pivot, headers, field);
  const measures = measureNames(grid);
  const by_entries = [
    [String("labels"), caption] as const,
    ...pivot.values.map(
      (value, index) => [String(index), valueCaption(value, headers, measures, pivot)] as const,
    ),
  ];
  const now = fieldSortOf(pivot, axis, field);
  const key = `sheetwrite-field-sort-${sheet}-${id}-${field}`;
  const options = dialogRadios(
    key,
    "Sort options",
    [
      ["manual", "Manual (you can drag items to rearrange them)"],
      ["ascending", "Ascending (A to Z) by:"],
      ["descending", "Descending (Z to A) by:"],
    ],
    now.order,
  );
  const shown_by = now.order === "manual" ? "labels" : String(now.by);
  const ascending_by = dropdown(by_entries, now.order === "ascending" ? shown_by : "labels");
  const descending_by = dropdown(by_entries, now.order === "descending" ? shown_by : "labels");
  ascending_by.setAttribute("aria-label", "Ascending by");
  descending_by.setAttribute("aria-label", "Descending by");
  // Each list sits under its order, as Excel's Sort dialog indents it.
  for (const [at, list] of [ascending_by, descending_by].entries()) {
    list.classList.add("sheetwrite-pivot-suboption");
    options.inputs[at + 1]?.parentElement?.after(list);
  }
  const summary = document.createElement("p");
  summary.className = "sheetwrite-dialog-note";
  const choice = (): FieldSort => {
    const order = options.value();
    if (order === "manual") return { order };
    const picked = (order === "ascending" ? ascending_by : descending_by).value;
    return {
      order: order === "descending" ? "descending" : "ascending",
      by: picked === "labels" ? "labels" : Number(picked),
    };
  };
  const refresh = (): void => {
    const now_choice = choice();
    ascending_by.disabled = now_choice.order !== "ascending";
    descending_by.disabled = now_choice.order !== "descending";
    summary.textContent =
      now_choice.order === "manual"
        ? `Drag items of ${caption} to show them in any order`
        : `Sort ${caption} by ${by_entries.find(([value]) => value === String(now_choice.by))?.[1] ?? caption} in ${now_choice.order} order`;
  };
  for (const input of options.inputs) input.addEventListener("change", refresh);
  ascending_by.addEventListener("change", refresh);
  descending_by.addEventListener("change", refresh);
  refresh();

  const body = document.createElement("div");
  body.className = "sheetwrite-dialog-section";
  body.append(options.group, dialogGroup("Summary", [summary]));
  const dialog = openDialog(context.host, {
    title: sort_title(caption),
    size: "medium",
    body,
    buttons: OK_CANCEL,
    cancel: "cancel",
  });
  if ((await dialog.result) !== "ok") return;
  await commitPivot(
    context,
    withFieldSort(pivot, axis, field, choice(), column),
    sort_title(caption),
  );
}
