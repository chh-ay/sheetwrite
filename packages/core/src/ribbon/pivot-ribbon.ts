// Excel's contextual PivotTable Analyze and Design tabs: they show while the
// active cell is in a worksheet pivot's output (see contextual-tabs.ts), in a
// grid with the pivots add-on. The commands change the pivot at the active
// cell through the public API, one undo step each, with Excel's update
// options (panels/pivot-update.ts). The dialogs are a chunk of their own
// (panels/pivot-dialogs.ts), loaded on the first command that opens one.

import { chartsInstalled } from "../chart-backend.js";
import { CHART_KINDS, type ChartType } from "../chart-kinds.js";
import { h } from "../dom.js";
import { loadedPanels, loadPanels, requestPanel } from "../panels/panel-loader.js";
import { pivotCellAt } from "../panels/pivot-cell.js";
import {
  clearedPivot,
  type GrandTotals,
  type PivotPart,
  pivotNameProblem,
  pivotPartRanges,
  withBlankRows,
  withGrandTotals,
  withRepeatLabels,
  withReportLayout,
  withSubtotals,
} from "../panels/pivot-dialog-model.js";
import { refreshPivot, updatePivot } from "../panels/pivot-update.js";
import { selectedPivot } from "../panels/selected-pivot.js";
import { type GridPivotDialogs, pivotDialogsOf } from "../pivot-dialog-host.js";
import { pivotRegion } from "../pivot-styles.js";
import { pivotsInstalled } from "../pivot-ui.js";
import { selectionCell } from "../selection.js";
import type { SheetId } from "../types/coordinates.js";
import type { Grid } from "../types/grid.js";
import type { PivotDefinition, PivotLayout, PivotStyle } from "../types/pivot.js";
import type {
  RibbonButtonSpec,
  RibbonCheckSpec,
  RibbonFieldSpec,
  RibbonGallerySpec,
  RibbonMenuItem,
  RibbonMenuSpec,
  RibbonTabSpec,
} from "./command-spec.js";
import { refreshAll } from "./refresh-all.js";
import { PIVOT_FILTER_CONTROLS } from "./slicer-ribbon.js";

/** The worksheet pivot at the active cell and the sheet that holds it. */
interface FocusPivot {
  readonly sheet: SheetId;
  readonly pivot: PivotDefinition;
}

/**
 * The pivot at the active cell, read from the workbook without a copy: the
 * ribbon reads it on every refresh, and a copy would clone its saved output.
 */
function focus_pivot(grid: Grid): FocusPivot | null {
  const placed = selectedPivot(grid);
  const cell = selectionCell(grid.getSelection());
  if (placed === null || cell === null) return null;
  const sheet = grid.store.getWorkbook().sheets.find((candidate) => candidate.id === cell.sheet);
  const pivot = sheet?.pivots?.find((candidate) => candidate.id === placed.id);
  return pivot === undefined ? null : { sheet: cell.sheet, pivot };
}

/** Whether the active cell is in a worksheet pivot of a grid with the pivots add-on. */
export function pivotSelected(grid: Grid): boolean {
  return pivotsInstalled() && selectedPivot(grid) !== null;
}

/** Change the pivot at the active cell as one undo step. */
function change_focus_pivot(grid: Grid, change: (pivot: PivotDefinition) => PivotDefinition) {
  const focus = focus_pivot(grid);
  if (focus === null) return null;
  return updatePivot(grid, focus.sheet, change(structuredClone(focus.pivot)));
}

/** The pivot dialog `open` names, on the pivot at the active cell; the grid loads the dialogs. */
function on_focus_pivot(
  grid: Grid,
  open: (dialogs: GridPivotDialogs, sheet: SheetId, id: string) => void,
): void {
  const focus = focus_pivot(grid);
  const dialogs = pivotDialogsOf(grid);
  if (focus !== null && dialogs !== undefined) open(dialogs, focus.sheet, focus.pivot.id);
}

