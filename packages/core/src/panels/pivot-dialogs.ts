// Excel's pivot dialogs: Value Field Settings, Field Settings, PivotTable
// Options, Change PivotTable Data Source, Move PivotTable and Recommended
// PivotTables, and the Clear Filters command that reads the source. This
// module is a chunk of its own: the Insert and PivotTable Analyze tabs, the
// PivotTable menu and a double-click load it on first use. Every dialog
// commits one undo step through the public Grid API, with Excel's update
// options (pivot-update.ts).

import { scanColumnValues } from "../data-window-reads.js";
import {
  dialogCheckbox,
  dialogField,
  dialogListbox,
  dialogRadios,
  dialogTabs,
  dialogTextBox,
} from "../dialog-fields.js";
import { alertDialog, type DialogHost, openDialog } from "../dialog.js";
import { dropdown } from "../dropdown.js";
import { formatCellsDialog } from "../format-cells.js";
import { dialogHostOf } from "../grid-dialogs.js";
import { numberFormatDateKind } from "../number-format-kind.js";
import { PIVOT_GROUP_FIELD_BASE } from "../pivot-calculations.js";
import { nextSheetName, newSheetShape } from "../sheet-commands.js";
import { checkStylePart } from "../style-parts.js";
import type { CellScalar } from "../types/cell.js";
import type { CellAddress, SheetId } from "../types/coordinates.js";
import type { DocumentOp, SheetSnapshot } from "../types/document.js";
import type { Grid } from "../types/grid.js";
import type {
  PivotAggregation,
  PivotDefinition,
  PivotShowValues,
  PivotSource,
} from "../types/pivot.js";
import type { ApplyTransactionResult } from "../types/transaction.js";
import {
  BAD_FIELD_NAME,
  fieldNameProblem,
  fieldSettingsOf,
  MAX_PIVOT_NAME,
  pivotFieldName,
  pivotNameProblem,
  SHOW_VALUES_AS,
  type ValueFieldSettings,
  valueCaption,
  valueNameProblem,
  withFieldSettings,
  withoutFilters,
  withSource,
  withValueSettings,
} from "./pivot-dialog-model.js";
import { pivotFieldItems } from "./pivot-items.js";
import { AGGREGATION_LABELS, compareScalars, scalarLabel, sourceDataRange } from "./pivot-model.js";
import { type Recommendation, type RecommendField, recommendPivots } from "./pivot-recommend.js";
import { type PivotSourceChoice, pivotSourceText, resolvePivotSource } from "./pivot-source.js";
import { updatePivot } from "./pivot-update.js";
import { formatRangeText, parseRangeText } from "./range-text.js";

/** Where Excel puts a pivot moved to a new sheet: A3, which leaves room for filters above it. */
const NEW_SHEET_ANCHOR = { row: 2, col: 0 };

const OK_CANCEL = [
  { label: "OK", value: "ok", default: true },
  { label: "Cancel", value: "cancel" },
] as const;

/** One pivot and what its dialogs read about it. */
interface PivotContext {
  readonly grid: Grid;
  readonly host: DialogHost;
  readonly sheet: SheetId;
  readonly pivot: PivotDefinition;
  /** The source field names, by field index. */
  readonly headers: readonly string[];
}

function context_of(grid: Grid, sheet: SheetId, id: string): PivotContext | null {
  const host = dialogHostOf(grid);
  const pivot = grid.getPivots(sheet).find((candidate) => candidate.id === id);
  if (host === undefined || pivot === undefined) return null;
  const headers = grid.getPivotFields(sheet, id).map((field) => field.header);
  return { grid, host, sheet, pivot, headers };
}

function measure_name(grid: Grid): (id: string) => string {
  const measures = grid.store.getWorkbook().dataModel?.measures ?? [];
  return (id) => measures.find((measure) => measure.id === id)?.name ?? id;
}

/** An alert line under a dialog's fields, empty until a check fails. */
function status_line(): HTMLParagraphElement {
  const status = document.createElement("p");
  status.className = "sheetwrite-dialog-error";
  status.setAttribute("role", "alert");
  return status;
}

/** A read-only line such as Excel's "Source Name: Revenue". */
function source_line(label: string, value: string): HTMLElement {
  const line = document.createElement("p");
  line.className = "sheetwrite-dialog-message";
  const name = document.createElement("span");
  name.className = "sheetwrite-dialog-label";
  name.textContent = `${label}: `;
  line.append(name, value);
  return line;
}

/**
 * The reason the grid gave for not applying `result`, or null once it
 * applied. The dialogs open only on an editable grid, so a refusal is a
 * protection, a limit or an invalid definition. Kept here, so the panels'
 * DOM helpers stay in the panel chunk instead of a chunk shared with it.
 */
function refusal(result: ApplyTransactionResult): string | null {
  if (result.status === "applied") return null;
  return result.status === "rejected" ? (result.issues[0]?.message ?? NOT_APPLIED) : NOT_APPLIED;
}

const NOT_APPLIED = "The grid did not accept this change.";

