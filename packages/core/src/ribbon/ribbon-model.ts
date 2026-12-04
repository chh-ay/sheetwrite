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
import type { CellTextRotation } from "../types/cell.js";
import type { ChartKind } from "../types/chart.js";
import type { BorderPreset, CommandFlags, Grid, GridCommandName } from "../types/grid.js";
import { xlsxImportCommand } from "../workbook-io.js";
import type {
  RibbonAvailability,
  RibbonButtonSpec,
  RibbonColorSpec,
  RibbonComboSpec,
  RibbonFormSpec,
  RibbonMenuItem,
  RibbonMenuSpec,
  RibbonPlacementSpec,
  RibbonTabSpec,
} from "./command-spec.js";
import { CONTEXTUAL_TABS } from "./contextual-tabs.js";
import { tableStyleGallery } from "./table-ribbon.js";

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
    keyTip?: string;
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
  options: { flags?: readonly (keyof CommandFlags)[]; keyTip?: string } = {},
): RibbonButtonSpec => button(label, icon, run, icon, { toggle: true, ...options });

const ALIGN: readonly (keyof CommandFlags)[] = ["align"];
const SORT: readonly (keyof CommandFlags)[] = ["sort"];
const EXPORT: readonly (keyof CommandFlags)[] = ["export"];

const item = (
  label: string,
  run: (grid: Grid) => unknown,
  icon?: IconName,
  key_tip?: string,
): RibbonMenuItem => ({
  label,
  run,
  ...(icon === undefined ? {} : { icon }),
  ...(key_tip === undefined ? {} : { keyTip: key_tip }),
});

const BORDER_ITEMS: readonly [string, IconName, BorderPreset, string][] = [
  ["Bottom Border", "borderBottom", "bottom", "O"],
  ["Top Border", "borderTop", "top", "P"],
  ["Left Border", "borderLeft", "left", "L"],
  ["Right Border", "borderRight", "right", "R"],
  ["No Border", "borderNone", "none", "N"],
  ["All Borders", "borderAll", "all", "A"],
  ["Outside Borders", "borderOutside", "outside", "S"],
  ["Thick Outside Borders", "borderThickOutside", "thickOutside", "T"],
];

/**
 * Turns the selection's text to `rotation`, or back to horizontal when the
 * active cell already has it, as Excel's Orientation choices do.
 */
const turn_text =
  (rotation: CellTextRotation) =>
  (grid: Grid): void =>
    grid.actions.setTextRotation(
      grid.getFocusCellStyle().textRotation === rotation ? null : rotation,
    );

/** Excel's Home › Alignment › Orientation. */
const orientation: RibbonMenuSpec = {
  kind: "menu",
  id: "orientation",
  flags: ALIGN,
  label: "Orientation",
  icon: "angleCounterclockwise",
  availability: "edit",
  keyTip: "FQ",
  items: [
    item("Angle Counterclockwise", turn_text(45), "angleCounterclockwise", "O"),
    item("Angle Clockwise", turn_text(-45), "angleClockwise", "L"),
    item("Vertical Text", turn_text("vertical"), "verticalText", "V"),
    item("Rotate Text Up", turn_text(90), "rotateTextUp", "U"),
    item("Rotate Text Down", turn_text(-90), "rotateTextDown", "D"),
    item(
      "Format Cell Alignment",
      (grid) => grid.actions.formatCells({ tab: "alignment" }),
      "formatCells",
      "M",
    ),
  ],
};

const INSERT_ITEMS: readonly RibbonMenuItem[] = [
  item("Insert Cells…", (grid) => grid.actions.insertCells({ ask: true }), "insertCells", "I"),
  // Excel's Insert Sheet Rows and Insert Sheet Columns insert above and to the left.
  item("Insert Rows Above", (grid) => grid.actions.insertRowAbove(), "insert", "R"),
  item("Insert Rows Below", (grid) => grid.actions.insertRowBelow(), "insert"),
  item("Insert Columns Left", (grid) => grid.actions.insertColumnLeft(), "insertColumns", "C"),
  item("Insert Columns Right", (grid) => grid.actions.insertColumnRight(), "insertColumns"),
];

