// Opens the side panels (Chart, PivotTable Fields, Explain Formula, Name
// Manager, Measures, Data Model, Insert Slicers, Insert KPI Card) and runs
// the Insert › Chart, Insert › PivotChart and Insert › PivotTable commands.
// This module is the panel chunk: panel-loader.ts loads it on first use and
// attaches it once per grid. The Sort, Queries & Connections, Edit Links and
// Version History panels are chunks of their own (`open_lazy_panel`).
// Everything goes through the public Grid API, and Insert › Chart also reads
// the cells in view (visible-cells.ts).

import { type ChartType, withChartType } from "../chart-kinds.js";
import { isDashboard } from "../dashboard.js";
import { firstFreeBox } from "../dashboard/dashboard-layout.js";
import { h } from "../dom.js";
import { pivotDialogsOf } from "../pivot-dialog-host.js";
import type { PlacedPivot } from "../pivot-ui.js";
import { selectionCell } from "../selection.js";
import { newSheetShape, nextSheetName } from "../sheet-commands.js";
import { takenSheetIds } from "../store/engine-registry.js";
import type { ChartDefinition, ChartRef } from "../types/chart.js";
import type { CellAddress, SheetId } from "../types/coordinates.js";
import type { DashboardItem } from "../types/dashboard.js";
import type { SheetSnapshot } from "../types/document.js";
import type { ContextMenuItem, Grid, GridPanel, IconOverrides } from "../types/grid.js";
import type { PivotDefinition } from "../types/pivot.js";
import type { SheetSlicer } from "../types/slicer.js";
import { visibleCellsOf } from "../visible-cells.js";
import { openChartElements } from "./chart-elements.js";
import {
  chartAnchorInView,
  chartFromRange,
  chartSourceReader,
  DEFAULT_CHART_HEIGHT,
  DEFAULT_CHART_WIDTH,
  nextChartId,
  selectionRanges,
} from "./chart-model.js";
import { chartPanel } from "./chart-panel.js";
import { explainPanel } from "./explain-panel.js";
import { type ChartFormatElement, formatChartPanel } from "./format-chart-panel.js";
import {
  type FunctionArgumentsOptions,
  functionArgumentsPanel,
} from "./function-arguments-panel.js";
import { hierarchyPanel } from "./hierarchy-panel.js";
import { kpiPanel } from "./kpi-panel.js";
import { calculatedColumnPanel, measurePanel } from "./measure-panel.js";
import { namePanel } from "./name-panel.js";
import { rejectionMessage } from "./panel-dom.js";
import {
  editPivotCell,
  groupPivotSelectionAt,
  type PivotFieldListHooks,
  pivotDataFormula,
  pivotDoubleClick,
  pivotMenuItems,
  togglePivotItemAt,
  ungroupPivotAt,
} from "./pivot-actions.js";
import { nextPivotIdentity } from "./pivot-model.js";
import { pivotPanel } from "./pivot-panel.js";
import { type PivotSourceChoice, pivotSourceText, resolvePivotSource } from "./pivot-source.js";
import { autofitPivot } from "./pivot-update.js";
import { parseRangeText } from "./range-text.js";
import { relationshipPanel } from "./relationship-panel.js";
import { selectedPivot } from "./selected-pivot.js";
import { slicerPanel } from "./slicer-panel.js";
import {
  filterConnectionsPanel,
  insertSlicerPanel,
  reportConnectionsPanel,
  slicerSettingsPanel,
} from "./worksheet-slicer-panel.js";

/** What the open panel shows, so selection changes can switch or close it. */
type OpenPanel =
  | {
      readonly kind: "chart" | "formatChart" | "pivot";
      readonly sheet: SheetId;
      readonly id: string;
    }
  | {
      readonly kind:
        | "explain"
        | "names"
        | "queries"
        | "links"
        | "dataModel"
        | "measures"
        | "calculatedColumns"
        | "hierarchies"
        | "history"
        | "slicer"
        | "kpi";
    };

interface PanelState {
  icons: IconOverrides | undefined;
  open: OpenPanel | null;
  /** The latest lazy panel request; an older one that finishes loading later opens nothing. */
  lazyRequest: symbol | null;
  /** Hide Field List: a selected pivot cell no longer shows the field list until Show Field List. */
  fieldListHidden: boolean;
}