/** Commit `next` and report a refusal, as the dialog's commands do. */
async function commit(context: PivotContext, next: PivotDefinition, title: string): Promise<void> {
  const message = refusal(updatePivot(context.grid, context.sheet, next));
  if (message !== null) await alertDialog(context.host, { title, message });
}

const VALUE_FIELD_SETTINGS = "Value Field Settings";

/**
 * Excel's Value Field Settings for value field `index`: its source, its
 * Custom Name, and (not for a measure, which has its own formula) the
 * Summarize Values By and Show Values As tabs, and Number Format. `draft`
 * restores what the user set before Number Format opened Format Cells,
 * which replaces this dialog.
 */
export async function openValueFieldSettings(
  grid: Grid,
  sheet: SheetId,
  id: string,
  index: number,
  draft?: ValueFieldSettings & { readonly caption: string },
): Promise<void> {
  const context = context_of(grid, sheet, id);
  const value = context?.pivot.values[index];
  if (context === null || value === undefined) return;
  const { pivot, headers } = context;
  const measures = measure_name(grid);
  const { name: _custom, ...unnamed } = value;
  const default_of = (aggregation: PivotAggregation | undefined): string =>
    valueCaption(
      "field" in unnamed
        ? { ...unnamed, aggregation: aggregation ?? unnamed.aggregation }
        : unnamed,
      headers,
      measures,
      pivot,
    );

  const body = document.createElement("div");
  body.className = "sheetwrite-dialog-section";
  const source =
    "field" in value ? pivotFieldName(pivot, headers, value.field) : measures(value.measure);
  body.append(source_line("Source Name", source));
  const name = dialogTextBox(
    draft?.caption ?? valueCaption(value, headers, measures, pivot),
    MAX_PIVOT_NAME,
  ) as HTMLInputElement;
  name.spellcheck = false;
  body.append(dialogField("Custom Name", name));

  let aggregation: PivotAggregation | undefined =
    draft?.aggregation ?? ("field" in value ? value.aggregation : undefined);
  let show_values = (): PivotShowValues | null | undefined => undefined;
  if ("field" in value) {
    const tabs = dialogTabs(`sheetwrite-value-field-${sheet}-${id}-${index}`, VALUE_FIELD_SETTINGS);
    const intro = document.createElement("p");
    intro.className = "sheetwrite-dialog-note";
    intro.textContent =
      "Choose the type of calculation that you want to use to summarize data from selected field";
    // Renaming follows the function while the name is still its default, as in Excel.
    const list = dialogListbox(
      `sheetwrite-value-field-${sheet}-${id}-${index}-summarize`,
      "Summarize value field by",
      AGGREGATION_LABELS.map(([key, label]) => [key, label] as const),
      aggregation ?? "SUM",
      (next) => {
        const choice = AGGREGATION_LABELS.find(([key]) => key === next)?.[0];
        if (name.value === default_of(aggregation)) name.value = default_of(choice);
        aggregation = choice;
      },
    );
    tabs.add("Summarize Values By").append(intro, list.element);
    const shown = draft?.showValuesAs === undefined ? value.showValuesAs : draft.showValuesAs;
    show_values = show_values_tab(tabs.add("Show Values As"), grid, pivot, headers, shown ?? null);
    body.append(tabs.list, ...tabs.panels);
    tabs.show(0);
  }
  const status = status_line();
  body.append(status);

  let number_format = draft === undefined ? value.numberFormat : draft.numberFormat;
  const settings = (): ValueFieldSettings => {
    const custom = name.value === default_of(aggregation) ? undefined : name.value;
    const show = show_values();
    return {
      ...(custom === undefined ? {} : { name: custom }),
      ...(number_format === undefined ? {} : { numberFormat: number_format }),
      ...(aggregation === undefined ? {} : { aggregation }),
      ...(show === undefined ? {} : { showValuesAs: show }),
    };
  };

  const dialog = openDialog(context.host, {
    title: VALUE_FIELD_SETTINGS,
    size: "medium",
    body,
    buttons: [{ label: "Number Format", value: "format", start: true }, ...OK_CANCEL],
    cancel: "cancel",
    initialFocus: name,
    accept: (choice) => {
      if (choice === "format") return true;
      const problem =
        name.value.trim() === ""
          ? BAD_FIELD_NAME
          : name.value === default_of(aggregation)
            ? null
            : valueNameProblem(context.pivot, index, name.value, context.headers, measures);
      status.textContent = problem ?? "";
      if (problem !== null) name.focus();
      return problem === null;
    },
  });
  name.select();
  const choice = await dialog.result;

  if (choice === "format") {
    const typed = settings();
    const theme = context.host.theme();
    const format = await formatCellsDialog(context.host, {
      style: number_format === undefined ? {} : { numberFormat: number_format },
      sample: sample_value(grid, sheet, id),
      font: theme.font,
      lineColor: theme.fg,
      numberOnly: true,
    }).result;
    if (format !== null && "numberFormat" in format.style)
      number_format = format.style.numberFormat;
    await openValueFieldSettings(grid, sheet, id, index, {
      ...typed,
      ...(number_format === undefined ? {} : { numberFormat: number_format }),
      caption: name.value,
    });
    return;
  }
  if (choice !== "ok") return;
  await commit(context, withValueSettings(context.pivot, index, settings()), VALUE_FIELD_SETTINGS);
}