const pivot_button = (
  id: RibbonButtonSpec["icon"],
  label: string,
  run: (grid: Grid) => unknown,
  options: Partial<
    Pick<RibbonButtonSpec, "large" | "description" | "availability" | "available">
  > = {},
): RibbonButtonSpec => ({
  kind: "button",
  id,
  label,
  icon: id,
  availability: "edit",
  run,
  ...options,
});

const menu_item = (
  label: string,
  icon: RibbonMenuItem["icon"],
  run: (grid: Grid) => unknown,
): RibbonMenuItem => ({ label, icon, run });

/** Analyze › PivotTable Name: renames the pivot, with Excel's refusals. */
const pivot_name: RibbonFieldSpec = {
  kind: "field",
  id: "pivotTableName",
  label: "PivotTable Name",
  chars: 12,
  availability: "edit",
  read: (grid) => focus_pivot(grid)?.pivot.name ?? "",
  apply: (grid, value) => {
    const focus = focus_pivot(grid);
    if (focus === null || value === focus.pivot.name) return null;
    const sheet_pivots = grid.store
      .getWorkbook()
      .sheets.find((sheet) => sheet.id === focus.sheet)?.pivots;
    const problem = pivotNameProblem(sheet_pivots ?? [], focus.pivot.id, value);
    if (problem !== null) return problem;
    const result = change_focus_pivot(grid, (pivot) => ({ ...pivot, name: value }));
    return result?.status === "rejected" ? (result.issues[0]?.message ?? null) : null;
  },
};

/**
 * Analyze › Field Settings: Value Field Settings for a value or its caption
 * at the active cell, Field Settings for a row or column field's label or
 * caption, and the field list for any other cell, as Excel.
 */
const field_settings = pivot_button("pivotFieldSettings", "Field Settings", (grid) => {
  const cell = selectionCell(grid.getSelection());
  const target = cell === null ? null : pivotCellAt(grid, cell);
  if (target === null) return;
  const { value, field } = target;
  if (value !== null) {
    on_focus_pivot(grid, (dialogs, sheet, id) => dialogs.valueFieldSettings(sheet, id, value));
  } else if (field !== null) {
    on_focus_pivot(grid, (dialogs, sheet, id) => dialogs.fieldSettings(sheet, id, field.field));
  } else {
    requestPanel(grid, (panels) => panels.openPivotPanel(grid, target.sheet, target.pivot.id));
  }
});

/** The pivot cell at the active cell, as the Group commands read it. */
const active_pivot_cell = (grid: Grid) => {
  const cell = selectionCell(grid.getSelection());
  return cell === null ? null : { cell, target: pivotCellAt(grid, cell) };
};

/**
 * Analyze › Group › Group Selection, Ungroup and Group Field, as Excel: the
 * selected items of a text field become a group, a date or number field
 * opens the Grouping dialog, and Ungroup undoes either.
 */
const group_selection: RibbonButtonSpec = {
  ...pivot_button("groupRows", "Group Selection", (grid) => {
    const active = active_pivot_cell(grid);
    if (active?.target) {
      requestPanel(grid, (panels) => panels.groupPivotSelectionAt(grid, active.cell));
    }
  }),
  id: "pivotGroupSelection",
};
const ungroup: RibbonButtonSpec = {
  ...pivot_button("ungroupRows", "Ungroup", (grid) => {
    const active = active_pivot_cell(grid);
    if (active?.target) requestPanel(grid, (panels) => panels.ungroupPivotAt(grid, active.cell));
  }),
  id: "pivotUngroup",
};
const group_field = pivot_button("pivotGroupField", "Group Field", (grid) => {
  const field = active_pivot_cell(grid)?.target?.field;
  if (field) on_focus_pivot(grid, (dialogs, sheet, id) => dialogs.grouping(sheet, id, field.field));
});

