// The command registry: tabs, groups and commands bound to the public Grid
// API. Every renderer (full ribbon, compact ribbon, toolbar) reads this list,
// so a new command is added here once. Add its glyph to scripts/icon-glyphs.ts
// and run `bun scripts/icon-sheet.ts`; no renderer-specific entry is needed.
// The DOM side (ribbon-controls.ts) never decides behavior, so Excel parity
// is checked here. Add a command together with the feature it runs.

import { actionFeedbackFor } from "../action-feedback.js";
import { CHART_KINDS } from "../chart-kinds.js";
import { isDashboard } from "../dashboard.js";
import {
  ACCOUNTING_FORMAT,
  COMMA_FORMAT,
  FONT_FAMILIES,
  FONT_SIZES_PT,
  NUMBER_FORMAT_PRESETS,
  PERCENT_FORMAT,
  numberFormatLabel,
  pixelsToPoints,
  pointsToPixels,
} from "../format-presets.js";
import { signature } from "../functions/signature.js";
import type { FormulaFunctionMetadata } from "../functions/types.js";
import { ZOOM_MIN, ZOOM_MAX } from "../grid-constants.js";
import { tableCommandsHostOf } from "../grid-dialogs.js";
import { createHyperlinkId, isSafeExternalHyperlink } from "../hyperlink.js";
import type { IconName } from "../icons/icon-names.js";
import {
  loadPanels,
  pivotsAvailable,
  requestPanel,
  showDefineName,
  showFormulaExplanation,
  showNameManager,
} from "../panels/panel-loader.js";
import { selectedPivot } from "../panels/selected-pivot.js";
import { queryCommandsOf, queryRefreshRunning, toggleQueryRefresh } from "../query-commands.js";
import { selectionCell } from "../selection.js";
import { storeEngine } from "../store/engine-registry.js";
import { rangeContains } from "../store/ranges.js";
import type * as TableCommands from "../table-commands.js";
import type { TableCommandsHost } from "../table-commands.js";
import { TABLE_STYLE_FAMILIES, tableRegion } from "../table-styles.js";
import type { ChartKind } from "../types/chart.js";
import type { BorderPreset, CommandFlags, Grid, GridCommandName } from "../types/grid.js";
import type { WorkbookTable, WorkbookTablePatch, WorkbookTableStyle } from "../types/table.js";
import { xlsxImportCommand } from "../workbook-io.js";
import { validateWorkbookTableName } from "../workbook-table.js";
import type {
  RibbonAvailability,
  RibbonButtonSpec,
  RibbonCheckSpec,
  RibbonColorSpec,
  RibbonComboSpec,
  RibbonFieldSpec,
  RibbonFormSpec,
  RibbonGallerySpec,
  RibbonMenuItem,
  RibbonMenuSpec,
  RibbonPlacementSpec,
  RibbonTabSpec,
} from "./command-spec.js";

/** How much Zoom In and Zoom Out change the zoom factor: 10%. */
const ZOOM_STEP = 0.1;
/** The zoom that the ribbon's percent readout resets to: 100%. */
export const ZOOM_RESET = 1;

const EXCEL_THEME_TEXT = "#c00000";
const EXCEL_THEME_FILL = "#ffff00";

const PERCENT_SCALE = 100;
const MAX_FONT_SIZE_PT = 409;

/** Inclusive data-row spans of the selection, for row grouping. */
function selected_row_spans(grid: Grid): Array<[number, number]> {
  const selection = grid.getSelection();
  switch (selection?.kind) {
    case "cell":
      return [[selection.addr.row, selection.addr.row]];
    case "row":
      return [[selection.row, selection.row]];
    case "range":
      return [row_span(selection.range.start.row, selection.range.end.row)];
    case "multi":
      return selection.ranges.map((range) => row_span(range.start.row, range.end.row));
    default:
      return [];
  }
}

function row_span(a: number, b: number): [number, number] {
  return [Math.min(a, b), Math.max(a, b)];
}

/**
 * Data › Get Data and Queries & Connections. The opener lives in this lazy
 * ribbon chunk rather than the panel loader, so grids without queries carry
 * none of it.
 */
function show_query_panel(grid: Grid, create: boolean): void {
  requestPanel(grid, (controller) => controller.openQueryPanel(grid, create));
}

/**
 * The query commands show only while a query session is connected to the
 * grid. They stay enabled in a read-only grid: the grid rejects the write and
 * shows the rejection message, because no command state reports read-only
 * alone.
 */
const queries_connected = (grid: Grid): boolean => queryCommandsOf(grid) !== undefined;

const QUERIES_REFRESHED = "Queries refreshed.";
const QUERIES_REFRESHING = "Refreshing queries. Select Refresh All again to cancel.";

/** Data › Refresh All: one refresh of every output table; a second press cancels it. */
function refresh_all_queries(grid: Grid): void {
  const feedback = actionFeedbackFor(grid);
  if (queryRefreshRunning(grid)) {
    // The running refresh reports its own cancellation.
    void toggleQueryRefresh(grid, null);
    return;
  }

  feedback?.show(QUERIES_REFRESHING);
  void toggleQueryRefresh(grid, null).then((outcome) =>
    feedback?.show(outcome ?? QUERIES_REFRESHED),
  );
}

const button = (
  label: string,
  icon: IconName,
  run: (grid: Grid) => unknown,
  availability: RibbonAvailability = "edit",
  options: {
    toggle?: boolean;
    large?: boolean;
    flags?: readonly (keyof CommandFlags)[];
  } = {},
): RibbonButtonSpec => ({
  kind: "button",
  id: icon,
  label,
  icon,
  run,
  availability,
  ...options,
});