const DELETE_ITEMS: readonly RibbonMenuItem[] = [
  item("Delete Cells…", (grid) => grid.actions.deleteCells({ ask: true }), "deleteCells", "D"),
  item("Delete Sheet Rows", (grid) => grid.actions.deleteRow(), "delete", "R"),
  item("Delete Sheet Columns", (grid) => grid.actions.deleteColumn(), "deleteColumns", "C"),
];

// Excel lists these under Format › Hide & Unhide (U), so U and the item's
// letter run them from the flat list as they do in Excel.
const VISIBILITY_ITEMS: readonly RibbonMenuItem[] = [
  item("Hide Rows", (grid) => grid.actions.hideRows(), "hideRows", "UR"),
  item("Unhide Rows", (grid) => grid.actions.showRows(), "unhideRows", "UO"),
  item("Hide Columns", (grid) => grid.actions.hideColumns(), "hideColumns", "UC"),
  item("Unhide Columns", (grid) => grid.actions.showColumns(), "unhideColumns", "UL"),
];

const SORT_ITEMS: readonly RibbonMenuItem[] = [
  item("Sort A to Z", (grid) => grid.actions.sort(true), "sortAsc", "S"),
  item("Sort Z to A", (grid) => grid.actions.sort(false), "sortDesc", "O"),
  item("Custom Sort…", (grid) => grid.actions.customSort(), "sortCustom", "U"),
  item("Sort View A to Z", (grid) => grid.actions.sortView(true), "sortView"),
  item("Sort View Z to A", (grid) => grid.actions.sortView(false), "sortView"),
  item("Filter", (grid) => grid.actions.toggleAutoFilter(), "filter", "F"),
  item("Clear", (grid) => grid.actions.clearFilters(), "clearFilter", "C"),
  item("Reapply", (grid) => grid.actions.reapplyFilter(), "reapplyFilter", "Y"),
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
  keyTip: "FF",
  label: "Font",
  chars: 14,
  availability: "edit",
  options: FONT_FAMILIES,
  previewFont: true,
  // Unstyled cells show the font they paint with, as Excel shows the Normal style's.
  read: (focus) => focus.style.fontFamily ?? focus.defaultFontFamily ?? "",
  apply: (grid, value) => {
    const family = value.trim();
    grid.actions.setFontFamily(family === "" ? null : family);
    return true;
  },
};