/** A number the pivot shows, for Format Cells' sample; 1234.5 when it shows none. */
function sample_value(grid: Grid, sheet: SheetId, id: string): CellScalar {
  const result = grid.getPivotResult(sheet, id);
  const first = result?.cells.find(
    (cell, at) =>
      typeof cell === "number" &&
      Math.floor(at / result.cols) >= result.headerRows &&
      at % result.cols >= result.labelCols,
  );
  return first ?? 1234.5;
}

/** Excel's (previous) and (next) base items, before the field's own items. */
const RELATIVE_ITEMS: readonly (readonly [string, string])[] = [
  ["previous", "(previous)"],
  ["next", "(next)"],
];

/**
 * Value Field Settings › Show Values As in `panel`: the calculation, and
 * the Base field and Base item it needs, as Excel shows them, the lists
 * enabled only for a calculation that reads them. Returns what OK sets:
 * the calculation, or null for No Calculation.
 */
function show_values_tab(
  panel: HTMLElement,
  grid: Grid,
  pivot: PivotDefinition,
  headers: readonly string[],
  shown: PivotShowValues | null,
): () => PivotShowValues | null {
  const calculation = dropdown(
    SHOW_VALUES_AS.map(([key, label]) => [key, label] as const),
    shown?.calculation ?? "none",
  );
  // Excel offers the row and column fields: a calculation reads its base along an axis.
  const axis_fields = [...pivot.rows, ...pivot.columns];
  const base_field = dropdown(
    axis_fields.map((field) => [String(field), pivotFieldName(pivot, headers, field)] as const),
    String(shown?.baseField ?? axis_fields[0] ?? ""),
  );
  const needs = () => SHOW_VALUES_AS.find(([key]) => key === calculation.value)?.[2] ?? "none";
  // The base items are read from the source only when a calculation needs one.
  let items: CellScalar[] = [];
  let items_field: number | null = null;
  const base_item = dropdown(RELATIVE_ITEMS, "previous");
  const load_items = (): void => {
    const field = Number(base_field.value);
    if (needs() !== "fieldAndItem" || axis_fields.length === 0 || items_field === field) return;
    const chosen = items_field === null ? shown?.baseItem : undefined;
    items_field = field;
    items = field < PIVOT_GROUP_FIELD_BASE ? pivotFieldItems(grid, pivot, field) : [];
    const at =
      chosen !== undefined && typeof chosen === "object"
        ? items.findIndex((item) => item === chosen.item)
        : -1;
    base_item.setOptions(
      [
        ...RELATIVE_ITEMS,
        ...items.map((item, index) => [`item-${index}`, scalarLabel(item)] as const),
      ],
      at >= 0 ? `item-${at}` : typeof chosen === "string" ? chosen : "previous",
    );
  };
  if (shown?.baseItem === "next") base_item.value = "next";
  const enable = (): void => {
    base_field.disabled = needs() === "none" || axis_fields.length === 0;
    base_item.disabled = needs() !== "fieldAndItem" || axis_fields.length === 0;
    load_items();
  };
  base_field.addEventListener("change", enable);
  calculation.addEventListener("change", enable);
  enable();
  panel.append(
    dialogField("Show values as", calculation),
    dialogField("Base field", base_field),
    dialogField("Base item", base_item),
  );

  return () => {
    const key = calculation.value;
    if (key === "none" || key === "") return null;
    const chosen = { calculation: key as PivotShowValues["calculation"] };
    if (needs() === "none" || axis_fields.length === 0) return chosen;
    const field = Number(base_field.value);
    if (needs() === "field") return { ...chosen, baseField: field };
    const item = base_item.value;
    const value = items[Number(item.slice("item-".length))];
    return {
      ...chosen,
      baseField: field,
      baseItem:
        item === "previous" || item === "next"
          ? item
          : { item: value === undefined ? null : value },
    };
  };
}

const FIELD_SETTINGS = "Field Settings";

/**
 * Excel's Field Settings for row, column or filter field `field`: its
 * source and Custom Name; Subtotals & Filters (Automatic or None); and
 * Layout & Print (compact, outline or tabular form, subtotals at the top,
 * repeated labels, a blank line and a page break after each item).
 */