const toggle = (
  label: string,
  icon: IconName & GridCommandName,
  run: (grid: Grid) => unknown,
  flags?: readonly (keyof CommandFlags)[],
): RibbonButtonSpec =>
  button(label, icon, run, icon, flags === undefined ? { toggle: true } : { toggle: true, flags });

const ALIGN: readonly (keyof CommandFlags)[] = ["align"];
const SORT: readonly (keyof CommandFlags)[] = ["sort"];
const EXPORT: readonly (keyof CommandFlags)[] = ["export"];

const item = (label: string, run: (grid: Grid) => unknown, icon?: IconName): RibbonMenuItem =>
  icon === undefined ? { label, run } : { label, icon, run };

const BORDER_ITEMS: readonly [string, IconName, BorderPreset][] = [
  ["Bottom Border", "borderBottom", "bottom"],
  ["Top Border", "borderTop", "top"],
  ["Left Border", "borderLeft", "left"],
  ["Right Border", "borderRight", "right"],
  ["No Border", "borderNone", "none"],
  ["All Borders", "borderAll", "all"],
  ["Outside Borders", "borderOutside", "outside"],
  ["Thick Outside Borders", "borderThickOutside", "thickOutside"],
];

const INSERT_ITEMS: readonly RibbonMenuItem[] = [
  item("Insert Cells…", (grid) => grid.actions.insertCells({ ask: true }), "insertCells"),
  item("Insert Rows Above", (grid) => grid.actions.insertRowAbove(), "insert"),
  item("Insert Rows Below", (grid) => grid.actions.insertRowBelow(), "insert"),
  item("Insert Columns Left", (grid) => grid.actions.insertColumnLeft(), "insertColumns"),
  item("Insert Columns Right", (grid) => grid.actions.insertColumnRight(), "insertColumns"),
];

const DELETE_ITEMS: readonly RibbonMenuItem[] = [
  item("Delete Cells…", (grid) => grid.actions.deleteCells({ ask: true }), "deleteCells"),
  item("Delete Sheet Rows", (grid) => grid.actions.deleteRow(), "delete"),
  item("Delete Sheet Columns", (grid) => grid.actions.deleteColumn(), "deleteColumns"),
];

const VISIBILITY_ITEMS: readonly RibbonMenuItem[] = [
  item("Hide Rows", (grid) => grid.actions.hideRows(), "hideRows"),
  item("Unhide Rows", (grid) => grid.actions.showRows(), "unhideRows"),
  item("Hide Columns", (grid) => grid.actions.hideColumns(), "hideColumns"),
  item("Unhide Columns", (grid) => grid.actions.showColumns(), "unhideColumns"),
];

const SORT_ITEMS: readonly RibbonMenuItem[] = [
  item("Sort A to Z", (grid) => grid.actions.sort(true), "sortAsc"),
  item("Sort Z to A", (grid) => grid.actions.sort(false), "sortDesc"),
  item("Custom Sort…", (grid) => grid.actions.customSort(), "sortCustom"),
  item("Sort View A to Z", (grid) => grid.actions.sortView(true), "sortView"),
  item("Sort View Z to A", (grid) => grid.actions.sortView(false), "sortView"),
  item("Filter", (grid) => grid.actions.toggleAutoFilter(), "filter"),
  item("Clear", (grid) => grid.actions.clearFilters(), "clearFilter"),
  item("Reapply", (grid) => grid.actions.reapplyFilter(), "reapplyFilter"),
];

/** Sort the view only; the two orders share the glyph, so each names its own ID. */
const view_sort_button = (label: string, id: string, ascending: boolean): RibbonButtonSpec => ({
  ...button(label, "sortView", (grid) => grid.actions.sortView(ascending), "edit", {
    flags: SORT,
  }),
  id,
});

const font_family: RibbonComboSpec = {
  kind: "combo",
  id: "fontFamily",
  label: "Font",
  chars: 14,
  availability: "edit",
  options: FONT_FAMILIES,
  previewFont: true,
  // Unstyled cells show the theme font they paint with, as Excel shows Calibri.
  read: (focus) => focus.style.fontFamily ?? focus.themeFontFamily ?? "",
  apply: (grid, value) => {
    const family = value.trim();
    grid.actions.setFontFamily(family === "" ? null : family);
    return true;
  },
};

const font_size: RibbonComboSpec = {
  kind: "combo",
  id: "fontSize",
  label: "Font Size",
  chars: 2,
  availability: "edit",
  options: FONT_SIZES_PT.map(String),
  read: (focus) => {
    const size = focus.style.fontSize ?? focus.themeFontPx;
    return size === undefined ? "" : String(pixelsToPoints(size));
  },
  apply: (grid, value) => {
    const points = Number(value);
    if (!Number.isFinite(points) || points <= 0 || points > MAX_FONT_SIZE_PT) return false;
    grid.actions.setFontSize(pointsToPixels(points));
    return true;
  },
};

const number_format: RibbonComboSpec = {
  kind: "combo",
  id: "numberFormat",
  label: "Number Format",
  chars: 11,
  availability: "edit",
  options: NUMBER_FORMAT_PRESETS.map((preset) => preset.label),
  read: (focus) => numberFormatLabel(focus.style.numberFormat),
  apply: (grid, value) => {
    const preset = NUMBER_FORMAT_PRESETS.find((candidate) => candidate.label === value);
    if (preset === undefined) return false;
    grid.actions.setNumberFormat(preset.code);
    return true;
  },
};

const font_color: RibbonColorSpec = {
  kind: "color",
  id: "textColor",
  flags: ["textColor"],
  label: "Font Color",
  icon: "textColor",
  clearLabel: "Automatic",
  initial: EXCEL_THEME_TEXT,
  apply: (grid, color) => grid.actions.setTextColor(color),
};