const STATES = new WeakMap<Grid, PanelState>();

function state_of(grid: Grid): PanelState {
  let state = STATES.get(grid);
  if (state === undefined) {
    state = { icons: undefined, open: null, lazyRequest: null, fieldListHidden: false };
    STATES.set(grid, state);
  }
  return state;
}

/** The field list as the PivotTable menu and the PivotTable Analyze tab drive it. */
const FIELD_LIST: PivotFieldListHooks = {
  open: (grid, sheet, id, placement) => {
    // Excel's Value Field Settings and Field Settings dialogs, which the grid loads.
    if (placement?.area === "values") {
      pivotDialogsOf(grid)?.valueFieldSettings(sheet, id, placement.index);
      return;
    }
    if (placement?.area === "rows" || placement?.area === "columns") {
      const pivot = grid.getPivots(sheet).find((candidate) => candidate.id === id);
      const field = pivot?.[placement.area][placement.index];
      if (field !== undefined && field >= 0) {
        pivotDialogsOf(grid)?.fieldSettings(sheet, id, field);
        return;
      }
    }
    state_of(grid).fieldListHidden = false;
    openPivotPanel(grid, sheet, id);
  },
  // Shown is what the user sees, so on a phone, where selecting a pivot
  // cell opens nothing, the menu offers Show Field List until it opens.
  shown: (grid) => state_of(grid).open?.kind === "pivot",
  setShown: (grid, shown) => {
    const state = state_of(grid);
    state.fieldListHidden = !shown;
    const pivot = selectedPivot(grid);
    if (shown && pivot !== null) {
      const cell = selectionCell(grid.getSelection());
      if (cell !== null) openPivotPanel(grid, cell.sheet, pivot.id);
    } else if (!shown && state.open?.kind === "pivot") {
      grid.openPanel(null);
    }
  },
};

/** Whether a selected pivot cell shows the field list (Analyze › Show › Field List). */
export function pivotFieldListShown(grid: Grid): boolean {
  return FIELD_LIST.shown(grid);
}

/** Show or hide the field list beside a selected pivot, as Analyze › Field List does. */
export function setPivotFieldListShown(grid: Grid, shown: boolean): void {
  FIELD_LIST.setShown(grid, shown);
}

/** The PivotTable menu of the pivot cell at `cell`, or null outside every pivot (see `pivotMenuItems`). */
export function pivotMenu(grid: Grid, cell: CellAddress): ContextMenuItem[] | null {
  return pivotMenuItems(grid, cell, FIELD_LIST);
}

/** A double-click on a pivot cell (see `pivotDoubleClick` in pivot-actions.ts). */
export function pivotCellDoubleClick(grid: Grid, cell: CellAddress): void {
  pivotDoubleClick(grid, cell, FIELD_LIST);
}

export {
  editPivotCell,
  groupPivotSelectionAt,
  pivotDataFormula,
  togglePivotItemAt,
  ungroupPivotAt,
};

/** Where Excel puts a pivot on a new sheet: A3, which leaves room for filters above it. */
const NEW_SHEET_ANCHOR = { row: 2, col: 0 };

const PIVOT_LOCATION_ERROR = "Enter a cell for the pivot table, for example Sheet1!H2.";
const NO_SELECTION = "Select the source data first.";

/** Show the Chart panel for `ref`; with `focus` false the panel does not take the focus. */
export function openChartPanel(grid: Grid, ref: ChartRef, focus = true): void {
  const state = state_of(grid);
  const open: OpenPanel = { kind: "chart", sheet: ref.sheet, id: ref.id };
  const panel = chartPanel(grid, ref, state.icons);
  grid.openPanel({
    title: panel.title,
    focus,
    render: (body) => track_open(state, open, panel.render(body)),
  });
}

/** Show the field list of pivot `id`; with `focus` false the panel does not take the focus. */
export function openPivotPanel(grid: Grid, sheet: SheetId, id: string, focus = true): void {
  const state = state_of(grid);
  const open: OpenPanel = { kind: "pivot", sheet, id };
  const panel = pivotPanel(grid, sheet, id, focus);
  grid.openPanel({
    ...panel,
    render: (body) => track_open(state, open, panel.render(body)),
  });
}