/**
 * Analyze › Calculations › Fields, Items, & Sets: Calculated Field…, which
 * a Data Model pivot does not have, as in Excel.
 */
const fields_items_sets: RibbonMenuSpec = {
  kind: "menu",
  id: "pivotFieldsItemsSets",
  label: "Fields, Items, & Sets",
  icon: "pivotCalculatedField",
  availability: "edit",
  large: true,
  items: [
    menu_item("Calculated Field…", "pivotCalculatedField", (grid) =>
      on_focus_pivot(grid, (dialogs, sheet, id) => dialogs.calculatedField(sheet, id)),
    ),
  ],
  available: (grid) => {
    const source = focus_pivot(grid)?.pivot.source;
    return source !== undefined && !("model" in source);
  },
};

const refresh_focus_pivot = (grid: Grid): void => {
  const focus = focus_pivot(grid);
  if (focus !== null) refreshPivot(grid, focus.sheet, focus.pivot);
};

/** Analyze › Refresh: the face refreshes this pivot; the menu also offers Refresh All. */
const refresh: RibbonMenuSpec = {
  kind: "menu",
  id: "refreshPivot",
  label: "Refresh",
  icon: "refreshPivot",
  availability: "edit",
  large: true,
  run: refresh_focus_pivot,
  items: [
    menu_item("Refresh", "refreshPivot", refresh_focus_pivot),
    menu_item("Refresh All", "refreshAll", refreshAll),
  ],
};

/** Analyze › Select: the parts of the pivot Excel's menu selects. */
const select_part =
  (part: PivotPart) =>
  (grid: Grid): void => {
    const focus = focus_pivot(grid);
    const result = focus === null ? null : grid.getPivotResult(focus.sheet, focus.pivot.id);
    if (focus === null || result === null) return;
    const ranges = pivotPartRanges(result, focus.sheet, part);
    const [first] = ranges;
    if (first === undefined) return;
    grid.setSelection(
      ranges.length === 1 ? { kind: "range", range: first } : { kind: "multi", ranges },
    );
  };

const select: RibbonMenuSpec = {
  kind: "menu",
  id: "selectPivot",
  label: "Select",
  // A menu face shows its usual pick, as Freeze Panes does.
  icon: "selectPivotEntire",
  availability: "view",
  items: [
    menu_item("Labels and Values", "selectPivotLabelsValues", select_part("labelsAndValues")),
    menu_item("Values", "selectPivotValues", select_part("values")),
    menu_item("Labels", "selectPivotLabels", select_part("labels")),
    menu_item("Entire PivotTable", "selectPivotEntire", select_part("entire")),
  ],
};

const clear: RibbonMenuSpec = {
  kind: "menu",
  id: "clearPivot",
  label: "Clear",
  icon: "clearPivot",
  availability: "edit",
  items: [
    menu_item("Clear All", "clearPivot", (grid) => change_focus_pivot(grid, clearedPivot)),
    menu_item("Clear Filters", "clearFilter", (grid) =>
      on_focus_pivot(grid, (dialogs, sheet, id) => dialogs.clearFilters(sheet, id)),
    ),
  ],
};

/**
 * Insert › PivotChart and Analyze › PivotChart: on a dashboard with a pivot,
 * or with the active cell in a worksheet pivot, a chart over that pivot. It
 * comes with the charts add-on, as Insert › Chart does.
 */
export const pivotChartMenu = (available: (grid: Grid) => boolean): RibbonMenuSpec => {
  const insert_of = (type: ChartType) => async (grid: Grid) =>
    (await loadPanels(grid)).insertPivotChart(grid, type);
  return {
    kind: "menu",
    id: "pivotChart",
    label: "PivotChart",
    icon: "pivotChart",
    availability: "newDashboard",
    large: true,
    run: insert_of({ kind: "column" }),
    // A PivotChart plots the pivot's values in one kind, so Combo is not
    // offered, and its series have no markers to give Radar with Markers.
    items: CHART_KINDS.filter(
      (type) => type.combo === undefined && type.radarStyle !== "markers",
    ).map((type) => ({
      label: type.label,
      icon: type.icon,
      run: insert_of(type),
    })),
    available: (grid) => chartsInstalled() && available(grid),
  };
};

