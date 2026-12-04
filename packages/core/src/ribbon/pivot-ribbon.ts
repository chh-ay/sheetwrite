// Excel's contextual PivotTable Analyze and Design tabs: they show while the
// active cell is in a worksheet pivot's output (see contextual-tabs.ts). The
// commands change the pivot at the active cell through the public API, one
// undo step each, with Excel's update options (panels/pivot-update.ts). The
// dialogs are a chunk of their own (panels/pivot-dialogs.ts), loaded on the
// first command that opens one.

import { CHART_KINDS } from "../chart-kinds.js";
import {
  loadPanels,
  pivotFieldListShown,
  requestPanel,
  setPivotFieldListShown,
} from "../panels/panel-loader.js";
import { pivotCellAt } from "../panels/pivot-cell.js";
import {
  clearedPivot,
  type GrandTotals,
  type PivotPart,
  pivotNameProblem,
  pivotPartRanges,
  withGrandTotals,
} from "../panels/pivot-dialog-model.js";
import { refreshPivot, updatePivot } from "../panels/pivot-update.js";
import { selectedPivot } from "../panels/selected-pivot.js";
import { pivotRegion } from "../pivot-styles.js";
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

/** Change the pivot at the active cell as one undo step. */
function change_focus_pivot(grid: Grid, change: (pivot: PivotDefinition) => PivotDefinition) {
  const focus = focus_pivot(grid);
  if (focus === null) return null;
  return updatePivot(grid, focus.sheet, change(structuredClone(focus.pivot)));
}

/**
 * Run `open` on the pivot at the active cell. Each caller imports the pivot
 * dialogs, a chunk of their own, so a grid that never opens one never
 * fetches it.
 */
async function on_focus_pivot(
  grid: Grid,
  open: (focus: FocusPivot) => Promise<unknown>,
): Promise<void> {
  const focus = focus_pivot(grid);
  if (focus !== null) await open(focus);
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
 * at the active cell; the field list, which holds a row or column field's
 * settings, for any other cell.
 */
const field_settings = pivot_button("pivotFieldSettings", "Field Settings", (grid) => {
  const cell = selectionCell(grid.getSelection());
  const target = cell === null ? null : pivotCellAt(grid, cell);
  if (target === null) return;
  const value = target.value;
  if (value === null) {
    requestPanel(grid, (panels) => panels.openPivotPanel(grid, target.sheet, target.pivot.id));
    return;
  }
  return on_focus_pivot(grid, async ({ sheet, pivot }) =>
    (await import("../panels/pivot-dialogs.js")).openValueFieldSettings(
      grid,
      sheet,
      pivot.id,
      value,
    ),
  );
});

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
      on_focus_pivot(grid, async ({ sheet, pivot }) =>
        (await import("../panels/pivot-dialogs.js")).clearPivotFilters(grid, sheet, pivot.id),
      ),
    ),
  ],
};

/**
 * Insert › PivotChart and Analyze › PivotChart: on a dashboard with a pivot,
 * or with the active cell in a worksheet pivot, a chart over that pivot.
 */