/** Show Formulas › Explain Formula for the focus cell; the panel follows the selection. */
export function openExplainPanel(grid: Grid): void {
  const state = state_of(grid);
  const open: OpenPanel = { kind: "explain" };
  const panel = explainPanel(grid);
  grid.openPanel({
    ...panel,
    render: (body) => track_open(state, open, panel.render(body)),
  });
}

/** The second step of Insert Function, or the first in a call that is already there. */
export function openFunctionArguments(grid: Grid, options: FunctionArgumentsOptions): void {
  grid.openPanel(functionArgumentsPanel(grid, options));
}

export function openNamePanel(grid: Grid, define = false): void {
  const state = state_of(grid);
  const open: OpenPanel = { kind: "names" };
  const panel = namePanel(grid, define, state.icons);
  grid.openPanel({
    ...panel,
    render: (body) => track_open(state, open, panel.render(body)),
  });
}

/** Data › Measures. */
export function openMeasurePanel(grid: Grid): void {
  const state = state_of(grid);
  const open: OpenPanel = { kind: "measures" };
  const panel = measurePanel(grid, state.icons);
  grid.openPanel({
    ...panel,
    render: (body) => track_open(state, open, panel.render(body)),
  });
}

/** Data › Measures › Calculated Columns. */
export function openCalculatedColumnPanel(grid: Grid): void {
  const state = state_of(grid);
  const open: OpenPanel = { kind: "calculatedColumns" };
  const panel = calculatedColumnPanel(grid, state.icons);
  grid.openPanel({
    ...panel,
    render: (body) => track_open(state, open, panel.render(body)),
  });
}

/** Data › Measures › Hierarchies. */
export function openHierarchyPanel(grid: Grid): void {
  const state = state_of(grid);
  const open: OpenPanel = { kind: "hierarchies" };
  const panel = hierarchyPanel(grid, state.icons);
  grid.openPanel({
    ...panel,
    render: (body) => track_open(state, open, panel.render(body)),
  });
}

/** Data › Data Model and Data › Relationships open the data model panel. */
export function openDataModelPanel(grid: Grid): void {
  const state = state_of(grid);
  const open: OpenPanel = { kind: "dataModel" };
  const panel = relationshipPanel(grid, state.icons);
  grid.openPanel({
    ...panel,
    render: (body) => track_open(state, open, panel.render(body)),
  });
}

/**
 * Insert › Filters › Slicer: the Insert Slicers list for the active
 * dashboard, or the fields of the PivotTable at the active cell on a
 * worksheet; Insert › Filters › Timeline: its date fields.
 */
export function openSlicerPanel(grid: Grid, kind: SheetSlicer["kind"] = "slicer"): void {
  const panel = isDashboard(
    grid.store.getWorkbook().sheets.find((sheet) => sheet.id === grid.getActiveSheet()),
  )
    ? slicerPanel(grid, grid.getActiveSheet())
    : insertSlicerPanel(grid, kind);
  open_slicer_panel(grid, panel);
}

/** The Slicer and Timeline tabs' Report Connections. */
export function openReportConnections(grid: Grid, slicer: SheetSlicer): void {
  open_slicer_panel(grid, reportConnectionsPanel(grid, slicer));
}

/** PivotTable Analyze › Filter › Filter Connections, for the PivotTable at the active cell. */
export function openFilterConnections(grid: Grid): void {
  const panel = filterConnectionsPanel(grid);
  if (panel !== null) open_slicer_panel(grid, panel);
}

/** The Slicer tab's Slicer Settings. */
export function openSlicerSettings(grid: Grid, slicer: SheetSlicer): void {
  open_slicer_panel(grid, slicerSettingsPanel(grid, slicer));
}

function open_slicer_panel(grid: Grid, panel: GridPanel): void {
  const state = state_of(grid);
  const open: OpenPanel = { kind: "slicer" };
  grid.openPanel({ ...panel, render: (body) => track_open(state, open, panel.render(body)) });
}

/** Insert › Dashboard › KPI Card: the measure picker for the active dashboard. */
export function openKpiPanel(grid: Grid): void {
  const state = state_of(grid);
  const open: OpenPanel = { kind: "kpi" };
  const panel = kpiPanel(grid, grid.getActiveSheet());
  grid.openPanel({ ...panel, render: (body) => track_open(state, open, panel.render(body)) });
}