/**
 * Insert › Recommended PivotTables, for the data Insert › PivotTable would
 * use, and Analyze › Recommended PivotTables, for the source of the pivot at
 * the active cell: Excel's suggested layouts.
 */
export const recommendedPivotsButton = (
  available: (grid: Grid) => boolean,
  ofFocusPivot: boolean,
): RibbonButtonSpec =>
  pivot_button(
    "recommendedPivots",
    "Recommended PivotTables",
    (grid) => {
      const focus = ofFocusPivot ? focus_pivot(grid) : null;
      if (ofFocusPivot && focus === null) return;
      pivotDialogsOf(grid)?.recommended(focus?.pivot.source, async (choice, fields) =>
        (await loadPanels(grid)).insertPivot(grid, { kind: "new-sheet" }, choice, fields),
      );
    },
    { large: true, available },
  );

/**
 * Whether a selected pivot cell shows the field list: true until Analyze ›
 * Field List or Hide Field List turns it off, which needs the panel chunk.
 */
function field_list_shown(grid: Grid): boolean {
  return loadedPanels(grid)?.pivotFieldListShown(grid) ?? true;
}

/** Analyze › Show › Field List: whether the field list shows beside a selected pivot. */
const field_list: RibbonButtonSpec = {
  ...pivot_button(
    "pivotFieldList",
    "Field List",
    (grid) =>
      // The panel chunk knows whether the list shows; before it loads, the
      // pressed state's default would turn a phone's first press into Hide.
      requestPanel(grid, (controller) =>
        controller.setPivotFieldListShown(grid, !controller.pivotFieldListShown(grid)),
      ),
    { large: true, availability: "view" },
  ),
  pressed: field_list_shown,
};

/** Analyze › Show › Field Headers: the "Row Labels" and field captions over the labels. */
const field_headers: RibbonButtonSpec = {
  ...pivot_button(
    "pivotFieldHeaders",
    "Field Headers",
    (grid) =>
      change_focus_pivot(grid, (pivot) => ({
        ...pivot,
        showFieldHeaders: pivot.showFieldHeaders === false,
      })),
    { large: true },
  ),
  pressed: (grid) => focus_pivot(grid)?.pivot.showFieldHeaders !== false,
};

/**
 * Excel's contextual PivotTable Analyze tab, named "PivotTable" on a narrow
 * ribbon, with Excel's groups in Excel's order.
 */