const fill_color: RibbonColorSpec = {
  kind: "color",
  id: "fillColor",
  flags: ["fillColor"],
  label: "Fill Color",
  icon: "fillColor",
  clearLabel: "No Fill",
  initial: EXCEL_THEME_FILL,
  apply: (grid, color) => grid.actions.setFillColor(color),
};

const HYPERLINK_ERROR = "Enter a full http, https or mailto address.";

const hyperlink: RibbonFormSpec = {
  kind: "form",
  id: "hyperlink",
  label: "Link",
  icon: "hyperlink",
  field: "Address",
  multiline: false,
  read: (grid, cell) => {
    const target = grid.getHyperlink(cell)?.target;
    return target?.kind === "external" ? target.url : "";
  },
  submit: (grid, cell, value) => {
    const existing = grid.getHyperlink(cell);
    const url = value.trim();
    if (url === "") {
      if (existing !== null) grid.removeHyperlink(existing.id);
      return null;
    }
    if (!isSafeExternalHyperlink(url)) return HYPERLINK_ERROR;
    const range = { sheet: cell.sheet, start: { row: cell.row, col: cell.col } };
    grid.setHyperlink({
      id: existing?.id ?? createHyperlinkId(),
      range: existing?.range ?? { ...range, end: range.start },
      target: { kind: "external", url },
    });
    return null;
  },
};

const note: RibbonFormSpec = {
  kind: "form",
  id: "note",
  label: "Note",
  icon: "note",
  field: "Note",
  multiline: true,
  read: (grid, cell) => grid.getNote(cell) ?? "",
  submit: (grid, cell, value) => {
    grid.setNote(cell, value.trim() === "" ? null : value);
    return null;
  },
};

const PIVOT_NEEDS_FULL_ENGINE = "Pivot tables need the full engine (@sheetwrite/formulas).";

const pivot_table: RibbonPlacementSpec = {
  kind: "placement",
  id: "pivotTable",
  label: "PivotTable",
  icon: "pivotTable",
  unavailable: (grid) => (pivotsAvailable(grid) ? null : PIVOT_NEEDS_FULL_ENGINE),
  submit: async (grid, destination) => (await loadPanels(grid)).insertPivot(grid, destination),
};

/** Insert › Tables › Table: Excel's Create Table dialog over the data around the selection. */
const table: RibbonButtonSpec = {
  ...button("Table", "table", (grid) => grid.actions.createTable(), "edit", { large: true }),
  id: "createTable",
  description: "Table: organize and analyze related data",
};

/** The table that holds the active cell, or null. */
function focus_table(grid: Grid): WorkbookTable | null {
  const cell = selectionCell(grid.getSelection());
  if (cell === null) return null;
  const sheet = grid.store.getWorkbook().sheets.find((candidate) => candidate.id === cell.sheet);
  return sheet?.tables?.find((candidate) => rangeContains(candidate.range, cell)) ?? null;
}

const in_table = (grid: Grid): boolean => focus_table(grid) !== null;

/** Change the table at the active cell as one undoable step. */
function update_focus_table(grid: Grid, patch: (table: WorkbookTable) => WorkbookTablePatch) {
  const table = focus_table(grid);
  if (table === null) return null;
  return grid.applyTransaction({
    patches: [
      { op: "updateTable", sheet: table.range.sheet, tableId: table.id, patch: patch(table) },
    ],
  });
}

/** The table's style with `change`; a table without one starts from Excel's options. */
function restyled(table: WorkbookTable, change: WorkbookTableStyle): WorkbookTablePatch {
  return { style: { showRowStripes: true, ...table.style, ...change } };
}

/** Thumbnail rows and columns, as small as still shows a style's header, bands and edges. */
const THUMBNAIL_ROWS = 5;
const THUMBNAIL_COLS = 4;

/** A picture of the built-in table style `name`: five rows of four cells in the grid's theme. */
function table_thumbnail(grid: Grid, name: string): HTMLElement {
  const picture = document.createElement("span");
  picture.className = "sheetwrite-table-thumbnail";
  picture.setAttribute("aria-hidden", "true");
  const region = tableRegion(
    {
      id: name,
      name,
      range: {
        sheet: "",
        start: { row: 0, col: 0 },
        end: { row: THUMBNAIL_ROWS - 1, col: THUMBNAIL_COLS - 1 },
      },
      columns: [],
      headerRow: true,
      totalsRow: false,
      style: { name, showRowStripes: true },
    },
    grid.getTheme(),
  );
  for (let row = 0; row < THUMBNAIL_ROWS; row++) {
    for (let col = 0; col < THUMBNAIL_COLS; col++) {
      const cell = document.createElement("span");
      const style = region?.styleAt(row, col);
      cell.style.backgroundColor = style?.backgroundColor ?? grid.getTheme().bg;
      for (const side of ["top", "right", "bottom", "left"] as const) {
        const line = style?.border?.[side];
        if (line?.color !== undefined)
          cell.style.setProperty(`border-${side}`, `1px solid ${line.color}`);
      }
      picture.appendChild(cell);
    }
  }
  return picture;
}

/** Excel's gallery sections: Light, Medium and Dark, each style by Excel's name. */
const TABLE_STYLE_SECTIONS = TABLE_STYLE_FAMILIES.map(([family, count]) => ({
  label: family,
  items: Array.from({ length: count }, (_, index) => ({
    value: `TableStyle${family}${index + 1}`,
    label: `Table Style ${family} ${index + 1}`,
  })),
}));

/**
 * The style gallery of Home › Format as Table and Table Design › Table
 * Styles. On a table it changes the table's style; elsewhere it opens Create
 * Table and makes a table in the picked style, as Excel does.
 */