/** Data › Queries & Connections, or Get Data with the new-query form open. */
export function openQueryPanel(grid: Grid, create: boolean): void {
  // Only grids with a query session load this chunk.
  open_lazy_panel(grid, { kind: "queries" }, "Queries & Connections", async () => {
    const { queryPanel: query_panel } = await import("./query-panel.js");
    return (target) => query_panel(target, create);
  });
}

/** Data › Queries & Connections › Edit Links. */
export function openEditLinksPanel(grid: Grid): void {
  open_lazy_panel(grid, { kind: "links" }, "Edit Links", async () => {
    const { editLinksPanel: edit_links_panel } = await import("./edit-links-panel.js");
    return edit_links_panel;
  });
}

/** Open the opted-in history panel; `load` imports its chunk and returns its builder. */
export function openHistoryPanel(grid: Grid, load: () => Promise<(grid: Grid) => GridPanel>): void {
  open_lazy_panel(grid, { kind: "history" }, "Version History", load);
}

/**
 * Open a panel whose code is a chunk of its own, loaded on first open. Until
 * the chunk is ready the panel shows `title` over a skeleton body, so a slow
 * network never leaves the command looking ignored. The latest request wins,
 * so a second command during the load opens only its own panel, and closing
 * the skeleton panel cancels its request. A failed load closes it and is not
 * cached: the next open tries again, and the failure stays a rejected promise
 * that the host's unhandled-rejection path observes.
 */
function open_lazy_panel(
  grid: Grid,
  open: OpenPanel,
  title: string,
  load: () => Promise<(grid: Grid) => GridPanel>,
): void {
  const state = state_of(grid);
  const request = Symbol(open.kind);
  state.lazyRequest = request;
  grid.openPanel({
    title,
    focus: false,
    render(body) {
      body.append(h("div", { class: "sheetwrite-panel-skeleton", "aria-hidden": "true" }));
      body.setAttribute("aria-busy", "true");
      // Closed by the user, or replaced by another panel, before the chunk arrived.
      return () => {
        if (state.lazyRequest === request) state.lazyRequest = null;
      };
    },
  });

  void load().then(
    (build) => {
      if (state.lazyRequest !== request) return;

      const panel = build(grid);
      grid.openPanel({
        ...panel,
        render: (body) => track_open(state, open, panel.render(body)),
      });
    },
    (error: unknown) => {
      if (state.lazyRequest === request) grid.openPanel(null);
      throw error;
    },
  );
}

/** Record the open panel until its cleanup runs, whoever closes it. */
function track_open(state: PanelState, open: OpenPanel, cleanup: () => void): () => void {
  state.open = open;
  return () => {
    cleanup();
    if (state.open === open) state.open = null;
  };
}

/**
 * The field list follows the cell selection: a cell in a pivot's output shows
 * that pivot's list without taking focus from the cells, and leaving every
 * output closes it, as Excel hides it. With `open_new` false (a phone, where
 * the list opens only on request), an open list switches to the selected
 * pivot or closes, but a closed one stays closed.
 */
export function syncPivotPanel(
  grid: Grid,
  hit: { readonly sheet: SheetId; readonly id: string } | null,
  open_new: boolean,
): void {
  const open = state_of(grid).open;
  if (hit === null) {
    if (open?.kind === "pivot") grid.openPanel(null);
    return;
  }
  if (state_of(grid).fieldListHidden || (!open_new && open?.kind !== "pivot")) return;
  if (open?.kind !== "pivot" || open.sheet !== hit.sheet || open.id !== hit.id) {
    openPivotPanel(grid, hit.sheet, hit.id, false);
  }
}

/** An open Chart panel or Format pane follows the selected chart; a selection alone never opens it. */
export function followChart(grid: Grid, ref: ChartRef | null): void {
  const open = state_of(grid).open;
  if (ref === null || (open?.kind !== "chart" && open?.kind !== "formatChart")) return;
  if (open.sheet === ref.sheet && open.id === ref.id) return;
  if (open.kind === "chart") openChartPanel(grid, ref, false);
  else openFormatChartPanel(grid, ref, "chartArea", false);
}