export const PIVOT_ANALYZE_TAB: RibbonTabSpec = {
  label: "PivotTable Analyze",
  shortLabel: "PivotTable",
  keyTip: "JT",
  contextual: pivotSelected,
  reduceOrder: [
    "pivotShow",
    "pivotTools",
    "pivotCalculations",
    "pivotActions",
    "pivotData",
    "pivotFilter",
    "pivotGroup",
    "activeField",
    "pivotTable",
  ],
  groups: [
    {
      id: "pivotTable",
      label: "PivotTable",
      icon: "pivotTable",
      layout: "flow",
      controls: [
        pivot_name,
        pivot_button("pivotTableOptions", "Options", (grid) =>
          on_focus_pivot(grid, (dialogs, sheet, id) => dialogs.options(sheet, id)),
        ),
      ],
    },
    {
      id: "activeField",
      label: "Active Field",
      icon: "pivotFieldSettings",
      layout: "flow",
      controls: [field_settings],
    },
    {
      id: "pivotGroup",
      label: "Group",
      icon: "groupRows",
      layout: "flow",
      controls: [group_selection, ungroup, group_field],
    },
    {
      id: "pivotFilter",
      label: "Filter",
      icon: "slicer",
      layout: "flow",
      controls: [...PIVOT_FILTER_CONTROLS],
    },
    {
      id: "pivotData",
      label: "Data",
      icon: "refreshPivot",
      layout: "flow",
      controls: [
        refresh,
        {
          ...pivot_button(
            "changeDataSource",
            "Change Data Source",
            (grid) =>
              on_focus_pivot(grid, (dialogs, sheet, id) => dialogs.changeDataSource(sheet, id)),
            { large: true },
          ),
          // A Data Model pivot reads the model's tables; Excel changes its connection instead.
          available: (grid) => {
            const source = focus_pivot(grid)?.pivot.source;
            return source !== undefined && !("model" in source);
          },
        },
      ],
    },
    {
      id: "pivotActions",
      label: "Actions",
      icon: "selectPivotEntire",
      layout: "flow",
      controls: [
        clear,
        select,
        pivot_button("movePivot", "Move PivotTable", (grid) =>
          on_focus_pivot(grid, (dialogs, sheet, id) => dialogs.move(sheet, id)),
        ),
      ],
    },
    {
      id: "pivotCalculations",
      label: "Calculations",
      icon: "pivotCalculatedField",
      layout: "flow",
      controls: [fields_items_sets],
    },
    {
      id: "pivotTools",
      label: "Tools",
      icon: "pivotChart",
      layout: "flow",
      controls: [pivotChartMenu(pivotSelected), recommendedPivotsButton(pivotSelected, true)],
    },
    {
      id: "pivotShow",
      label: "Show",
      icon: "pivotFieldList",
      layout: "flow",
      controls: [field_list, field_headers],
    },
  ],
};

/** Design › Subtotals: none, or every subtotal at the bottom or at the top of its group. */
const subtotals: RibbonMenuSpec = {
  kind: "menu",
  id: "pivotSubtotals",
  label: "Subtotals",
  icon: "pivotSubtotalsTop",
  availability: "edit",
  large: true,
  items: [
    menu_item("Do Not Show Subtotals", "pivotSubtotalsOff", (grid) =>
      change_focus_pivot(grid, (pivot) => withSubtotals(pivot, false)),
    ),
    menu_item("Show all Subtotals at Bottom of Group", "pivotSubtotalsBottom", (grid) =>
      change_focus_pivot(grid, (pivot) => withSubtotals(pivot, "bottom")),
    ),
    menu_item("Show all Subtotals at Top of Group", "pivotSubtotalsTop", (grid) =>
      change_focus_pivot(grid, (pivot) => withSubtotals(pivot, "top")),
    ),
  ],
};

const GRAND_TOTAL_ITEMS: readonly (readonly [string, RibbonMenuItem["icon"], GrandTotals])[] = [
  ["Off for Rows and Columns", "pivotGrandTotalsOff", "off"],
  ["On for Rows and Columns", "pivotGrandTotalsOn", "on"],
  ["On for Rows Only", "pivotGrandTotalsRows", "rows"],
  ["On for Columns Only", "pivotGrandTotalsColumns", "columns"],
];

const grand_totals: RibbonMenuSpec = {
  kind: "menu",
  id: "pivotGrandTotals",
  label: "Grand Totals",
  icon: "pivotGrandTotalsOn",
  availability: "edit",
  large: true,
  items: GRAND_TOTAL_ITEMS.map(([label, icon, choice]) =>
    menu_item(label, icon, (grid) =>
      change_focus_pivot(grid, (pivot) => withGrandTotals(pivot, choice)),
    ),
  ),
};

const LAYOUT_ITEMS: readonly (readonly [string, RibbonMenuItem["icon"], PivotLayout])[] = [
  ["Show in Compact Form", "pivotCompactForm", "compact"],
  ["Show in Outline Form", "pivotOutlineForm", "outline"],
  ["Show in Tabular Form", "pivotTabularForm", "tabular"],
];