export async function openFieldSettings(
  grid: Grid,
  sheet: SheetId,
  id: string,
  field: number,
): Promise<void> {
  const context = context_of(grid, sheet, id);
  if (context === null) return;
  const { pivot, headers } = context;
  const current = fieldSettingsOf(pivot, field);
  const source = pivotFieldName(pivot, headers, field);
  const key = `sheetwrite-field-settings-${sheet}-${id}-${field}`;

  const body = document.createElement("div");
  body.className = "sheetwrite-dialog-section";
  body.append(source_line("Source Name", source));
  const name = dialogTextBox(current.name ?? source, MAX_PIVOT_NAME) as HTMLInputElement;
  name.spellcheck = false;
  body.append(dialogField("Custom Name", name));

  const tabs = dialogTabs(key, FIELD_SETTINGS);
  const subtotals = dialogRadios(
    `${key}-subtotals`,
    "Subtotals",
    [
      ["automatic", "Automatic"],
      ["none", "None"],
    ],
    current.subtotals,
  );
  tabs.add("Subtotals & Filters").append(subtotals.group);

  const form = dialogRadios(
    `${key}-form`,
    "Layout",
    [
      ["outline", "Show item labels in outline form"],
      ["tabular", "Show item labels in tabular form"],
    ],
    current.layout === "tabular" ? "tabular" : "outline",
  );
  const compact = dialogCheckbox(
    "Display labels from the next field in the same column (compact form)",
    current.layout === "compact",
  );
  const at_top = dialogCheckbox(
    "Display subtotals at the top of each group",
    current.subtotalsAtTop,
  );
  const repeat = dialogCheckbox("Repeat item labels", current.repeatLabels);
  const blank = dialogCheckbox("Insert blank line after each item label", current.blankRowAfter);
  const page_break = dialogCheckbox("Insert page break after each item", current.pageBreakAfter);
  // As in Excel, compact form and subtotals at the top belong to outline form.
  const enable = (): void => {
    const outline = form.value() === "outline";
    compact.input.disabled = !outline;
    at_top.input.disabled = !outline;
  };
  for (const input of form.inputs) input.addEventListener("change", enable);
  enable();
  compact.wrapper.classList.add("sheetwrite-pivot-suboption");
  at_top.wrapper.classList.add("sheetwrite-pivot-suboption");
  form.inputs[0]?.parentElement?.after(compact.wrapper, at_top.wrapper);
  tabs
    .add("Layout & Print")
    .append(form.group, repeat.wrapper, blank.wrapper, group("Print", [page_break.wrapper]));
  body.append(tabs.list, ...tabs.panels);
  tabs.show(0);
  const status = status_line();
  body.append(status);

  const measures = measure_name(grid);
  const dialog = openDialog(context.host, {
    title: FIELD_SETTINGS,
    size: "medium",
    body,
    buttons: OK_CANCEL,
    cancel: "cancel",
    initialFocus: name,
    accept: () => {
      const problem =
        name.value === source || name.value === current.name
          ? null
          : fieldNameProblem(pivot, field, name.value, headers, measures);
      status.textContent = problem ?? "";
      if (problem !== null) name.focus();
      return problem === null;
    },
  });
  name.select();
  if ((await dialog.result) !== "ok") return;
  const layout =
    form.value() === "tabular" ? "tabular" : compact.input.checked ? "compact" : "outline";
  await commit(
    context,
    withFieldSettings(pivot, {
      field,
      ...(name.value === source ? {} : { name: name.value }),
      subtotals: subtotals.value() === "none" ? "none" : "automatic",
      layout,
      subtotalsAtTop: at_top.input.checked,
      repeatLabels: repeat.input.checked,
      blankRowAfter: blank.input.checked,
      pageBreakAfter: page_break.input.checked,
    }),
    FIELD_SETTINGS,
  );
}

const PIVOT_OPTIONS = "PivotTable Options";

/** Characters Excel lets compact form indent row labels by. */
const MAX_COMPACT_INDENT = 127;

/** A checkbox that turns a text box on, as Excel's "For empty cells show: [ ]". */
function text_option(
  label: string,
  text: string | undefined,
): {
  readonly element: HTMLElement;
  value(): string | undefined;
} {
  const box = dialogCheckbox(label, text !== undefined);
  const field = dialogTextBox(text ?? "", MAX_PIVOT_NAME) as HTMLInputElement;
  field.setAttribute("aria-label", label);
  field.disabled = text === undefined;
  box.input.addEventListener("change", () => {
    field.disabled = !box.input.checked;
  });
  const row = document.createElement("div");
  row.className = "sheetwrite-dialog-row";
  row.append(box.wrapper, field);
  return {
    element: row,
    value: () => (box.input.checked ? field.value : undefined),
  };
}

/**
 * Excel's PivotTable Options: the name; Layout & Format (compact indent,
 * error and empty cell text, autofit and preserved formatting); Totals &
 * Filters (grand totals); Display (field captions); and Data (Show Details).
 */