const table_styles = (id: string, label: string): RibbonGallerySpec => ({
  kind: "gallery",
  id,
  label,
  icon: "formatAsTable",
  availability: "edit",
  sections: TABLE_STYLE_SECTIONS,
  thumbnail: table_thumbnail,
  selected: (grid) => focus_table(grid)?.style?.name ?? null,
  apply: (grid, style) => {
    if (focus_table(grid) === null) grid.actions.createTable({ style });
    else update_focus_table(grid, (table) => restyled(table, { name: style }));
  },
});

/** Excel's messages for a refused table name. */
const BAD_TABLE_NAME = "The name that you entered is not valid.";
const TAKEN_TABLE_NAME = "The name entered already exists. Enter a unique name.";

/** Table Design › Table Name: the name, changed as one step; formulas follow it. */
const table_name: RibbonFieldSpec = {
  kind: "field",
  id: "tableName",
  label: "Table Name",
  chars: 12,
  availability: "edit",
  available: in_table,
  read: (grid) => focus_table(grid)?.name ?? "",
  apply: (grid, value) => {
    const table = focus_table(grid);
    if (table === null) return null;
    const workbook = grid.store.getWorkbook();
    const taken = [...workbook.sheets.flatMap((sheet) => sheet.tables ?? [])]
      .filter((other) => other.id !== table.id)
      .map((other) => other.name)
      .concat((workbook.namedRanges ?? []).map((name) => name.name));
    const checked = validateWorkbookTableName(value.trim(), taken);
    if (!checked.ok) return checked.code === "duplicate" ? TAKEN_TABLE_NAME : BAD_TABLE_NAME;
    const result = update_focus_table(grid, () => ({ name: checked.name }));
    return result?.status === "rejected" ? BAD_TABLE_NAME : null;
  },
};

/** Run one of `table-commands.ts`'s commands on the table at the active cell; it loads on first use. */
async function run_table_command(
  grid: Grid,
  command: (
    commands: typeof TableCommands,
    host: TableCommandsHost,
    table: WorkbookTable,
  ) => unknown,
): Promise<void> {
  const table = focus_table(grid);
  const host = tableCommandsHostOf(grid);
  if (table === null || host === undefined) return;
  await command(await import("../table-commands.js"), host, table);
}

/** A Table Style Options checkbox over one of the table's style flags. */
const style_option = (
  id: string,
  label: string,
  flag: keyof Omit<WorkbookTableStyle, "name">,
): RibbonCheckSpec => ({
  kind: "check",
  id,
  label,
  availability: "edit",
  available: in_table,
  read: (grid) => {
    const style = focus_table(grid)?.style;
    // A table without a style shows Excel's options: banded rows only.
    return flag === "showRowStripes" ? style?.showRowStripes !== false : style?.[flag] === true;
  },
  apply: (grid, checked) =>
    update_focus_table(grid, (table) => restyled(table, { [flag]: checked })),
});

/** Table Design › Header Row and Total Row: the table gains or loses the row. */
const row_option = (id: string, label: string, part: "header" | "total"): RibbonCheckSpec => ({
  kind: "check",
  id,
  label,
  availability: "edit",
  available: in_table,
  read: (grid) => {
    const table = focus_table(grid);
    return part === "header" ? table?.headerRow === true : table?.totalsRow === true;
  },
  apply: (grid, checked) =>
    run_table_command(grid, (commands, host, table) =>
      commands.tableRowCommand(host, table, part, checked),
    ),
});

/**
 * Table Design › Filter Button: whether Excel shows the table's filter
 * buttons, saved with the table and written to XLSX.
 */
const filter_button: RibbonCheckSpec = {
  kind: "check",
  id: "tableFilterButton",
  label: "Filter Button",
  availability: "edit",
  available: in_table,
  read: (grid) => focus_table(grid)?.autoFilter !== undefined,
  apply: (grid, checked) =>
    update_focus_table(grid, () => ({
      autoFilter: checked ? { name: "autoFilter", attributes: {}, text: "", children: [] } : null,
    })),
};

/** Inserts a chart of `kind` from the selection; the panel code loads on first use. */
const insert_chart_of =
  (kind: ChartKind) =>
  async (grid: Grid): Promise<boolean> =>
    (await loadPanels(grid)).insertChart(grid, kind);

/** Insert › Charts › PivotChart inserts a chart of `kind` over a dashboard or worksheet pivot. */
const insert_pivot_chart_of =
  (kind: ChartKind) =>
  async (grid: Grid): Promise<boolean> =>
    (await loadPanels(grid)).insertPivotChart(grid, kind);

/** Insert › Dashboard › KPI Card opens the measure picker. */
const insert_kpi = async (grid: Grid): Promise<void> => (await loadPanels(grid)).openKpiPanel(grid);

/** Insert › Filters › Slicer opens the Insert Slicers list. */
const insert_slicer = async (grid: Grid): Promise<void> =>
  (await loadPanels(grid)).openSlicerPanel(grid);

function active_sheet_is_dashboard(grid: Grid): boolean {
  const sheet = grid.getActiveSheet();
  return isDashboard(grid.store.getWorkbook().sheets.find((candidate) => candidate.id === sheet));
}

/** Data › Data Tools opens the data model panel. */
const open_data_model = async (grid: Grid): Promise<void> =>
  (await loadPanels(grid)).openDataModelPanel(grid);

const open_measures = async (grid: Grid): Promise<void> =>
  (await loadPanels(grid)).openMeasurePanel(grid);

/** The data model needs workbook tables: one to manage, two to relate. */
function workbook_table_count(grid: Grid): number {
  let count = 0;
  for (const sheet of grid.store.getWorkbook().sheets) count += sheet.tables?.length ?? 0;
  return count;
}