/** Excel's Format pane of chart `ref`, on `element`. */
export function openFormatChartPanel(
  grid: Grid,
  ref: ChartRef,
  element: ChartFormatElement = "chartArea",
  focus = true,
): void {
  const state = state_of(grid);
  const open: OpenPanel = { kind: "formatChart", sheet: ref.sheet, id: ref.id };
  const panel = formatChartPanel(grid, ref, element, (next) =>
    openFormatChartPanel(grid, ref, next),
  );
  grid.openPanel({
    title: panel.title,
    focus,
    render: (body) => track_open(state, open, panel.render(body)),
  });
}

/** The Chart Elements flyout of chart `ref` beside `anchor`; More Options… opens the Format pane. */
export function showChartElements(grid: Grid, ref: ChartRef, anchor: HTMLElement): void {
  openChartElements(grid, ref, anchor, () => openFormatChartPanel(grid, ref));
}

/**
 * Insert › Chart: a chart of the selection, every range of a multi-range
 * selection included (a column chart unless the ribbon menu picked another
 * type), in one undo step. The chart goes beside the selection, inside the
 * cells in view once its panel docks (see {@link chartAnchorInView}). The
 * chart is selected and its panel opens, except where a panel would cover
 * the grid, as on a phone: there the chart shows, and its menu's Edit chart
 * opens the panel. With the active cell in a worksheet pivot, the chart is a
 * PivotChart of that pivot, as Excel inserts one. Returns false when nothing
 * was inserted.
 */
export function insertChart(grid: Grid, type: ChartType = { kind: "column" }): boolean {
  const pivot = selectedPivot(grid);
  if (pivot !== null) return insert_worksheet_pivot_chart(grid, pivot, type);

  const sheets = grid.store.getWorkbook().sheets;
  const source = selectionRanges(grid.getSelection(), sheets);
  if (source === null) return false;
  const [{ sheet }] = source;
  const owner = sheets.find((candidate) => candidate.id === sheet);
  if (owner === undefined) return false;

  const chart = inserted_chart(
    chartFromRange(
      source,
      chartSourceReader(grid.store, owner, source),
      nextChartId(grid.getCharts(sheet)),
      owner.columns.length,
      type.kind,
    ),
    type,
  );
  const cells = visibleCellsOf(grid);
  if (cells !== undefined && sheet === grid.getActiveSheet()) {
    const focus = grid.getActiveSheetCell();
    const active = focus && { row: grid.viewRowOf(focus.row) ?? focus.row, col: focus.col };
    const placed = chartAnchorInView(chart.anchor, source, active, cells);
    if (placed !== chart.anchor) {
      chart.anchor = { ...placed, row: grid.sheetRowOf(placed.row) ?? placed.row };
    }
  }
  if (grid.setChart(chart, sheet).status !== "applied") return false;

  const panel_covers = cells?.panelCovers === true;
  // A panel open over the grid would hide the new chart too.
  if (panel_covers) grid.openPanel(null);
  grid.selectChart(chart.id, sheet);
  if (!panel_covers) openChartPanel(grid, { sheet, id: chart.id });
  return true;
}

/** Width and height, in dashboard cells, of a new PivotChart. */
const PIVOT_CHART_BOX = { w: 6, h: 8 } as const;

/**
 * Insert › Charts › PivotChart: a chart of `kind` over a pivot, as Excel
 * inserts a PivotChart for the PivotTable that holds the active cell. On a
 * worksheet the chart floats right of the pivot's output; it is selected and
 * its panel opens. False when no pivot is in reach or the store refuses the
 * change.
 */