export const pivotChartMenu = (available: (grid: Grid) => boolean): RibbonMenuSpec => {
  const insert_of = (kind: (typeof CHART_KINDS)[number]["kind"]) => async (grid: Grid) =>
    (await loadPanels(grid)).insertPivotChart(grid, kind);
  return {
    kind: "menu",
    id: "pivotChart",
    label: "PivotChart",
    icon: "pivotChart",
    availability: "newDashboard",
    large: true,
    run: insert_of("column"),
    items: CHART_KINDS.map(({ kind, label, icon }) => ({ label, icon, run: insert_of(kind) })),
    available,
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
    async (grid) => {
      const focus = ofFocusPivot ? focus_pivot(grid) : null;
      if (ofFocusPivot && focus === null) return;
      // A chunk of its own, so a grid that never opens a pivot dialog never fetches it.
      const dialogs = await import("../panels/pivot-dialogs.js");
      await dialogs.openRecommendedPivots(grid, focus?.pivot.source, async (choice, fields) =>
        (await loadPanels(grid)).insertPivot(grid, { kind: "new-sheet" }, choice, fields),
      );
    },
    { large: true, available },
  );

/** Analyze › Show › Field List: whether the field list shows beside a selected pivot. */
const field_list: RibbonButtonSpec = {
  ...pivot_button(
    "pivotFieldList",
    "Field List",
    (grid) => setPivotFieldListShown(grid, !pivotFieldListShown(grid)),
    { large: true, availability: "view" },
  ),
  pressed: pivotFieldListShown,
};

/**
 * Excel's contextual PivotTable Analyze tab, named "PivotTable" on a narrow
 * ribbon. Groups Excel shows that need features Sheetwrite does not have
 * yet (Group, Filter, Calculations) are left out rather than shown dead.
 */
export const PIVOT_ANALYZE_TAB: RibbonTabSpec = {
  label: "PivotTable Analyze",
  shortLabel: "PivotTable",
  contextual: (grid) => selectedPivot(grid) !== null,
  reduceOrder: [
    "pivotShow",
    "pivotTools",
    "pivotActions",
    "pivotData",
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
          on_focus_pivot(grid, async ({ sheet, pivot }) =>
            (await import("../panels/pivot-dialogs.js")).openPivotOptions(grid, sheet, pivot.id),
          ),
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
              on_focus_pivot(grid, async ({ sheet, pivot }) =>
                (await import("../panels/pivot-dialogs.js")).openChangeDataSource(
                  grid,
                  sheet,
                  pivot.id,
                ),
              ),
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
          on_focus_pivot(grid, async ({ sheet, pivot }) =>
            (await import("../panels/pivot-dialogs.js")).openMovePivot(grid, sheet, pivot.id),
          ),
        ),
      ],
    },
    {
      id: "pivotTools",
      label: "Tools",
      icon: "pivotChart",
      layout: "flow",
      controls: [
        pivotChartMenu((grid) => selectedPivot(grid) !== null),
        recommendedPivotsButton((grid) => selectedPivot(grid) !== null, true),
      ],
    },
    {
      id: "pivotShow",
      label: "Show",
      icon: "pivotFieldList",
      layout: "flow",
      controls: [field_list],
    },
  ],
};

/** Design › Subtotals: none, or every subtotal where the layout puts them. */
const subtotals: RibbonMenuSpec = {
  kind: "menu",
  id: "pivotSubtotals",
  label: "Subtotals",
  icon: "pivotSubtotalsTop",
  availability: "edit",
  large: true,
  items: (grid) => {
    // Compact form shows subtotals at the top of each group, tabular form at the bottom.
    const at_top = focus_pivot(grid)?.pivot.layout !== "tabular";
    return [
      menu_item("Do Not Show Subtotals", "pivotSubtotalsOff", (target) =>
        change_focus_pivot(target, (pivot) => ({ ...pivot, subtotals: false })),
      ),
      menu_item(
        at_top ? "Show all Subtotals at Top of Group" : "Show all Subtotals at Bottom of Group",
        at_top ? "pivotSubtotalsTop" : "pivotSubtotalsBottom",
        (target) => change_focus_pivot(target, (pivot) => ({ ...pivot, subtotals: true })),
      ),
    ];
  },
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
  ["Show in Tabular Form", "pivotTabularForm", "tabular"],
];

const report_layout: RibbonMenuSpec = {
  kind: "menu",
  id: "pivotReportLayout",
  label: "Report Layout",
  icon: "pivotCompactForm",
  availability: "edit",
  large: true,
  items: LAYOUT_ITEMS.map(([label, icon, layout]) =>
    menu_item(label, icon, (grid) => change_focus_pivot(grid, (pivot) => ({ ...pivot, layout }))),
  ),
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
  const picture = document.createElement("span");
  picture.className = "sheetwrite-table-thumbnail";
  picture.setAttribute("aria-hidden", "true");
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
      },
      // Item rows sit one level down; the last row is the Grand Total.
      depthAt: (data_row) => (data_row === last_row - 1 ? 0 : 1),
    },
    theme,
  );
  for (let row = 0; row < THUMBNAIL_ROWS; row++) {
    for (let col = 0; col < THUMBNAIL_COLS; col++) {
      const cell = document.createElement("span");
      const cell_style = region.styleAt(row, col);
      cell.style.backgroundColor = cell_style?.backgroundColor ?? theme.bg;
      for (const side of ["top", "bottom"] as const) {
        const line = cell_style?.border?.[side];
        if (line?.color !== undefined)
          cell.style.setProperty(`border-${side}`, `1px solid ${line.color}`);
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
  contextual: (grid) => selectedPivot(grid) !== null,
  reduceOrder: ["pivotStyles", "pivotStyleOptions", "pivotLayout"],
  groups: [
    {
      id: "pivotLayout",
      label: "Layout",
      icon: "pivotCompactForm",
      layout: "flow",
      controls: [subtotals, grand_totals, report_layout],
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