/**
 * Excel's Insert › Charts: the face inserts a column chart, as Excel's
 * Recommended Charts usually does for a table, and the menu picks a kind.
 */
const chart: RibbonMenuSpec = {
  kind: "menu",
  id: "chart",
  label: "Chart",
  icon: "chart",
  availability: "edit",
  large: true,
  run: insert_chart_of("column"),
  items: CHART_KINDS.map(({ kind, label, icon }) => ({ label, icon, run: insert_chart_of(kind) })),
};

/**
 * Excel's PivotChart: on a dashboard with a pivot, or with the active cell in
 * a worksheet pivot, a chart over that pivot.
 */
const pivot_chart: RibbonMenuSpec = {
  kind: "menu",
  id: "pivotChart",
  label: "PivotChart",
  icon: "pivotChart",
  availability: "newDashboard",
  large: true,
  run: insert_pivot_chart_of("column"),
  items: CHART_KINDS.map(({ kind, label, icon }) => ({
    label,
    icon,
    run: insert_pivot_chart_of(kind),
  })),
  available: (grid) => active_sheet_is_dashboard(grid) || selectedPivot(grid) !== null,
};

function outline(group: boolean): (grid: Grid) => void {
  return (grid) => {
    for (const [start, end] of selected_row_spans(grid)) {
      if (group) grid.groupRows(start, end);
      else grid.ungroupRows(start, end);
    }
  };
}

/** Functions the host registered on the grid's store; none without the full engine. */
function host_functions(grid: Grid): readonly FormulaFunctionMetadata[] {
  return storeEngine(grid.store)?.hostFunctions?.metadata() ?? [];
}

/**
 * Starts a formula that calls `name` in the focus cell, as a pick in Excel's
 * Insert Function does; the user types the arguments. The selection holds the
 * same coordinates the formula bar edits with.
 */
function start_formula(grid: Grid, name: string): void {
  const cell = selectionCell(grid.getSelection());
  if (cell !== null) grid.beginEdit(cell.row, cell.col, `=${name}(`);
}

/**
 * Formulas › Insert Function lists the host functions with their signature
 * and description. It shows only while the store has host functions, which
 * needs the full engine; built-in functions stay with formula autocomplete.
 */
const insert_function: RibbonMenuSpec = {
  kind: "menu",
  id: "insertFunction",
  label: "Insert Function",
  icon: "insertFunction",
  availability: "edit",
  large: true,
  available: (grid) => host_functions(grid).length > 0,
  items: (grid) =>
    host_functions(grid).map((fn) => ({
      label: fn.name,
      description: `${signature(fn)}: ${fn.description}`,
      run: (target: Grid) => start_formula(target, fn.name),
    })),
};

/** Percent label for a zoom factor, e.g. 1.1 → "110%". */
export function zoomLabel(zoom: number): string {
  return `${Math.round(zoom * PERCENT_SCALE)}%`;
}

/** The next zoom step, clamped to the grid's range and kept on whole percents. */
export function steppedZoom(zoom: number, direction: 1 | -1): number {
  const next = Math.round((zoom + direction * ZOOM_STEP) * PERCENT_SCALE) / PERCENT_SCALE;
  return Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, next));
}

/**
 * The command registry, grouped into tabs. IDs, labels, icons, run handlers
 * and availability/toggle bindings belong here, not in a layout renderer.
 * Full and compact layouts render these same live controls.
 */