export function insertPivotChart(grid: Grid, type: ChartType = { kind: "column" }): boolean {
  const sheet = grid.getActiveSheet();
  const owner = grid.store.getWorkbook().sheets.find((candidate) => candidate.id === sheet);
  if (!isDashboard(owner)) {
    const pivot = selectedPivot(grid);
    return pivot !== null && insert_worksheet_pivot_chart(grid, pivot, type);
  }

  const items = owner?.dashboard?.items ?? [];
  const pivots = items.filter((item) => item.kind === "pivot");
  const focused = document.activeElement?.closest<HTMLElement>("[data-item-id]")?.dataset.itemId;
  const source = pivots.find((item) => item.id === focused) ?? pivots[0];
  if (source === undefined || source.kind !== "pivot") return false;

  const id = nextChartId(grid.getCharts(sheet));
  const box = firstFreeBox(items, PIVOT_CHART_BOX.w, PIVOT_CHART_BOX.h);
  const title = grid.getPivots(sheet).find((pivot) => pivot.id === source.pivot)?.name;
  // A dashboard places the chart through its item box, so the anchor stays at the origin.
  const anchor = {
    row: 0,
    col: 0,
    offsetX: 0,
    offsetY: 0,
    width: DEFAULT_CHART_WIDTH,
    height: DEFAULT_CHART_HEIGHT,
  };
  const result = grid.applyTransaction({
    patches: [
      {
        op: "setChart",
        sheet,
        chart: inserted_chart(
          {
            id,
            kind: type.kind,
            ...(title === undefined ? {} : { title }),
            anchor,
            series: [],
            pivot: source.pivot,
          },
          type,
        ),
      },
      { op: "setDashboardItem", sheet, item: { id: `chart-${id}`, box, kind: "chart", chart: id } },
    ],
  });
  return result.status === "applied";
}

/** {@link insertPivotChart} on a worksheet, over the pivot `hit`. */
function insert_worksheet_pivot_chart(grid: Grid, hit: PlacedPivot, type: ChartType): boolean {
  const sheet = hit.range.sheet;
  const owner = grid.store.getWorkbook().sheets.find((candidate) => candidate.id === sheet);
  if (owner === undefined) return false;

  const id = nextChartId(grid.getCharts(sheet));
  const title = grid.getPivots(sheet).find((pivot) => pivot.id === hit.id)?.name;
  const anchor = {
    row: hit.range.start.row,
    col: Math.min(hit.range.end.col + 1, owner.columns.length - 1),
    offsetX: 0,
    offsetY: 0,
    width: DEFAULT_CHART_WIDTH,
    height: DEFAULT_CHART_HEIGHT,
  };
  const chart = inserted_chart(
    {
      id,
      kind: type.kind,
      ...(title === undefined ? {} : { title }),
      anchor,
      series: [],
      pivot: hit.id,
    },
    type,
  );
  if (grid.setChart(chart, sheet).status !== "applied") return false;

  grid.selectChart(id, sheet);
  openChartPanel(grid, { sheet, id });
  return true;
}

/**
 * A new chart of `type`: `chart` as that type, and a radar's legend at the
 * top, where Excel's Insert › Radar puts it.
 */
function inserted_chart(chart: ChartDefinition, type: ChartType): ChartDefinition {
  const typed = withChartType(chart, type);
  return type.kind === "radar" ? { ...typed, legend: "top" } : typed;
}

/** Where Insert › PivotTable puts the new pivot. */
export type PivotDestination =
  | { readonly kind: "new-sheet" }
  | { readonly kind: "cell"; readonly text: string }
  /** A free box on the active dashboard, for a pivot over the table `table`. */
  | { readonly kind: "dashboard"; readonly table: string };

/**
 * Insert › PivotTable: a pivot over the data `choice` names (by default
 * Excel's Table/Range box: the current region around a single selected
 * cell, or the table that holds the selection) at `destination`, in one undo
 * step: a new sheet and its pivot are one transaction, so a rejected pivot
 * leaves no sheet behind. It has no fields, or the `fields` Recommended
 * PivotTables chose, whose output then fits its columns. The pivot's anchor
 * is selected and the field list opens. Returns an error message for the
 * form, or null.
 */