export async function openPivotOptions(grid: Grid, sheet: SheetId, id: string): Promise<void> {
  const context = context_of(grid, sheet, id);
  if (context === null) return;
  const { pivot } = context;

  const body = document.createElement("div");
  body.className = "sheetwrite-dialog-section";
  const name = dialogTextBox(pivot.name, MAX_PIVOT_NAME) as HTMLInputElement;
  name.spellcheck = false;
  body.append(dialogField("PivotTable Name", name));

  const tabs = dialogTabs(`sheetwrite-pivot-options-${sheet}-${id}`, PIVOT_OPTIONS);
  const layout = tabs.add("Layout & Format");
  const indent = dialogTextBox(String(pivot.compactIndent ?? 1), 3) as HTMLInputElement;
  indent.inputMode = "numeric";
  const errors = text_option("For error values show:", pivot.errorText);
  const empty = text_option("For empty cells show:", pivot.emptyCellText);
  const autofit = dialogCheckbox("Autofit column widths on update", pivot.autofitColumns !== false);
  const preserve = dialogCheckbox(
    "Preserve cell formatting on update",
    pivot.preserveFormatting !== false,
  );
  layout.append(
    group("Layout", [dialogField("When in compact form indent row labels: character(s)", indent)]),
    group("Format", [errors.element, empty.element, autofit.wrapper, preserve.wrapper]),
  );

  const totals = tabs.add("Totals & Filters");
  // Excel's grand totals "for rows" are the total of each row: the Grand Total column.
  const for_rows = dialogCheckbox("Show grand totals for rows", pivot.columnTotals !== false);
  const for_columns = dialogCheckbox("Show grand totals for columns", pivot.rowTotals !== false);
  totals.append(group("Grand Totals", [for_rows.wrapper, for_columns.wrapper]));

  const captions = dialogCheckbox(
    "Display field captions and filter drop downs",
    pivot.showFieldHeaders !== false,
  );
  tabs.add("Display").append(group("Display", [captions.wrapper]));
  const details = dialogCheckbox("Enable show details", pivot.enableShowDetails !== false);
  tabs.add("Data").append(group("PivotTable Data", [details.wrapper]));
  body.append(tabs.list, ...tabs.panels);
  tabs.show(0);
  const status = status_line();
  body.append(status);

  const indent_value = (): number | null => {
    const value = Number(indent.value.trim());
    return Number.isInteger(value) && value >= 0 && value <= MAX_COMPACT_INDENT ? value : null;
  };
  const dialog = openDialog(context.host, {
    title: PIVOT_OPTIONS,
    size: "medium",
    body,
    buttons: OK_CANCEL,
    cancel: "cancel",
    initialFocus: name,
    accept: () => {
      let problem =
        name.value === pivot.name ? null : pivotNameProblem(grid.getPivots(sheet), id, name.value);
      let focus: HTMLElement = name;
      if (problem === null && indent_value() === null) {
        problem = `Enter a whole number from 0 to ${MAX_COMPACT_INDENT}.`;
        tabs.show(0);
        focus = indent;
      }
      status.textContent = problem ?? "";
      if (problem !== null) focus.focus();
      return problem === null;
    },
  });
  if ((await dialog.result) !== "ok") return;
  const { errorText: _error, emptyCellText: _empty, ...rest } = pivot;
  const error_text = errors.value();
  const empty_text = empty.value();
  await commit(
    context,
    {
      ...rest,
      name: name.value,
      compactIndent: indent_value() ?? 1,
      ...(error_text === undefined ? {} : { errorText: error_text }),
      ...(empty_text === undefined ? {} : { emptyCellText: empty_text }),
      autofitColumns: autofit.input.checked,
      preserveFormatting: preserve.input.checked,
      columnTotals: for_rows.input.checked,
      rowTotals: for_columns.input.checked,
      showFieldHeaders: captions.input.checked,
      enableShowDetails: details.input.checked,
    },
    PIVOT_OPTIONS,
  );
}

/** A titled group of checkboxes, as Excel's Format and Grand Totals. */
function group(title: string, rows: readonly HTMLElement[]): HTMLFieldSetElement {
  const set = document.createElement("fieldset");
  set.className = "sheetwrite-dialog-group";
  const legend = document.createElement("legend");
  legend.className = "sheetwrite-dialog-heading";
  legend.textContent = title;
  set.append(legend, ...rows);
  return set;
}

const CHANGE_SOURCE = "Change PivotTable Data Source";
const BAD_REFERENCE = "Reference isn't valid.";

/** The text Change Data Source shows for `source`: a table's name, or `Sheet1!$A$1:$D$20`. */
function source_text(grid: Grid, source: PivotSource, sheet: SheetId): string {
  const workbook = grid.store.getWorkbook();
  if ("range" in source) {
    return formatRangeText(source.range, workbook.sheets, sheet);
  }
  const id = "table" in source ? source.table : source.model.table;
  const table = workbook.sheets
    .flatMap((candidate) => candidate.tables ?? [])
    .find((t) => t.id === id);
  return table?.name ?? "";
}

/** The source and its field names that `text` names, or Excel's message. */
function source_of(grid: Grid, text: string): { source: PivotSource; headers: string[] } | string {
  const source = resolvePivotSource(grid, { data: { kind: "range", text }, addToDataModel: false });
  if (typeof source === "string") return source;
  const headers = source_headers(grid, source);
  return typeof headers === "string" ? headers : { source, headers };
}