const font_size: RibbonComboSpec = {
  kind: "combo",
  id: "fontSize",
  keyTip: "FS",
  label: "Font Size",
  chars: 2,
  availability: "edit",
  options: FONT_SIZES_PT.map(String),
  read: (focus) => {
    const size = focus.style.fontSize ?? focus.defaultFontPx;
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
  keyTip: "N",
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
  keyTip: "FC",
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
  keyTip: "H",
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
  keyTip: "I",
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
  keyTip: "V",
  label: "PivotTable",
  icon: "pivotTable",
  unavailable: (grid) => (pivotsAvailable(grid) ? null : PIVOT_NEEDS_FULL_ENGINE),
  submit: async (grid, destination, source) =>
    (await loadPanels(grid)).insertPivot(grid, destination, source),
};

/** Insert › Tables › Table: Excel's Create Table dialog over the data around the selection. */
const table: RibbonButtonSpec = {
  ...button("Table", "table", (grid) => grid.actions.createTable(), "edit", {
    large: true,
    keyTip: "T",
  }),
  id: "createTable",
  description: "Table: organize and analyze related data",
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
  keyTip: "F",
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
    keyTip: "F",
    reduceOrder: ["options", "import"],
    groups: [
      {
        id: "import",
        label: "Import",
        icon: "importXlsx",
        layout: "flow",
        // Excel's File › Open.
        controls: [{ ...xlsxImportCommand, keyTip: "O" }],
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
            { large: true, flags: ["keyboardSettings"], keyTip: "T" },
          ),
        ],
      },
    ],
  },
  {
    label: "Home",
    keyTip: "H",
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
            keyTip: "V",
            run: (grid) => grid.actions.paste(),
            items: [
              item("Paste", (grid) => grid.actions.paste(), "paste", "P"),
              item("Values", (grid) => grid.actions.pasteValues(), "pasteValues", "V"),
              item(
                "Formulas",
                (grid) => grid.actions.pasteSpecial({ paste: "formulas" }),
                "pasteFormulas",
                "F",
              ),
              item(
                "Formatting",
                (grid) => grid.actions.pasteSpecial({ paste: "formats" }),
                "pasteFormatting",
                "R",
              ),
              item(
                "Transpose",
                (grid) => grid.actions.pasteSpecial({ transpose: true }),
                "pasteTranspose",
                "T",
              ),
              item(
                "Paste Link",
                (grid) => grid.actions.pasteSpecial({ link: true }),
                "pasteLink",
                "N",
              ),
              item(
                "Paste Special…",
                (grid) => grid.actions.pasteSpecial({ ask: true }),
                "pasteSpecial",
                "S",
              ),
            ],
          },
          button("Cut", "cut", (grid) => grid.actions.cut(), "edit", { keyTip: "X" }),
          // Excel's Copy is a split button, C then C copies.
          button("Copy", "copy", (grid) => grid.actions.copy(), "view", { keyTip: "CC" }),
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
            button(
              "Increase Font Size",
              "fontGrow",
              (grid) => grid.actions.stepFontSize(1),
              "edit",
              {
                keyTip: "FG",
              },
            ),
            button(
              "Decrease Font Size",
              "fontShrink",
              (grid) => grid.actions.stepFontSize(-1),
              "edit",
              { keyTip: "FK" },
            ),
          ],
          [
            toggle("Bold", "bold", (grid) => grid.actions.toggleBold(), {
              flags: ["bold"],
              keyTip: "1",
            }),
            toggle("Italic", "italic", (grid) => grid.actions.toggleItalic(), {
              flags: ["italic"],
              keyTip: "2",
            }),
            toggle("Underline", "underline", (grid) => grid.actions.toggleUnderline(), {
              flags: ["bold", "italic"],
              keyTip: "3",
            }),
            // Excel's ribbon has no Strikethrough, so it has no KeyTip.
            toggle("Strikethrough", "strikethrough", (grid) => grid.actions.toggleStrikethrough(), {
              flags: ["bold", "italic"],
            }),
            {
              kind: "menu",
              id: "border",
              flags: ["border"],
              label: "Borders",
              icon: "borderBottom",
              availability: "edit",
              keyTip: "B",
              run: (grid) => grid.actions.setBorders("bottom"),
              items: BORDER_ITEMS.map(([label, icon, preset, key_tip]) =>
                item(label, (grid) => grid.actions.setBorders(preset), icon, key_tip),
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
            toggle("Top Align", "alignTop", (grid) => grid.actions.setVerticalAlign("top"), {
              flags: ALIGN,
              keyTip: "AT",
            }),
            toggle(
              "Middle Align",
              "alignMiddle",
              (grid) => grid.actions.setVerticalAlign("middle"),
              { flags: ALIGN, keyTip: "AM" },
            ),
            toggle(
              "Bottom Align",
              "alignBottom",
              (grid) => grid.actions.setVerticalAlign("bottom"),
              { flags: ALIGN, keyTip: "AB" },
            ),
            orientation,
            toggle("Wrap Text", "wrap", (grid) => grid.actions.toggleWrap(), { keyTip: "W" }),
          ],
          [
            toggle("Align Left", "alignLeft", (grid) => grid.actions.setAlign("left"), {
              flags: ALIGN,
              keyTip: "AL",
            }),
            toggle("Center", "alignCenter", (grid) => grid.actions.setAlign("center"), {
              flags: ALIGN,
              keyTip: "AC",
            }),
            toggle("Align Right", "alignRight", (grid) => grid.actions.setAlign("right"), {
              flags: ALIGN,
              keyTip: "AR",
            }),
            button(
              "Decrease Indent",
              "decreaseIndent",
              (grid) => grid.actions.stepIndent(-1),
              "edit",
              { flags: ALIGN, keyTip: "AO" },
            ),
            button(
              "Increase Indent",
              "increaseIndent",
              (grid) => grid.actions.stepIndent(1),
              "edit",
              { flags: ALIGN, keyTip: "AI" },
            ),
            {
              kind: "menu",
              id: "mergeAndCenter",
              flags: ["merge"],
              label: "Merge & Center",
              icon: "mergeAndCenter",
              availability: "edit",
              keyTip: "M",
              run: (grid) => grid.actions.mergeAndCenter({ ask: true }),
              items: [
                item(
                  "Merge & Center",
                  (grid) => grid.actions.mergeAndCenter({ ask: true }),
                  "mergeAndCenter",
                  "C",
                ),
                item("Merge Cells", (grid) => grid.actions.merge({ ask: true }), "merge", "M"),
                item("Unmerge Cells", (grid) => grid.actions.unmerge(), "unmerge", "U"),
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
            button(
              "Accounting Number Format",
              "currency",
              (grid) => grid.actions.setNumberFormat(ACCOUNTING_FORMAT),
              "edit",
              { keyTip: "AN" },
            ),
            button(
              "Percent Style",
              "percent",
              (grid) => grid.actions.setNumberFormat(PERCENT_FORMAT),
              "edit",
              { keyTip: "P" },
            ),
            button(
              "Comma Style",
              "comma",
              (grid) => grid.actions.setNumberFormat(COMMA_FORMAT),
              "edit",
              { keyTip: "K" },
            ),
            button(
              "Increase Decimal",
              "decimalIncrease",
              (grid) => grid.actions.stepDecimals(1),
              "edit",
              { keyTip: "0" },
            ),
            button(
              "Decrease Decimal",
              "decimalDecrease",
              (grid) => grid.actions.stepDecimals(-1),
              "edit",
              { keyTip: "9" },
            ),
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
        controls: [{ ...tableStyleGallery("formatAsTable", "Format as Table"), keyTip: "T" }],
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
            keyTip: "I",
            items: INSERT_ITEMS,
          },
          {
            kind: "menu",
            id: "delete",
            label: "Delete",
            icon: "delete",
            availability: "edit",
            large: true,
            keyTip: "D",
            items: DELETE_ITEMS,
          },
          {
            kind: "menu",
            id: "format",
            label: "Format",
            icon: "format",
            availability: "edit",
            large: true,
            keyTip: "O",
            items: [
              item(
                "AutoFit Row Height",
                (grid) => grid.actions.autoFitRows(),
                "autoFitRowHeight",
                "A",
              ),
              item(
                "AutoFit Column Width",
                (grid) => grid.actions.autoFitColumns(),
                "autoFitColumnWidth",
                "I",
              ),
              ...VISIBILITY_ITEMS,
              item("Format Cells…", (grid) => grid.actions.formatCells(), "formatCells", "E"),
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
          // Excel's AutoSum is a split button: U opens it and S picks Sum.
          button("AutoSum", "autoSum", (grid) => grid.actions.autoSum(), "edit", { keyTip: "US" }),
          {
            kind: "menu",
            id: "clear",
            flags: ["clearFormat"],
            label: "Clear",
            icon: "clear",
            availability: "edit",
            keyTip: "E",
            items: [
              item("Clear All", (grid) => grid.actions.clearAll(), "clear", "A"),
              item("Clear Formats", (grid) => grid.actions.clearFormat(), "clearFormat", "F"),
              item("Clear Contents", (grid) => grid.actions.clearContents(), "clearContents", "C"),
            ],
          },
          {
            kind: "menu",
            id: "sortFilter",
            flags: SORT,
            label: "Sort & Filter",
            icon: "sortFilter",
            availability: "edit",
            keyTip: "S",
            items: SORT_ITEMS,
          },
          // Excel's Find & Select menu is FD, and its Find is F.
          button("Find", "find", (grid) => grid.actions.find(), "view", { keyTip: "FDF" }),
        ],
      },
    ],
  },
  {
    label: "Insert",
    keyTip: "N",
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
            ...button("Slicer", "slicer", insert_slicer, "newDashboard", {
              large: true,
              keyTip: "SF",
            }),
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
    keyTip: "M",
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
          button("Name Manager", "nameManager", showNameManager, "view", {
            large: true,
            keyTip: "N",
          }),
          // Excel's Define Name is a split button: M opens it and D picks Define Name.
          button("Define Name", "defineName", showDefineName, "edit", { keyTip: "MD" }),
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
    keyTip: "A",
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
              keyTip: "PN",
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
            // Excel's Refresh All is a split button: R opens it and A refreshes all.
            ...button("Refresh All", "refreshAll", refresh_all_queries, "view", {
              large: true,
              keyTip: "RA",
            }),
            available: queries_connected,
          },
          {
            ...button(
              "Queries & Connections",
              "queries",
              (grid) => show_query_panel(grid, false),
              "view",
              { keyTip: "O" },
            ),
            available: queries_connected,
          },
          {
            ...button(
              "Edit Links",
              "editLinks",
              (grid) => requestPanel(grid, (panels) => panels.openEditLinksPanel(grid)),
              "view",
              { keyTip: "K" },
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
            keyTip: "SA",
          }),
          button("Sort Z to A", "sortDesc", (grid) => grid.actions.sort(false), "sortDesc", {
            large: true,
            flags: SORT,
            keyTip: "SD",
          }),
          button("Custom Sort", "sortCustom", (grid) => grid.actions.customSort(), "edit", {
            large: true,
            flags: SORT,
            keyTip: "SS",
          }),
          view_sort_button("Sort View A to Z", "sortViewAsc", true),
          view_sort_button("Sort View Z to A", "sortViewDesc", false),
          {
            ...button("Filter", "filter", (grid) => grid.actions.toggleAutoFilter(), "filter", {
              toggle: true,
              large: true,
              keyTip: "T",
            }),
            description: "Filter (Ctrl+Shift+L): filter buttons on the header row",
          },
          button("Clear", "clearFilter", (grid) => grid.actions.clearFilters(), "edit", {
            keyTip: "C",
          }),
          button("Reapply", "reapplyFilter", (grid) => grid.actions.reapplyFilter(), "edit", {
            keyTip: "Y",
          }),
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
              // Excel's Data Validation is a split button: V opens it and V picks Data Validation.
              { large: true, keyTip: "VV" },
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
          // Excel's Group and Ungroup are split buttons: G then G groups, U then U ungroups.
          button("Group", "groupRows", outline(true), "edit", { large: true, keyTip: "GG" }),
          button("Ungroup", "ungroupRows", outline(false), "edit", { large: true, keyTip: "UU" }),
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
    keyTip: "R",
    reduceOrder: ["versionHistory", "notes"],
    groups: [
      // Excel's Review › Notes: Excel 365 lists these under one Notes
      // dropdown; as buttons, Show/Hide Note and Show All Notes show their state.
      {
        id: "notes",
        label: "Notes",
        icon: "note",
        layout: "flow",
        controls: [
          {
            ...button("New Note", "note", (grid) => grid.actions.editNote(), "edit", {
              large: true,
            }),
            // "note" is the Insert › Notes form's id.
            id: "newNote",
          },
          button("Previous Note", "previousNote", (grid) => grid.actions.previousNote(), "view"),
          button("Next Note", "nextNote", (grid) => grid.actions.nextNote(), "view"),
          toggle("Show/Hide Note", "showHideNote", (grid) => grid.actions.showHideNote()),
          toggle("Show All Notes", "showAllNotes", (grid) => grid.actions.showAllNotes()),
        ],
      },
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
    keyTip: "W",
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
            keyTip: "F",
            // Excel shows Unfreeze Panes in Freeze Panes' place, with its F.
            items: [
              item("Freeze Panes", (grid) => grid.actions.freezePanes(), "freeze", "F"),
              item("Freeze Top Row", (grid) => grid.setFrozen(1, 0), "freezeTopRow", "R"),
              item("Freeze First Column", (grid) => grid.setFrozen(0, 1), "freezeFirstColumn", "C"),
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
  ...CONTEXTUAL_TABS,
];