export const RIBBON_TABS: readonly RibbonTabSpec[] = [
  {
    label: "File",
    reduceOrder: ["options", "import"],
    groups: [
      {
        id: "import",
        label: "Import",
        icon: "importXlsx",
        layout: "flow",
        controls: [xlsxImportCommand],
      },
      // Excel keeps its settings under File › Options; the host turns the
      // Keyboard shortcuts panel on with `keyboardSettings`.
      {
        id: "options",
        label: "Options",
        icon: "keyboardShortcuts",
        layout: "flow",
        controls: [
          button(
            "Keyboard Shortcuts",
            "keyboardShortcuts",
            (grid) => grid.openKeyboardSettings(),
            "view",
            { large: true, flags: ["keyboardSettings"] },
          ),
        ],
      },
    ],
  },
  {
    label: "Home",
    opensFirst: true,
    reduceOrder: ["styles", "editing", "cells", "number", "alignment", "clipboard", "font", "undo"],
    groups: [
      {
        id: "undo",
        label: "Undo",
        icon: "undo",
        layout: "flow",
        controls: [
          button("Undo", "undo", (grid) => grid.actions.undo(), "undo", { flags: ["undo"] }),
          button("Redo", "redo", (grid) => grid.actions.redo(), "redo", { flags: ["undo"] }),
        ],
      },
      {
        id: "clipboard",
        label: "Clipboard",
        icon: "paste",
        layout: "flow",
        controls: [
          {
            kind: "menu",
            id: "paste",
            label: "Paste",
            icon: "paste",
            availability: "edit",
            large: true,
            run: (grid) => grid.actions.paste(),
            items: [
              item("Paste", (grid) => grid.actions.paste(), "paste"),
              item("Values", (grid) => grid.actions.pasteValues(), "pasteValues"),
              item(
                "Formulas",
                (grid) => grid.actions.pasteSpecial({ paste: "formulas" }),
                "pasteFormulas",
              ),
              item(
                "Formatting",
                (grid) => grid.actions.pasteSpecial({ paste: "formats" }),
                "pasteFormatting",
              ),
              item(
                "Transpose",
                (grid) => grid.actions.pasteSpecial({ transpose: true }),
                "pasteTranspose",
              ),
              item("Paste Link", (grid) => grid.actions.pasteSpecial({ link: true }), "pasteLink"),
              item(
                "Paste Special…",
                (grid) => grid.actions.pasteSpecial({ ask: true }),
                "pasteSpecial",
              ),
            ],
          },
          button("Cut", "cut", (grid) => grid.actions.cut()),
          button("Copy", "copy", (grid) => grid.actions.copy(), "view"),
        ],
      },
      {
        id: "font",
        label: "Font",
        icon: "textColor",
        layout: "rows",
        rows: [
          [
            font_family,
            font_size,
            button("Increase Font Size", "fontGrow", (grid) => grid.actions.stepFontSize(1)),
            button("Decrease Font Size", "fontShrink", (grid) => grid.actions.stepFontSize(-1)),
          ],
          [
            toggle("Bold", "bold", (grid) => grid.actions.toggleBold(), ["bold"]),
            toggle("Italic", "italic", (grid) => grid.actions.toggleItalic(), ["italic"]),
            toggle("Underline", "underline", (grid) => grid.actions.toggleUnderline(), [
              "bold",
              "italic",
            ]),
            toggle("Strikethrough", "strikethrough", (grid) => grid.actions.toggleStrikethrough(), [
              "bold",
              "italic",
            ]),
            {
              kind: "menu",
              id: "border",
              flags: ["border"],
              label: "Borders",
              icon: "borderBottom",
              availability: "edit",
              run: (grid) => grid.actions.setBorders("bottom"),
              items: BORDER_ITEMS.map(([label, icon, preset]) =>
                item(label, (grid) => grid.actions.setBorders(preset), icon),
              ),
            },
            fill_color,
            font_color,
          ],
        ],
      },
      {
        id: "alignment",
        label: "Alignment",
        icon: "alignCenter",
        layout: "rows",
        rows: [
          [
            toggle("Top Align", "alignTop", (grid) => grid.actions.setVerticalAlign("top"), ALIGN),
            toggle(
              "Middle Align",
              "alignMiddle",
              (grid) => grid.actions.setVerticalAlign("middle"),
              ALIGN,
            ),
            toggle(
              "Bottom Align",
              "alignBottom",
              (grid) => grid.actions.setVerticalAlign("bottom"),
              ALIGN,
            ),
            toggle("Wrap Text", "wrap", (grid) => grid.actions.toggleWrap()),
          ],
          [
            toggle("Align Left", "alignLeft", (grid) => grid.actions.setAlign("left"), ALIGN),
            toggle("Center", "alignCenter", (grid) => grid.actions.setAlign("center"), ALIGN),
            toggle("Align Right", "alignRight", (grid) => grid.actions.setAlign("right"), ALIGN),
            {
              kind: "menu",
              id: "mergeAndCenter",
              flags: ["merge"],
              label: "Merge & Center",
              icon: "mergeAndCenter",
              availability: "edit",
              run: (grid) => grid.actions.mergeAndCenter({ ask: true }),
              items: [
                item(
                  "Merge & Center",
                  (grid) => grid.actions.mergeAndCenter({ ask: true }),
                  "mergeAndCenter",
                ),
                item("Merge Cells", (grid) => grid.actions.merge({ ask: true }), "merge"),
                item("Unmerge Cells", (grid) => grid.actions.unmerge(), "unmerge"),
              ],
            },
          ],
        ],
      },
      {
        id: "number",
        label: "Number",
        icon: "currency",
        layout: "rows",
        rows: [
          [number_format],
          [
            button("Accounting Number Format", "currency", (grid) =>
              grid.actions.setNumberFormat(ACCOUNTING_FORMAT),
            ),
            button("Percent Style", "percent", (grid) =>
              grid.actions.setNumberFormat(PERCENT_FORMAT),
            ),
            button("Comma Style", "comma", (grid) => grid.actions.setNumberFormat(COMMA_FORMAT)),
            button("Increase Decimal", "decimalIncrease", (grid) => grid.actions.stepDecimals(1)),
            button("Decrease Decimal", "decimalDecrease", (grid) => grid.actions.stepDecimals(-1)),
          ],
        ],
      },
      // Excel's Styles group. Sheetwrite has no Conditional Formatting command
      // or cell styles yet, so it holds Format as Table.
      {
        id: "styles",
        label: "Styles",
        icon: "formatAsTable",
        layout: "flow",
        controls: [table_styles("formatAsTable", "Format as Table")],
      },
      {
        id: "cells",
        label: "Cells",
        icon: "insert",
        layout: "flow",
        controls: [
          {
            kind: "menu",
            id: "insert",
            label: "Insert",
            icon: "insert",
            availability: "edit",
            large: true,
            items: INSERT_ITEMS,
          },
          {
            kind: "menu",
            id: "delete",
            label: "Delete",
            icon: "delete",
            availability: "edit",
            large: true,
            items: DELETE_ITEMS,
          },
          {
            kind: "menu",
            id: "format",
            label: "Format",
            icon: "format",
            availability: "edit",
            large: true,
            items: [
              item("AutoFit Row Height", (grid) => grid.actions.autoFitRows(), "autoFitRowHeight"),
              item(
                "AutoFit Column Width",
                (grid) => grid.actions.autoFitColumns(),
                "autoFitColumnWidth",
              ),
              ...VISIBILITY_ITEMS,
              item("Format Cells…", (grid) => grid.actions.formatCells(), "formatCells"),
            ],
          },
        ],
      },
      {
        id: "editing",
        label: "Editing",
        icon: "find",
        layout: "flow",
        controls: [
          button("AutoSum", "autoSum", (grid) => grid.actions.autoSum()),
          {
            kind: "menu",
            id: "clear",
            flags: ["clearFormat"],
            label: "Clear",
            icon: "clear",
            availability: "edit",
            items: [
              item("Clear All", (grid) => grid.actions.clearAll(), "clear"),
              item("Clear Formats", (grid) => grid.actions.clearFormat(), "clearFormat"),
              item("Clear Contents", (grid) => grid.actions.clearContents(), "clearContents"),
            ],
          },
          {
            kind: "menu",
            id: "sortFilter",
            flags: SORT,
            label: "Sort & Filter",
            icon: "sortFilter",
            availability: "edit",
            items: SORT_ITEMS,
          },
          button("Find", "find", (grid) => grid.actions.find(), "view"),
        ],
      },
    ],
  },
  {
    label: "Insert",
    reduceOrder: ["notes", "links", "filters", "dashboard", "charts", "tables", "rowsColumns"],
    groups: [
      {
        id: "rowsColumns",
        label: "Rows & Columns",
        icon: "insert",
        layout: "flow",
        controls: [
          {
            kind: "menu",
            id: "insert",
            label: "Insert",
            icon: "insert",
            availability: "edit",
            large: true,
            items: INSERT_ITEMS,
          },
          {
            kind: "menu",
            id: "delete",
            label: "Delete",
            icon: "delete",
            availability: "edit",
            large: true,
            items: DELETE_ITEMS,
          },
        ],
      },
      {
        id: "tables",
        label: "Tables",
        icon: "pivotTable",
        layout: "flow",
        controls: [pivot_table, table],
      },
      {
        id: "charts",
        label: "Charts",
        icon: "chart",
        layout: "flow",
        controls: [chart, pivot_chart],
      },
      {
        id: "dashboard",
        label: "Dashboard",
        icon: "dashboard",
        layout: "flow",
        controls: [
          {
            ...button(
              "New Dashboard",
              "dashboard",
              (grid) => grid.actions.newDashboard(),
              "newDashboard",
              {
                large: true,
              },
            ),
            id: "newDashboard",
          },
          {
            ...button("KPI Card", "kpiCard", insert_kpi, "newDashboard", { large: true }),
            // A KPI card is a dashboard item over a data model measure.
            available: (grid) =>
              active_sheet_is_dashboard(grid) &&
              (grid.store.getWorkbook().dataModel?.measures?.length ?? 0) > 0,
          },
        ],
      },
      {
        id: "filters",
        label: "Filters",
        icon: "slicer",
        layout: "flow",
        controls: [
          {
            ...button("Slicer", "slicer", insert_slicer, "newDashboard", { large: true }),
            // A slicer is a dashboard item, so the command shows on a dashboard.
            available: (grid) => active_sheet_is_dashboard(grid),
          },
        ],
      },
      { id: "links", label: "Links", icon: "hyperlink", layout: "flow", controls: [hyperlink] },
      { id: "notes", label: "Notes", icon: "note", layout: "flow", controls: [note] },
    ],
  },
  {
    label: "Formulas",
    reduceOrder: ["formulaAuditing", "definedNames", "functionLibrary"],
    groups: [
      {
        id: "functionLibrary",
        label: "Function Library",
        icon: "insertFunction",
        layout: "flow",
        controls: [insert_function],
      },
      {
        id: "definedNames",
        label: "Defined Names",
        icon: "nameManager",
        layout: "flow",
        controls: [
          button("Name Manager", "nameManager", showNameManager, "view", { large: true }),
          button("Define Name", "defineName", showDefineName, "edit"),
        ],
      },
      {
        id: "formulaAuditing",
        label: "Formula Auditing",
        icon: "explainFormula",
        layout: "flow",
        controls: [
          button("Explain Formula", "explainFormula", showFormulaExplanation, "view", {
            large: true,
          }),
        ],
      },
    ],
  },
  {
    label: "Data",
    reduceOrder: [
      "export",
      "showHide",
      "outline",
      "dataTools",
      "queries",
      "getTransform",
      "sortFilter",
    ],
    groups: [
      {
        id: "getTransform",
        label: "Get & Transform Data",
        icon: "getData",
        layout: "flow",
        controls: [
          {
            ...button("Get Data", "getData", (grid) => show_query_panel(grid, true), "view", {
              large: true,
            }),
            available: queries_connected,
          },
        ],
      },
      {
        id: "queries",
        label: "Queries & Connections",
        icon: "queries",
        layout: "flow",
        controls: [
          {
            ...button("Refresh All", "refreshAll", refresh_all_queries, "view", { large: true }),
            available: queries_connected,
          },
          {
            ...button(
              "Queries & Connections",
              "queries",
              (grid) => show_query_panel(grid, false),
              "view",
            ),
            available: queries_connected,
          },
          {
            ...button(
              "Edit Links",
              "editLinks",
              (grid) => requestPanel(grid, (panels) => panels.openEditLinksPanel(grid)),
              "view",
            ),
            // As in Excel, the command shows only for a workbook with links.
            available: (grid) => (grid.store.getWorkbook().externalLinks?.length ?? 0) > 0,
          },
        ],
      },
      {
        id: "sortFilter",
        label: "Sort & Filter",
        icon: "sortFilter",
        layout: "flow",
        controls: [
          button("Sort A to Z", "sortAsc", (grid) => grid.actions.sort(true), "sortAsc", {
            large: true,
            flags: SORT,
          }),
          button("Sort Z to A", "sortDesc", (grid) => grid.actions.sort(false), "sortDesc", {
            large: true,
            flags: SORT,
          }),
          button("Custom Sort", "sortCustom", (grid) => grid.actions.customSort(), "edit", {
            large: true,
            flags: SORT,
          }),
          view_sort_button("Sort View A to Z", "sortViewAsc", true),
          view_sort_button("Sort View Z to A", "sortViewDesc", false),
          {
            ...button("Filter", "filter", (grid) => grid.actions.toggleAutoFilter(), "filter", {
              toggle: true,
              large: true,
            }),
            description: "Filter (Ctrl+Shift+L): filter buttons on the header row",
          },
          button("Clear", "clearFilter", (grid) => grid.actions.clearFilters()),
          button("Reapply", "reapplyFilter", (grid) => grid.actions.reapplyFilter()),
        ],
      },
      {
        id: "dataTools",
        label: "Data Tools",
        icon: "dataModel",
        layout: "flow",
        controls: [
          {
            ...button(
              "Data Validation",
              "dataValidation",
              (grid) => grid.actions.dataValidation(),
              "edit",
              {
                large: true,
              },
            ),
            description: "Data Validation: choose the values a cell takes",
          },
          {
            // Excel's "Manage Data Model" wraps to three lines under a large
            // glyph, so the label is short and the tooltip keeps Excel's name.
            ...button("Data Model", "dataModel", open_data_model, "view", { large: true }),
            description: "Manage Data Model",
            available: (grid) => workbook_table_count(grid) > 0,
          },
          {
            ...button("Relationships", "relationships", open_data_model, "view", { large: true }),
            available: (grid) => workbook_table_count(grid) > 1,
          },
          {
            ...button("Measures", "measure", open_measures, "view", { large: true }),
            description: "Manage Measures",
            available: (grid) => workbook_table_count(grid) > 0,
          },
        ],
      },
      {
        id: "outline",
        label: "Outline",
        icon: "groupRows",
        layout: "flow",
        controls: [
          button("Group", "groupRows", outline(true), "edit", { large: true }),
          button("Ungroup", "ungroupRows", outline(false), "edit", { large: true }),
        ],
      },
      {
        id: "showHide",
        label: "Show/Hide",
        icon: "hideRows",
        layout: "flow",
        controls: VISIBILITY_ITEMS.map((visibility) =>
          button(visibility.label, visibility.icon ?? "format", visibility.run),
        ),
      },
      {
        id: "export",
        label: "Export",
        icon: "exportCsv",
        layout: "flow",
        controls: [
          button("Export CSV", "exportCsv", (grid) => grid.actions.exportCsv(), "exportCsv", {
            flags: EXPORT,
          }),
          button("Export XLSX", "exportXlsx", (grid) => grid.actions.exportXlsx(), "exportXlsx", {
            flags: EXPORT,
          }),
        ],
      },
    ],
  },
  {
    label: "Review",
    reduceOrder: ["versionHistory"],
    groups: [
      {
        id: "versionHistory",
        label: "Version History",
        icon: "versionHistory",
        layout: "flow",
        controls: [
          {
            ...button(
              "Version History",
              "versionHistory",
              (grid) => grid.actions.versionHistory(),
              "versionHistory",
              { large: true },
            ),
            available: (grid) => !grid.getCommandState("versionHistory").disabled,
          },
          {
            ...button(
              "Save Version",
              "saveVersion",
              (grid) => grid.actions.saveVersion(),
              "saveVersion",
            ),
            available: (grid) => !grid.getCommandState("versionHistory").disabled,
          },
        ],
      },
    ],
  },
  {
    label: "View",
    reduceOrder: ["zoom", "freeze"],
    groups: [
      {
        id: "freeze",
        label: "Window",
        icon: "freeze",
        layout: "flow",
        controls: [
          {
            kind: "menu",
            id: "freezePanes",
            label: "Freeze Panes",
            icon: "freeze",
            availability: "view",
            large: true,
            items: [
              item("Freeze Panes", (grid) => grid.actions.freezePanes(), "freeze"),
              item("Freeze Top Row", (grid) => grid.setFrozen(1, 0), "freezeTopRow"),
              item("Freeze First Column", (grid) => grid.setFrozen(0, 1), "freezeFirstColumn"),
              item("Unfreeze Panes", (grid) => grid.setFrozen(0, 0), "unfreezePanes"),
            ],
          },
        ],
      },
      {
        id: "zoom",
        label: "Zoom",
        icon: "zoomIn",
        layout: "flow",
        controls: [{ kind: "zoom", id: "zoom" }],
      },
    ],
  },
  // Excel's contextual tab: it shows while the active cell is in a table,
  // because each of its commands is available only there.
  {
    label: "Table Design",
    shortLabel: "Table",
    reduceOrder: ["tableStyles", "tableStyleOptions", "properties"],
    groups: [
      {
        id: "properties",
        label: "Properties",
        icon: "resizeTable",
        layout: "flow",
        controls: [
          table_name,
          {
            ...button("Resize Table", "resizeTable", (grid) =>
              run_table_command(grid, (commands, host, table) =>
                commands.resizeTableCommand(host, table),
              ),
            ),
            available: in_table,
          },
        ],
      },
      {
        id: "tableStyleOptions",
        label: "Table Style Options",
        icon: "table",
        layout: "rows",
        rows: [
          [
            row_option("tableHeaderRow", "Header Row", "header"),
            style_option("tableFirstColumn", "First Column", "showFirstColumn"),
            filter_button,
          ],
          [
            row_option("tableTotalRow", "Total Row", "total"),
            style_option("tableLastColumn", "Last Column", "showLastColumn"),
          ],
          [
            style_option("tableBandedRows", "Banded Rows", "showRowStripes"),
            style_option("tableBandedColumns", "Banded Columns", "showColumnStripes"),
          ],
        ],
      },
      {
        id: "tableStyles",
        label: "Table Styles",
        icon: "formatAsTable",
        layout: "flow",
        controls: [{ ...table_styles("tableQuickStyles", "Quick Styles"), available: in_table }],
      },
    ],
  },
];