/** The field names of a table or range source, or Excel's refusal of a blank header. */
function source_headers(grid: Grid, source: PivotSource): string[] | string {
  const tables = grid.store.getWorkbook().sheets.flatMap((candidate) => candidate.tables ?? []);
  if (!("range" in source)) {
    const id = "table" in source ? source.table : source.model.table;
    const table = tables.find((candidate) => candidate.id === id);
    return table === undefined ? BAD_REFERENCE : table.columns.map((column) => column.name);
  }

  const { range } = source;
  if (range.end.row <= range.start.row) return BAD_FIELD_NAME;
  const headers: string[] = [];
  for (let col = range.start.col; col <= range.end.col; col++) {
    const header = grid.store.getCell({ sheet: range.sheet, row: range.start.row, col }).resolved;
    if (header === null || header === "") return BAD_FIELD_NAME;
    headers.push(String(header));
  }
  return headers;
}

/**
 * Excel's Change PivotTable Data Source: a table name or a range in the
 * Table/Range box. The pivot keeps each field whose name the new source has.
 */
export async function openChangeDataSource(grid: Grid, sheet: SheetId, id: string): Promise<void> {
  const context = context_of(grid, sheet, id);
  if (context === null) return;

  const body = document.createElement("div");
  body.className = "sheetwrite-dialog-section";
  const prompt = document.createElement("p");
  prompt.className = "sheetwrite-dialog-message";
  prompt.textContent = "Choose the data that you want to analyze";
  const reference = dialogTextBox(
    source_text(grid, context.pivot.source, grid.getActiveSheet()),
    MAX_PIVOT_NAME,
  ) as HTMLInputElement;
  reference.spellcheck = false;
  const status = status_line();
  body.append(prompt, dialogField("Table/Range", reference), status);

  let chosen: { source: PivotSource; headers: string[] } | null = null;
  const dialog = openDialog(context.host, {
    title: CHANGE_SOURCE,
    body,
    buttons: OK_CANCEL,
    cancel: "cancel",
    initialFocus: reference,
    accept: () => {
      const next = source_of(grid, reference.value);
      if (typeof next === "string") {
        status.textContent = next;
        reference.focus();
        return false;
      }
      chosen = next;
      return true;
    },
  });
  reference.select();
  if ((await dialog.result) !== "ok" || chosen === null) return;
  const { source, headers } = chosen;
  await commit(context, withSource(context.pivot, source, context.headers, headers), CHANGE_SOURCE);
}

const MOVE_PIVOT = "Move PivotTable";
const LOCATION_ERROR = "Reference isn't valid.";

/** An empty sheet for a moved pivot, with Excel's next free `SheetN` name and a free ID. */
function new_pivot_sheet(
  sheets: readonly { readonly id: SheetId; readonly name: string }[],
): SheetSnapshot {
  const ids = new Set(sheets.map((sheet) => sheet.id));
  let suffix = sheets.length + 1;
  while (ids.has(`sheet-${suffix}`)) suffix += 1;
  return {
    id: `sheet-${suffix}`,
    name: nextSheetName(sheets),
    order: sheets.length,
    ...newSheetShape(),
    cells: [],
  };
}

/** The patches that move `pivot` from `sheet` to `anchor`, in one transaction. */
function move_patches(sheet: SheetId, pivot: PivotDefinition, anchor: CellAddress): DocumentOp[] {
  const moved = { ...pivot, anchor: { row: anchor.row, col: anchor.col } };
  return anchor.sheet === sheet
    ? [{ op: "setPivot", sheet, pivot: moved }]
    : [
        { op: "removePivot", sheet, id: pivot.id },
        { op: "setPivot", sheet: anchor.sheet, pivot: moved },
      ];
}

/**
 * Excel's Move PivotTable: to a new worksheet, at A3, or to a cell of an
 * existing one. The move is one undo step, and the pivot's first cell is
 * selected after it.
 */
export async function openMovePivot(grid: Grid, sheet: SheetId, id: string): Promise<void> {
  const context = context_of(grid, sheet, id);
  if (context === null) return;

  const body = document.createElement("div");
  body.className = "sheetwrite-dialog-section";
  const where = dialogRadios(
    `sheetwrite-move-pivot-${sheet}-${id}`,
    "Choose where you want the PivotTable to be placed",
    [
      ["new", "New Worksheet"],
      ["existing", "Existing Worksheet"],
    ],
    "existing",
  );
  const workbook = grid.store.getWorkbook();
  const anchor = context.pivot.anchor;
  const location = dialogTextBox(
    formatRangeText({ sheet, start: anchor, end: anchor }, workbook.sheets, grid.getActiveSheet()),
    MAX_PIVOT_NAME,
  ) as HTMLInputElement;
  location.spellcheck = false;
  const pick = (): void => {
    location.disabled = where.value() !== "existing";
  };
  for (const input of where.inputs) input.addEventListener("change", pick);
  const status = status_line();
  body.append(where.group, dialogField("Location", location), status);

  let target: CellAddress | null = null;
  const dialog = openDialog(context.host, {
    title: MOVE_PIVOT,
    body,
    buttons: OK_CANCEL,
    cancel: "cancel",
    initialFocus: location,
    accept: () => {
      if (where.value() === "new") return true;
      const parsed = parseRangeText(
        location.value.trim().replace(/^=/, ""),
        workbook.sheets,
        grid.getActiveSheet(),
      );
      if ("error" in parsed) {
        status.textContent = LOCATION_ERROR;
        location.focus();
        return false;
      }
      target = { sheet: parsed.range.sheet, ...parsed.range.start };
      return true;
    },
  });
  location.select();
  if ((await dialog.result) !== "ok") return;

  let patches: DocumentOp[];
  let destination: CellAddress;
  if (target === null) {
    const added = new_pivot_sheet(grid.store.getWorkbook().sheets);
    destination = { sheet: added.id, ...NEW_SHEET_ANCHOR };
    patches = [
      { op: "addSheet", sheet: added },
      ...move_patches(sheet, context.pivot, destination),
    ];
  } else {
    destination = target;
    patches = move_patches(sheet, context.pivot, destination);
  }
  const message = refusal(grid.applyTransaction({ patches }));
  if (message !== null) {
    await alertDialog(context.host, { title: MOVE_PIVOT, message });
    return;
  }
  if (grid.getActiveSheet() !== destination.sheet) grid.setActiveSheet(destination.sheet);
  grid.setSelection({ kind: "cell", addr: destination });
}