export function insertPivot(
  grid: Grid,
  destination: PivotDestination,
  choice: PivotSourceChoice = {
    data: { kind: "range", text: pivotSourceText(grid) },
    addToDataModel: false,
  },
  fields?: Pick<PivotDefinition, "rows" | "columns" | "values">,
): string | null {
  if (destination.kind === "dashboard") return insert_dashboard_pivot(grid, destination.table);
  if (choice.data.kind === "range" && choice.data.text.trim() === "") return NO_SELECTION;
  const source = resolvePivotSource(grid, choice);
  if (typeof source === "string") return source;

  const workbook = grid.store.getWorkbook();
  let anchor: CellAddress;
  let new_sheet: SheetSnapshot | null = null;
  if (destination.kind === "cell") {
    const parsed = parseRangeText(destination.text, workbook.sheets, grid.getActiveSheet());
    if ("error" in parsed) {
      return destination.text.trim() === "" ? PIVOT_LOCATION_ERROR : parsed.error;
    }
    if (
      parsed.range.start.row !== parsed.range.end.row ||
      parsed.range.start.col !== parsed.range.end.col
    ) {
      return PIVOT_LOCATION_ERROR;
    }
    anchor = { sheet: parsed.range.sheet, ...parsed.range.start };
  } else {
    new_sheet = pivot_sheet(workbook.sheets, takenSheetIds(grid.store), grid.getActiveSheet());
    anchor = { sheet: new_sheet.id, ...NEW_SHEET_ANCHOR };
  }

  const pivot: PivotDefinition = {
    ...nextPivotIdentity(grid.getPivots()),
    source,
    anchor: { row: anchor.row, col: anchor.col },
    rows: [],
    columns: [],
    values: [],
    ...fields,
  };
  const result =
    new_sheet === null
      ? grid.setPivot(pivot, anchor.sheet)
      : grid.applyTransaction({
          patches: [
            { op: "addSheet", sheet: new_sheet },
            { op: "setPivot", sheet: new_sheet.id, pivot },
          ],
        });
  const message = rejectionMessage(result);
  if (message !== null) return message;

  if (grid.getActiveSheet() !== anchor.sheet) grid.setActiveSheet(anchor.sheet);
  grid.setSelection({ kind: "cell", addr: anchor });
  if (fields !== undefined) autofitPivot(grid, anchor.sheet, pivot, true);
  openPivotPanel(grid, anchor.sheet, pivot.id);
  return null;
}

/** Width and height, in dashboard cells, of a new pivot item. */
const NEW_PIVOT_BOX = { w: 6, h: 8 } as const;

/**
 * Insert › PivotTable on a dashboard: a pivot with no fields over `table`
 * and an item that shows it in the first free box, in one undo step. The
 * field list opens.
 */
function insert_dashboard_pivot(grid: Grid, table: string): string | null {
  const sheet = grid.getActiveSheet();
  const items =
    grid.store.getWorkbook().sheets.find((candidate) => candidate.id === sheet)?.dashboard?.items ??
    [];
  const pivot: PivotDefinition = {
    ...nextPivotIdentity(grid.getPivots()),
    source: { table },
    anchor: { row: 0, col: 0 },
    rows: [],
    columns: [],
    values: [],
  };
  const item: DashboardItem = {
    id: pivot.id,
    box: firstFreeBox(items, NEW_PIVOT_BOX.w, NEW_PIVOT_BOX.h),
    kind: "pivot",
    pivot: pivot.id,
  };
  const message = rejectionMessage(
    grid.applyTransaction({
      patches: [
        { op: "setPivot", sheet, pivot },
        { op: "setDashboardItem", sheet, item },
      ],
    }),
  );
  if (message !== null) return message;
  openPivotPanel(grid, sheet, pivot.id);
  return null;
}

/**
 * An empty sheet for a new pivot, with Excel's next free `SheetN` name and a
 * free ID, to the left of the `active` sheet as Excel puts it.
 */
function pivot_sheet(
  sheets: readonly { readonly id: SheetId; readonly name: string }[],
  ids: ReadonlySet<SheetId>,
  active: SheetId,
): SheetSnapshot {
  let suffix = sheets.length + 1;
  while (ids.has(`sheet-${suffix}`)) suffix += 1;
  const at = sheets.findIndex((sheet) => sheet.id === active);

  return {
    id: `sheet-${suffix}`,
    name: nextSheetName(sheets),
    order: at < 0 ? sheets.length : at,
    ...newSheetShape(),
    cells: [],
  };
}

/** Attach the loaded panels to one grid. Returns the disposer. */
export function attachPanels(grid: Grid, icons?: IconOverrides): () => void {
  const state = state_of(grid);
  state.icons = icons;
  return () => {
    // A lazy panel whose chunk loads after the grid is destroyed opens nothing.
    state.lazyRequest = null;
    STATES.delete(grid);
  };
}