/** Design › Report Layout: the form, then whether item labels repeat, as Excel's menu. */
const report_layout: RibbonMenuSpec = {
  kind: "menu",
  id: "pivotReportLayout",
  label: "Report Layout",
  icon: "pivotCompactForm",
  availability: "edit",
  large: true,
  items: [
    ...LAYOUT_ITEMS.map(([label, icon, layout]) =>
      menu_item(label, icon, (grid) =>
        change_focus_pivot(grid, (pivot) => withReportLayout(pivot, layout)),
      ),
    ),
    menu_item("Repeat All Item Labels", "pivotRepeatLabels", (grid) =>
      change_focus_pivot(grid, (pivot) => withRepeatLabels(pivot, true)),
    ),
    menu_item("Do Not Repeat Item Labels", "pivotNoRepeatLabels", (grid) =>
      change_focus_pivot(grid, (pivot) => withRepeatLabels(pivot, false)),
    ),
  ],
};

/** Design › Blank Rows: a blank line after each item of the outer row fields, or none. */
const blank_rows: RibbonMenuSpec = {
  kind: "menu",
  id: "pivotBlankRows",
  label: "Blank Rows",
  icon: "pivotBlankRows",
  availability: "edit",
  large: true,
  items: [
    menu_item("Insert Blank Line after Each Item", "pivotBlankRows", (grid) =>
      change_focus_pivot(grid, (pivot) => withBlankRows(pivot, true)),
    ),
    menu_item("Remove Blank Line after Each Item", "pivotNoBlankRows", (grid) =>
      change_focus_pivot(grid, (pivot) => withBlankRows(pivot, false)),
    ),
  ],
};

/** A PivotTable Style Options checkbox over one of the pivot's style flags. */
const style_option = (
  id: string,
  label: string,
  flag: "rowHeaders" | "columnHeaders" | "bandedRows" | "bandedColumns",
): RibbonCheckSpec => ({
  kind: "check",
  id,
  label,
  availability: "edit",
  read: (grid) => {
    const style = focus_pivot(grid)?.pivot.style;
    // A pivot without a style shows Excel's default: headers on, bands off.
    return flag === "rowHeaders" || flag === "columnHeaders"
      ? style?.[flag] !== false
      : style?.[flag] === true;
  },
  apply: (grid, checked) =>
    change_focus_pivot(grid, (pivot) => ({
      ...pivot,
      style: { ...(pivot.style ?? { name: DEFAULT_PIVOT_STYLE }), [flag]: checked },
    })),
});

/** The style Excel gives a new PivotTable, which a pivot without `style` shows. */
const DEFAULT_PIVOT_STYLE = "PivotStyleLight16";
/** The gallery's value for Excel's None: a style without a name. */
const NO_PIVOT_STYLE = "";

/** Thumbnail rows and columns: a header row, three item rows and a Grand Total row. */
const THUMBNAIL_ROWS = 5;
const THUMBNAIL_COLS = 4;