/**
 * Analyze › Clear › Clear Filters: one undo step that leaves every field in
 * place and shows all its items.
 */
export async function clearPivotFilters(grid: Grid, sheet: SheetId, id: string): Promise<void> {
  const context = context_of(grid, sheet, id);
  if (context === null) return;
  await commit(
    context,
    withoutFilters(context.pivot, (field) => pivotFieldItems(grid, context.pivot, field)),
    "Clear Filters",
  );
}

const RECOMMENDED = "Recommended PivotTables";
/** Most data rows the dialog reads to suggest and preview; a larger source previews its labels only. */
const MAX_PREVIEW_ROWS = 20_000;
/** Rows a preview shows above its Grand Total. */
const PREVIEW_ITEMS = 12;

/** A source's columns, as far as the dialog reads them. */
interface SourceColumns {
  readonly fields: RecommendField[];
  /** Each column's values, row by row; empty when the source is larger than the dialog reads. */
  readonly values: CellScalar[][];
  readonly rows: number;
}

/** Read the data rows of `source`, whose fields are `headers`, for Recommended PivotTables. */
function read_columns(grid: Grid, source: PivotSource, headers: readonly string[]): SourceColumns {
  const tables = grid.store.getWorkbook().sheets.flatMap((sheet) => sheet.tables ?? []);
  const range = sourceDataRange(source, tables);
  if (range === null) return { fields: [], values: [], rows: 0 };
  const rows = range.end.row - range.start.row + 1;
  const read_rows = Math.min(rows, MAX_PREVIEW_ROWS);
  const values: CellScalar[][] = [];
  const fields = headers.map((header, index): RecommendField => {
    const column: CellScalar[] = [];
    let dates = 0;
    let numbers = 0;
    scanColumnValues(
      grid.store,
      {
        sheet: range.sheet,
        col: range.start.col + index,
        startRow: range.start.row,
        endRow: range.start.row + read_rows - 1,
      },
      (value, format) => {
        column.push(value);
        if (typeof value === "number") {
          numbers += 1;
          if (numberFormatDateKind(format) === "date") dates += 1;
        }
        return true;
      },
    );
    values.push(column);
    const filled = column.filter((value) => value !== null && value !== "").length;
    // Excel's rule for a column's kind: what most of its filled cells hold.
    const kind = numbers * 2 > filled ? (dates * 2 > numbers ? "date" : "number") : "text";
    return { index, header, kind, distinct: new Set(column).size };
  });
  return { fields, values: rows > read_rows ? [] : values, rows };
}

/** Most column items a preview shows before its Grand Total column. */
const PREVIEW_COLUMNS = 4;

/**
 * A table of `recommendation` over `columns`, laid out as the pivot would
 * be: row items down, column items across, each with its Grand Total.
 */
function preview_table(
  recommendation: Recommendation,
  columns: SourceColumns,
  headers: readonly string[],
): HTMLTableElement {
  const table = document.createElement("table");
  table.className = "sheetwrite-pivot-preview";
  const [row_field] = recommendation.rows;
  const [column_field] = recommendation.columns;
  const [value] = recommendation.values;
  const labels = row_field === undefined ? undefined : columns.values[row_field];
  if (labels === undefined || value === undefined || !("field" in value)) return table;

  const measured = columns.values[value.field] ?? [];
  const across = column_field === undefined ? undefined : columns.values[column_field];
  const counts = value.aggregation === "COUNTA";
  const sums = new Map<CellScalar, Map<CellScalar, number>>();
  const column_totals = new Map<CellScalar, number>();
  labels.forEach((label, row) => {
    const cell = measured[row] ?? null;
    const amount = counts
      ? Number(cell !== null && cell !== "")
      : typeof cell === "number"
        ? cell
        : 0;
    const key = across?.[row] ?? null;
    const by_column = sums.get(label) ?? new Map<CellScalar, number>();
    by_column.set(key, (by_column.get(key) ?? 0) + amount);
    sums.set(label, by_column);
    column_totals.set(key, (column_totals.get(key) ?? 0) + amount);
  });
  const row_items = [...sums.keys()].sort(compareScalars);
  const column_items =
    across === undefined
      ? []
      : [...column_totals.keys()].sort(compareScalars).slice(0, PREVIEW_COLUMNS);

  const line = (cells: readonly string[], header = false): void => {
    const tr = table.insertRow();
    for (const text of cells) {
      const cell = document.createElement(header ? "th" : "td");
      cell.textContent = text;
      tr.append(cell);
    }
  };
  const total_of = (by_column: ReadonlyMap<CellScalar, number>): number =>
    [...by_column.values()].reduce((sum, amount) => sum + amount, 0);
  const amounts = (by_column: ReadonlyMap<CellScalar, number>): string[] => [
    ...column_items.map((item) => (by_column.get(item) ?? 0).toLocaleString()),
    total_of(by_column).toLocaleString(),
  ];
  const caption = `${counts ? "Count" : "Sum"} of ${headers[value.field] ?? ""}`;
  line(
    across === undefined
      ? ["Row Labels", caption]
      : ["Row Labels", ...column_items.map(scalarLabel), "Grand Total"],
    true,
  );
  for (const item of row_items.slice(0, PREVIEW_ITEMS)) {
    line([scalarLabel(item), ...amounts(sums.get(item) ?? new Map())]);
  }
  if (row_items.length > PREVIEW_ITEMS) line(["…"]);
  line(["Grand Total", ...amounts(column_totals)], true);
  return table;
}

/** What OK in Recommended PivotTables inserts: its source and the chosen fields, none for Blank. */
export type RecommendedInsert = (
  choice: PivotSourceChoice,
  fields: Pick<PivotDefinition, "rows" | "columns" | "values"> | undefined,
) => Promise<string | null>;

/**
 * Excel's Recommended PivotTables: layouts suggested from `of`, the source
 * of the pivot Analyze › Recommended PivotTables runs on, or else the data
 * Insert › PivotTable would use, each with a preview. OK runs `insert` with
 * the chosen one, which Excel puts on a new sheet; Blank PivotTable runs it
 * without fields. A message `insert` returns is shown.
 */
export async function openRecommendedPivots(
  grid: Grid,
  of: PivotSource | undefined,
  insert: RecommendedInsert,
): Promise<void> {
  const host = dialogHostOf(grid);
  if (host === undefined) return;
  const text =
    of === undefined ? pivotSourceText(grid) : source_text(grid, of, grid.getActiveSheet());
  const choice = { data: { kind: "range" as const, text }, addToDataModel: false };
  const source = resolvePivotSource(grid, choice);
  const headers = typeof source === "string" ? source : source_headers(grid, source);
  if (typeof source === "string" || typeof headers === "string") {
    const message = typeof source === "string" ? source : String(headers);
    await alertDialog(host, { title: RECOMMENDED, message });
    return;
  }
  const columns = read_columns(grid, source, headers);
  const suggestions = recommendPivots(columns.fields, columns.rows);

  const body = document.createElement("div");
  body.className = "sheetwrite-dialog-columns sheetwrite-pivot-recommended";
  const preview = document.createElement("div");
  preview.className = "sheetwrite-dialog-section";
  const show = (index: number): void => {
    const chosen = suggestions[index];
    preview.replaceChildren(
      ...(chosen === undefined
        ? []
        : [source_line("Preview", chosen.title), preview_table(chosen, columns, headers)]),
    );
  };
  if (suggestions.length === 0) {
    const none = document.createElement("p");
    none.className = "sheetwrite-dialog-message";
    none.textContent =
      "We can't recommend any PivotTables for this data. Insert a blank PivotTable and choose its fields.";
    body.append(none);
  }
  const list = dialogListbox(
    "sheetwrite-pivot-recommended",
    "Recommended PivotTables",
    suggestions.map((suggestion, index) => [String(index), suggestion.title] as const),
    "0",
    (value) => show(Number(value)),
  );
  if (suggestions.length > 0) body.append(list.element, preview);
  show(0);

  const dialog = openDialog(host, {
    title: RECOMMENDED,
    size: "large",
    body,
    buttons: [
      { label: "Blank PivotTable", value: "blank", start: true },
      ...(suggestions.length > 0 ? OK_CANCEL : [{ label: "Cancel", value: "cancel" }]),
    ],
    cancel: "cancel",
    initialFocus: suggestions.length > 0 ? list.list : undefined,
  });
  const table = preview.querySelector(".sheetwrite-pivot-preview");
  if (table !== null) checkStylePart(table, "pivot-dialogs", "Recommended PivotTables");
  const answer = await dialog.result;
  if (answer === "cancel") return;
  const chosen = answer === "ok" ? suggestions[Number(list.value())] : undefined;
  const fields =
    chosen === undefined
      ? undefined
      : { rows: chosen.rows, columns: chosen.columns, values: chosen.values };
  const message = await insert(choice, fields);
  if (message !== null) await alertDialog(host, { title: RECOMMENDED, message });
}