/** A picture of `name` (None when empty) over a small pivot, in the grid's theme. */
function pivot_thumbnail(grid: Grid, name: string): HTMLElement {
  const picture = h("span", { class: "sheetwrite-table-thumbnail", "aria-hidden": "true" });
  const style: PivotStyle = name === NO_PIVOT_STYLE ? {} : { name };
  const theme = grid.getTheme();
  const last_row = THUMBNAIL_ROWS - 1;
  const region = pivotRegion(
    "",
    {
      pivot: {
        id: "",
        name: "",
        source: { table: "" },
        anchor: { row: 0, col: 0 },
        rows: [0],
        columns: [],
        values: [],
        style,
      },
      row: 0,
      col: 0,
      shape: {
        error: 0,
        row: 0,
        col: 0,
        rows: THUMBNAIL_ROWS,
        cols: THUMBNAIL_COLS,
        headerRows: 1,
        labelCols: 1,
        pageRows: 0,
        reportCols: THUMBNAIL_COLS,
      },
      // Item rows sit one level down; the last row is the Grand Total.
      depthAt: (data_row) => (data_row === last_row - 1 ? 0 : 1),
      // A thumbnail draws no +/- buttons.
      buttonAt: () => false,
    },
    theme,
  );
  // None paints nothing of its own, so it shows the sheet's gridlines, as a
  // pivot without a style does; drawn bare it would be an empty tile.
  const gridlines = name === NO_PIVOT_STYLE ? `1px solid ${theme.gridLine}` : null;
  for (let row = 0; row < THUMBNAIL_ROWS; row++) {
    for (let col = 0; col < THUMBNAIL_COLS; col++) {
      const cell = h("span");
      const cell_style = region.styleAt(row, col);
      cell.style.backgroundColor = cell_style?.backgroundColor ?? theme.bg;
      for (const side of ["top", "bottom"] as const) {
        const line = cell_style?.border?.[side];
        if (line?.color !== undefined)
          cell.style.setProperty(`border-${side}`, `1px solid ${line.color}`);
      }
      if (gridlines !== null) {
        cell.style.borderRight = gridlines;
        cell.style.borderBottom = gridlines;
        if (row === 0) cell.style.borderTop = gridlines;
        if (col === 0) cell.style.borderLeft = gridlines;
      }
      picture.appendChild(cell);
    }
  }
  return picture;
}

/**
 * Design › PivotTable Styles: None and Excel's default style, the looks the
 * grid draws. A pivot keeps any other name a file gives it.
 */
const pivot_styles: RibbonGallerySpec = {
  kind: "gallery",
  id: "pivotStyles",
  label: "PivotTable Styles",
  icon: "pivotStyles",
  availability: "edit",
  sections: [
    {
      label: "Light",
      items: [
        { value: NO_PIVOT_STYLE, label: "None" },
        { value: DEFAULT_PIVOT_STYLE, label: "Pivot Style Light 16" },
      ],
    },
  ],
  thumbnail: pivot_thumbnail,
  selected: (grid) => {
    const focus = focus_pivot(grid);
    if (focus === null) return null;
    return focus.pivot.style === undefined
      ? DEFAULT_PIVOT_STYLE
      : (focus.pivot.style.name ?? NO_PIVOT_STYLE);
  },
  apply: (grid, value) =>
    change_focus_pivot(grid, (pivot) => {
      const { name: _name, ...options } = pivot.style ?? {};
      return { ...pivot, style: value === NO_PIVOT_STYLE ? options : { ...options, name: value } };
    }),
};

/** Excel's contextual PivotTable Design tab, named "Design" on a narrow ribbon. */
export const PIVOT_DESIGN_TAB: RibbonTabSpec = {
  label: "Design",
  keyTip: "JY",
  contextual: pivotSelected,
  reduceOrder: ["pivotStyles", "pivotStyleOptions", "pivotLayout"],
  groups: [
    {
      id: "pivotLayout",
      label: "Layout",
      icon: "pivotCompactForm",
      layout: "flow",
      controls: [subtotals, grand_totals, report_layout, blank_rows],
    },
    {
      id: "pivotStyleOptions",
      label: "PivotTable Style Options",
      icon: "pivotTable",
      layout: "rows",
      rows: [
        [
          style_option("pivotRowHeaders", "Row Headers", "rowHeaders"),
          style_option("pivotBandedRows", "Banded Rows", "bandedRows"),
        ],
        [
          style_option("pivotColumnHeaders", "Column Headers", "columnHeaders"),
          style_option("pivotBandedColumns", "Banded Columns", "bandedColumns"),
        ],
      ],
    },
    {
      id: "pivotStyles",
      label: "PivotTable Styles",
      icon: "pivotStyles",
      layout: "flow",
      controls: [pivot_styles],
    },
  ],
};
