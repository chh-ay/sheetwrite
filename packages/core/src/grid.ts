// The Grid: `createGrid` and `GridImpl`, the object a host mounts in a DOM
// element. It owns the element's DOM (scroller, sizer, canvas renderer or its
// worker, overlays, sheet tabs, find bar, dialogs) and builds the controllers
// that do the work: `DocumentController` (undo and redo), `InteractionSessions`
// (pointer and keys), `ClipboardController`, `OverlayPainter`,
// `ReadWindowController` (what each frame reads and paints) and the datasource
// and geometry controllers. Edits go through the `SheetwriteStore` it was given,
// or one it creates and then disposes with itself. Its states: booting (the
// skeleton shows until the first frame is drawn), live, and destroyed
// (`destroy` disposes everything its lifetime scope holds). Callers: hosts
// through `createGrid`, the framework adapters and the shell.

import { cellA1, colToA1 } from "./a1.js";
import {
  type ActionFeedback,
  attachActionFeedback,
  errorDetail,
  followHyperlink,
} from "./action-feedback.js";
import type { AddonRegistry } from "./addons.js";
import { AriaMirror } from "./aria-mirror.js";
import type { AutoFilterHost } from "./autofilter-actions.js";
import {
  type AutoFilterCommandsHost,
  clearColumnFilter,
  clearFilters,
  filterBySelection,
  reapplyFilter,
  selectionStraddlesTable,
  setColumnFilterIn,
  toggleAutoFilter,
} from "./autofilter-commands.js";
import { addBlankColumns, addBlankRows, DEFAULT_COL_WIDTH } from "./blank-lines.js";
import { readBlockArraysOnce } from "./block-ingress.js";
import {
  cellWrapsText,
  fontFor,
  intersectingMerges,
  layoutTextLines,
  onExcelTextLayoutInstalled,
  prepareMergeIndex,
  turnedTextSize,
} from "./canvas-paint.js";
import { CanvasRenderer } from "./canvas-renderer.js";
import {
  type CellCommandsHost,
  formatCells,
  insertOrDelete,
  runCellCommand,
} from "./cell-commands.js";
import { cellDisplayText, cellEditText, cellScalarToText } from "./cell-input.js";
import { columnsLookAlike } from "./cell-look.js";
import {
  CIRCULAR_REFERENCE_TITLE,
  CIRCULAR_REFERENCE_WARNING,
  CircularReferences,
} from "./circular-references.js";
import { ClipboardController } from "./clipboard-controller.js";
import { sameChrome, sameToolbar } from "./config-changes.js";
import { omittedByViewNotice } from "./csv/omitted-by-view.js";
import { allCustomLists } from "./custom-lists.js";
import { isDashboard } from "./dashboard.js";
import type { DashboardViewHook } from "./dashboard/dashboard-loader.js";
import { readDataWindow, shownLook } from "./data-window-reads.js";
import { DatasourceController } from "./datasource-controller.js";
import { datasourceRequestError } from "./datasource-failures.js";
import { assertDatePicker } from "./date-entry.js";
import { EXCEL_COLUMNS, EXCEL_ROWS } from "./defined-name.js";
import { deleteRowsOperations } from "./delete-rows.js";
import type { DialogHost } from "./dialog-host.js";
import type { DialogSurface } from "./dialog.js";
import { DISPOSE } from "./dispose.js";
import { DocumentController, type ReportedStep } from "./document-controller.js";
import {
  admitTransactionResources,
  assertWorkbookAllocationLimits,
  resolveTransactionResourceLimits,
  validateTransactionResources,
} from "./document-protocol.js";
import { DomOverlay } from "./dom-overlay.js";
import { h } from "./dom.js";
import { type EditDraftSink, registerEditDraft } from "./edit-draft.js";
import {
  engineFailedError,
  engineGeneration,
  isEngineLoaded as isLoaded,
  loadEngine,
  loadEngineFamilies,
  onEngineFailure,
  onEngineFamilyFailure,
  stopEngine,
} from "./engine.js";
import { errorMessage } from "./error-text.js";
import { normalizeSheetwriteError, SheetwriteError, unknownSheetError } from "./errors.js";
import type { FindBar } from "./find-bar.js";
import { GRID_EXIT_HINT } from "./focus-exit.js";
import {
  fontShorthandParts,
  pixelsToPoints,
  steppedFontSize,
  stepNumberFormatDecimals,
} from "./format-presets.js";
import type { FreezeBars } from "./freeze-bars.js";
import { GeometryLayoutController } from "./geometry-layout-controller.js";
import { MAX_CELL_INDENT } from "./grid-constants.js";
import {
  ZOOM_MIN,
  ZOOM_MAX,
  CELL_TEXT_HORIZONTAL_PADDING,
  DEFAULT_DISTINCT_VALUES_LIMIT,
} from "./grid-constants.js";
import {
  registerConditionalPreview,
  registerDialogCode,
  registerDialogHost,
  registerSelectedSlicer,
  registerTableCommands,
} from "./grid-dialogs.js";
import type { StepNumber } from "./history.js";
import { hyperlinkAt, resolveHyperlinkTarget, sanitizeCellHyperlink } from "./hyperlink.js";
import { type InteractionDependencies, InteractionSessions } from "./interaction-sessions.js";
import { Keymap } from "./keymap.js";
import type { LazyModule } from "./lazy-module.js";
import { onPaintModuleLoaded } from "./lazy-paint.js";
import {
  customEditorModule,
  freezeBarsModule,
  moveGripsModule,
  notePopoverModule,
  objectLayerModule,
  preloadGridUi,
  preloadSheetTabs,
  schedulePreload,
  sheetTabsModule,
  tabsShowAtOnce,
  whenIdle,
} from "./lazy-ui.js";
import { warnDataProblem } from "./load-problems.js";
import { type MergeWarning, mergeSelection } from "./merge-command.js";
import type { MoveGrips } from "./move-grips.js";
import { type MoveLinesHost, moveSelected } from "./move-lines.js";
import { MutationRevisionIndex, type MutationRevisionStats } from "./mutation-revision-index.js";
import type { NoteCell, NotedCell, NotePopover, NotePopoverDependencies } from "./note-popover.js";
import { attachNoticeCenter } from "./notices.js";
import { trimNumberTexts } from "./number-texts.js";
import type { ObjectLayer, ObjectLayerOptions } from "./object-layer.js";
import { editedCells, isAxisEdit, movedBlock, movedCellSheets } from "./operation-facts.js";
import { OverlayPainter } from "./overlay-painter.js";
import {
  attachPanelTriggers,
  requestPanel,
  showChartElements,
  showFormatChart,
} from "./panels/panel-loader.js";
import { patchColumnReach } from "./patch-columns.js";
import type { PictureInput } from "./picture-input.js";
import type { PivotExpandButton, PivotFieldButton } from "./pivot-buttons.js";
import { type FitWidths, registerPivotFitHost } from "./pivot-fit.js";
import { pivotRegion } from "./pivot-styles.js";
import { pivotsInstalled, pivotUiOf, placedPivotAt } from "./pivot-ui.js";
import { clonePivots, pivotOwner, uncomputedPivotResult, withoutSavedOutput } from "./pivot.js";
import { PLAIN_LOOK } from "./plain-look.js";
import {
  type PaintedCells,
  type PaintedView,
  type PaintedWindowTransform,
  ReadWindowController,
} from "./read-window-controller.js";
import { RefusedEdit } from "./refused-edit.js";
import { regionStylesTransform, type StyledRegion } from "./region-styles.js";
import { registerGridDocument } from "./restore-commit.js";
import type { CommandToolbar } from "./ribbon/command-toolbar.js";
import { assertRibbonConfig, chromePlaceholder } from "./ribbon/ribbon-metrics.js";
import type { Ribbon } from "./ribbon/ribbon.js";
import { createRowSelection, type RowSelection, rowCheckWidth } from "./row-selection.js";
import { registerSheetViews, type SavedSheetView, withSheetViews } from "./saved-sheet-views.js";
import { FirstFailure, runApart, scheduleFrame, Scope, ScopeSlot } from "./scope.js";
import { SearchController } from "./search-controller.js";
import { SelectionModel, type SelRect } from "./selection.js";
import {
  changesSheetTabs,
  insertSheet,
  registerSheetTabActions,
  runSheetKey,
  type SheetTabActions,
} from "./sheet-commands.js";
import { planSheetCopy } from "./sheet-copy.js";
import { validateSheetName } from "./sheet-name.js";
import type { SheetTabs } from "./sheet-tabs.js";
import { ShownMerges } from "./shown-merges.js";
import { mountSidePanel, PanelWidth } from "./side-panel.js";
import {
  selectionProblem,
  type SlicerChoice,
  slicerSelectionOps,
  workbookSlicers,
} from "./slicers.js";
import { currentRegion, looksLikeHeader } from "./sort-target.js";
import type { SplitBars, SplitPlacement } from "./split-bars.js";
import { IncompleteDataError, SHEET_LIFECYCLE_MESSAGES, SheetwriteStore } from "./store.js";
import { autoFilterBody, filterScopes } from "./store/autofilter.js";
import { addedSheetId, storeEngine, storeGeneration } from "./store/engine-registry.js";
import { shownObject } from "./store/object-lists.js";
import type { SortRangePlan } from "./store/permute-rows.js";
import {
  addRowGroup,
  collapseRowGroup,
  rangeContains,
  removeRowGroup,
  resolveActiveSheet,
  visibleColumns,
  visibleSheetNeighbor,
} from "./store/ranges.js";
import { unloadedCellsIssue } from "./store/unloaded-cells.js";
import {
  autoFilterPatch,
  clearViewPatch,
  columnFilterPatch,
  reapplyFilterPatch,
  rowVisibilityPatches,
  viewSortPatch,
} from "./store/view-patches.js";
import { StyleActions, type StyleActionsDeps } from "./style-actions.js";
import { dataRanges } from "./style-borders.js";
import { checkStylePart } from "./style-parts.js";
import {
  beginGridTransactionAdmission,
  hasGridTransactionAdmission,
} from "./transaction-admission.js";
import type {
  CellHyperlink,
  CellScalar,
  Column,
  ColumnFilter,
  ConditionalFormatRule,
} from "./types/cell.js";
import type { ChartDefinition, ChartRef } from "./types/chart.js";
import type {
  CellAddress,
  HighlightRange,
  PresenceOverlay,
  Range,
  Selection,
  SheetId,
} from "./types/coordinates.js";
import type { CsvExportOptions, CsvExportReport } from "./types/csv.js";
import type { AggregateOp } from "./types/data.js";
import type {
  AddSheetInput,
  AutoFilter,
  CellNote,
  DataValidationRule,
  DocumentOp,
  MutationIssue,
  MutationPolicyMode,
  ProtectedRange,
  ProtectionResolver,
  RowGroup,
  Sheet,
  SheetSnapshot,
  SheetSplit,
  SheetVisibility,
  SortKey,
  Workbook,
  WorkbookSnapshot,
} from "./types/document.js";
import type { EngineOptions, GridOptions } from "./types/grid-start.js";
import type { KeyboardAction, KeyboardOptions } from "./types/grid.js";
import type {
  CellEditor,
  CellInputSnapshot,
  CellMode,
  ClipboardOutcome,
  Grid,
  GridActions,
  GridCommandName,
  GridCommandState,
  GridConfig,
  GridEvents,
  GridPanel,
  GridPresentation,
  InsertPictureOptions,
  InsertPictureResult,
  ReplacePreview,
  ReplaceResult,
  SearchOptions,
  SearchResult,
  SelectionSummary,
  SheetLifecycleResult,
  WorkbookSource,
} from "./types/grid.js";
import type { Notice, NoticeOptions, ProgressOptions, ProgressTask } from "./types/notice.js";
import type { PaintedStyle } from "./types/painted-style.js";
import type { PictureRef, SheetPicture } from "./types/picture.js";
import type { PivotDefinition, PivotResultView, PivotSourceField } from "./types/pivot.js";
import type { Problem } from "./types/problem.js";
import type { CellRenderer, FilterHeaderSpan, Renderer, Theme } from "./types/render.js";
import type { SheetSlicer } from "./types/slicer.js";
import type { Store, VisibleWindowView } from "./types/store.js";
import type { Style } from "./types/style.js";
import type { WorkbookTable } from "./types/table.js";
import type {
  ApplyTransactionResult,
  ChangeEvent,
  GridTransaction,
  RemoteOperationOptions,
  Transaction,
  TransactionResourceLimits,
} from "./types/transaction.js";
import type { GridViewState, ScrollPosition } from "./types/view-state.js";
import type { XlsxWorkbookWarning } from "./types/xlsx.js";
import { hasInputMessage } from "./validation-rule.js";
import { ViewStateController } from "./view-state-controller.js";
import { registerVisibleCells, type VisibleCells } from "./visible-cells.js";
import { seedViewportTheme, seedWidgetTheme, THEME_COLOR_VARS } from "./widget-theme.js";
import { withWorkbookFont } from "./workbook-font.js";
import { WorkerRenderer } from "./worker-renderer.js";

/** Platform fallback used when no reliable browser scroll clamp can be measured. */
const MAX_ELEMENT_HEIGHT_FALLBACK = 15_000_000;
/** Safety margin below the measured clamp, reserved for layout rounding. */
const MAX_ELEMENT_HEIGHT_MARGIN = 4_096;

/**
 * Browsers clamp both element heights and scroll offsets at engine-specific
 * ceilings that SHRINK with browser zoom / `devicePixelRatio` (Chromium:
 * ~33.5M CSS px at 100% zoom, /1.25 at 125%). The two clamps are not the
 * same and neither is a constant, so the achievable scroll range is measured
 * end to end with a real scroller probe: force `scrollTop` past any limit and
 * read back what the engine actually kept. Re-measured on zoom changes.
 */
export function measureMaxElementHeight(
  doc: Document | null | undefined = typeof document === "undefined" ? undefined : document,
): number {
  if (!doc?.body) return MAX_ELEMENT_HEIGHT_FALLBACK;
  const scroller = doc.createElement("div");
  scroller.style.cssText =
    "position:absolute;visibility:hidden;left:-9999px;width:32px;height:32px;overflow:scroll;";
  const sizer = doc.createElement("div");
  sizer.style.cssText = "width:1px;height:1000000000000px;";
  scroller.append(sizer);
  doc.body.append(scroller);
  const layout_clamp = sizer.getBoundingClientRect().height;
  scroller.scrollTop = 1_000_000_000_000;
  const scroll_clamp = scroller.scrollTop > 0 ? scroller.scrollTop + scroller.clientHeight : 0;
  scroller.remove();
  const measured = Math.min(
    Number.isFinite(layout_clamp) && layout_clamp > 0 ? layout_clamp : Number.POSITIVE_INFINITY,
    Number.isFinite(scroll_clamp) && scroll_clamp > 0 ? scroll_clamp : Number.POSITIVE_INFINITY,
  );
  if (!Number.isFinite(measured) || measured < 1_000_000) return MAX_ELEMENT_HEIGHT_FALLBACK;
  return Math.floor(measured) - MAX_ELEMENT_HEIGHT_MARGIN;
}
/** In CSS pixels, for a theme whose font names no size. */
const DEFAULT_FONT_SIZE = 13;
/** Interaction-tuning default: paint six row and visible-column positions past each viewport edge. */
const DEFAULT_OVERSCAN = 6;
/** How long the cells an undo or redo changed stay tinted, in milliseconds. */
const FLASH_MS = 600;
/** How long a grid waits before it keeps its document outside the engine. */
const KEEP_AFTER_MS = 1_000;
/** Changed ranges tinted at most; a step that changes more cells tints the first ones. */
const FLASH_RANGES = 256;
/** Clear CSS pixels between a new chart and a docked side panel, whose edge would cover it. */
const DOCKED_PANEL_GAP = 1;
/** Excel's question before it deletes a sheet that holds data, with Sheetwrite's name. */
const DELETE_SHEET_MESSAGE =
  "Sheetwrite will permanently delete this sheet. Do you want to continue?";
const DELETE_LOADING_SHEET_MESSAGE =
  "Some cells of this sheet are still loading. Sheetwrite will permanently delete the sheet, and you can't undo this or your earlier changes. Do you want to continue?";
const GRID_COMMANDS: readonly GridCommandName[] = [
  "bold",
  "italic",
  "underline",
  "strikethrough",
  "alignLeft",
  "alignCenter",
  "alignRight",
  "alignTop",
  "alignMiddle",
  "alignBottom",
  "wrap",
  "textColor",
  "fillColor",
  "border",
  "clearFormat",
  "merge",
  "unmerge",
  "sortAsc",
  "sortDesc",
  "filter",
  "downloadCsv",
  "exportXlsx",
  "importXlsx",
  "importCsv",
  "versionHistory",
  "saveVersion",
  "newDashboard",
  "showHideNote",
  "showAllNotes",
  "sheetRightToLeft",
  "split",
  "undo",
  "redo",
];
const COMMAND_STATE_ACTIVITY_COMMANDS: readonly GridCommandName[] = [
  "bold",
  "italic",
  "underline",
  "strikethrough",
  "alignLeft",
  "alignCenter",
  "alignRight",
  "alignTop",
  "alignMiddle",
  "alignBottom",
  "wrap",
  "border",
];
/** Bound synchronous command-state work; larger uniform selections report mixed conservatively. */
const COMMAND_STATE_CELL_LIMIT = 4_096;
/** A formatting command's activity bits over the selection: on in a cell, off in a cell, or both. */
const ACTIVITY_ON = 1;
const ACTIVITY_OFF = 2;
const ACTIVITY_MIXED = ACTIVITY_ON | ACTIVITY_OFF;

function is_formatting_command(command: GridCommandName): boolean {
  return (
    command === "bold" ||
    command === "italic" ||
    command === "underline" ||
    command === "strikethrough" ||
    command === "alignLeft" ||
    command === "alignCenter" ||
    command === "alignRight" ||
    command === "alignTop" ||
    command === "alignMiddle" ||
    command === "alignBottom" ||
    command === "wrap" ||
    command === "textColor" ||
    command === "fillColor" ||
    command === "border" ||
    command === "clearFormat"
  );
}

function formatting_command_active(command: GridCommandName, look: PaintedStyle): boolean {
  switch (command) {
    case "bold":
    case "italic":
    case "strikethrough":
      return look[command] === true;
    case "underline":
      return Boolean(look.underline);
    case "alignLeft":
      return look.align === "left";
    case "alignCenter":
      return look.align === "center";
    case "alignRight":
      return look.align === "right";
    case "alignTop":
      return look.verticalAlign === "top";
    case "alignMiddle":
      return look.verticalAlign === "middle";
    case "alignBottom":
      return look.verticalAlign === "bottom";
    case "wrap":
      return look.wrap === true;
    case "border":
      return look.border !== undefined;
    default:
      return false;
  }
}

/** Bounds each auto-fit store read; larger scans continue in frame-scheduled chunks. */
export const AUTO_FIT_CHUNK_CELLS = 16_384;

export interface AutoFitResourceStats {
  readonly chunkCellLimit: number;
  readonly windowRequests: number;
  readonly maxWindowCells: number;
  readonly scheduledChunks: number;
  readonly completedJobs: number;
  readonly cancelledJobs: number;
  readonly committedPatches: number;
}

/**
 * The scroll that shows the run from content offset `start` to `end` in a
 * pane at `scroll` whose edge shows content `shift` past it and which is
 * `extent` long; null when the run shows already. Going down or right, it
 * stops at the first boundary at or past `end - extent` (`boundary_from`), so
 * the pane starts at a gridline; a run longer than the pane aligns its start.
 */
function scroll_into_band(
  start: number,
  end: number,
  scroll: number,
  shift: number,
  extent: number,
  boundary_from: (offset: number) => number,
): number | null {
  let target = scroll;
  if (start < scroll + shift) target = start - shift;
  else if (end > scroll + shift + extent) {
    target = Math.min(start, boundary_from(end - extent)) - shift;
  }
  return target === scroll ? null : Math.max(0, target);
}

/** Scale every `<n>px` occurrence in a CSS font shorthand by `zoom`. */
function scale_font_px(font: string, zoom: number): string {
  return font.replace(
    /(\d+(?:\.\d+)?)px/g,
    (_, px: string) => `${Math.round(Number.parseFloat(px) * zoom * 10) / 10}px`,
  );
}

/**
 * `theme` with its row, header and font sizes scaled by `zoom`. The column
 * header and the row gutter stay whole pixels: they stay put while the cells
 * scroll past their edge, and a scroll shifts the cells' pixels, so an edge
 * inside a pixel would leave that pixel half header, half shifted cell.
 */
function zoomed_theme(theme: Theme, zoom: number): Theme {
  return zoom === 1
    ? theme
    : {
        ...theme,
        rowHeight: theme.rowHeight * zoom,
        headerHeight: Math.round(theme.headerHeight * zoom),
        rowHeaderWidth: Math.round(theme.rowHeaderWidth * zoom),
        font: scale_font_px(theme.font, zoom),
      };
}

/** Default canvas theme used before CSS and explicit theme overrides. */
export const DEFAULT_THEME: Theme = {
  font: "13px system-ui, -apple-system, Segoe UI, Roboto, sans-serif",
  bg: "#ffffff",
  fg: "#111111",
  gridLine: "#eeeeee",
  automaticBorder: "#000000",
  headerBg: "#f4ede1",
  headerFg: "#6b4a1f",
  accent: "#00744f",
  selection: "#2563eb22",
  selectionBorder: "#2563eb",
  rowHeight: 28,
  headerHeight: 32,
  rowHeaderWidth: 48,
  searchMatch: "#ffd54f80",
  searchActiveMatch: "#f59e0b",
  highlight: "#a7f3d080",
};

/**
 * Widen the row-number gutter to fit the largest row label; a fixed width
 * clips at 6-7 digit row counts. An explicit `rowHeaderWidth: 0` still hides
 * the gutter entirely.
 */
export function adaptiveRowHeaderWidth(theme: Theme, data_row_count: number): number {
  if (theme.rowHeaderWidth <= 0) return theme.rowHeaderWidth;
  const digits = String(Math.max(1, data_row_count)).length;
  const font_match = /(\d+(?:\.\d+)?)px/.exec(theme.font);
  const font_px = font_match ? Number(font_match[1]) : 12;
  return Math.max(theme.rowHeaderWidth, Math.ceil(digits * font_px * 0.6 + 12));
}

/**
 * The add-on registry, once `initSheetwrite` installed any add-on. Its module
 * loads only then, so a page without add-ons carries none of its code.
 */
let addons: AddonRegistry | undefined;

/**
 * Load the WASM engine and install add-ons, for code that uses the engine
 * without a grid, such as stores, CSV, XLSX and formulas. A page that only
 * shows a grid doesn't need it: {@link createGrid} does the same itself.
 * Every function and pivot table computes; a family of functions loads when
 * a formula first needs it, unless `preload` names it.
 *
 * @example
 * ```ts
 * import { chartsAddon } from "@sheetwrite/charts";
 * import { initSheetwrite } from "@sheetwrite/core";
 * import { xlsxAddon } from "@sheetwrite/xlsx";
 *
 * await initSheetwrite({ addons: [chartsAddon(), xlsxAddon()] });
 * ```
 * @see /docs/start/engine-families/
 * @see createGrid
 */
export async function initSheetwrite(options: EngineOptions = {}): Promise<void> {
  // The sheet tabs' code loads alongside the engine, and is here before a grid
  // paints its first frame; the engine takes far longer.
  const tabs = preloadSheetTabs();
  try {
    await loadEngine(options.source, options.preload);
  } catch (error) {
    throw normalizeSheetwriteError(error, "initialization-failed", "initialize");
  }

  if (options.addons?.length) {
    const registry = await import("./addons.js");
    addons = registry.addonRegistry;
    await addons.install(options.addons);
  }
  await tabs;
}

/**
 * Whether the engine is loaded, through `initSheetwrite` or a grid.
 *
 * @returns `true` once any call into the engine can be made; add-ons may
 *   still be installing.
 */
export function isSheetwriteReady(): boolean {
  return isLoaded();
}

/**
 * Read `--sheetwrite-*` CSS custom properties into a partial theme.
 *
 * @param el - Element whose computed style is read. Custom properties inherit,
 *   so any element inside the themed container works.
 * @returns Only the theme fields whose property is set; empty outside a browser.
 */
export function resolveThemeFromCss(el: HTMLElement): Partial<Theme> {
  if (typeof getComputedStyle !== "function") return {};

  const cs = getComputedStyle(el);
  const theme: Partial<Theme> = {};
  const read = (name: string): string => cs.getPropertyValue(name).trim();

  for (const [key, prop] of Object.entries(THEME_COLOR_VARS)) {
    const value = read(prop);
    if (value) theme[key as keyof typeof THEME_COLOR_VARS] = value;
  }

  const rh = read("--sheetwrite-row-height");
  if (rh) theme.rowHeight = Number.parseFloat(rh);

  // `--sheetwrite-font` may be a full CSS font shorthand including a
  // line-height (`13px / 1.4 system-ui`); canvas `ctx.font` and the px
  // parsers reject that segment, so strip it before mapping.
  const font = read("--sheetwrite-font");
  if (font)
    theme.font = font
      .replace(/\/\s*[\d.]+/, "")
      .replace(/\s{2,}/g, " ")
      .trim();
  return theme;
}

/**
 * Callbacks waiting for a grid's first painted frame. A grid leaves the map
 * when it paints it: the canvas renderer paints in the constructor, the
 * worker renderer when its worker has started, which can take seconds.
 */
const first_frame_waiters = new WeakMap<Grid, Array<() => void>>();

/** On the host while tabs that show with the first frame load; grid.css hides the grid meanwhile. */
const TABS_LOADING_CLASS = "sheetwrite-tabs-loading";

/**
 * Calls `callback` once `grid` has painted its first frame, at once when it
 * already has. Adapters keep their loading cover over the host until then.
 */
export function whenFirstFramePainted(grid: Grid, callback: () => void): void {
  const waiters = first_frame_waiters.get(grid);
  if (waiters) waiters.push(callback);
  else callback();
}

/** Options once the store, when the caller gave one, is apart from its workbook. */
interface GridImplOptions extends GridOptions {
  workbook: Workbook;
}

/** One chunked auto-fit run; its scope cancels the pending frame when it closes. */
interface AutoFitJob {
  readonly scope: Scope;
  completed: boolean;
}

export class GridImpl implements Grid {
  readonly store: Store;
  readonly actions: GridActions;
  private readonly loadable: SheetwriteStore | null;
  /**
   * Store ownership. `true` when the grid constructed its own `SheetwriteStore`
   * (no store was injected via the constructor). Only an owned store is disposed
   * in `destroy()`; a caller-provided store outlives the grid, so freeing its
   * WASM `CellStore` is the caller's responsibility, not ours.
   */
  private readonly owns_store: boolean;
  private readonly host: HTMLElement;
  private readonly scroller: HTMLDivElement;
  private readonly sizer: HTMLDivElement;
  private renderer: Renderer;
  private readonly interactions: InteractionSessions;
  private readonly aria_mirror: AriaMirror;
  private readonly search_controller: SearchController;
  private readonly clipboard: ClipboardController;
  private readonly style_actions: StyleActions;
  /** What the style actions and the lazily loaded merge command read and write. */
  private readonly style_deps: StyleActionsDeps;
  private readonly document: DocumentController;
  private readonly datasource_controller: DatasourceController;
  private readonly geometry: GeometryLayoutController;
  private readonly overlay_painter: OverlayPainter;
  private readonly dom_overlay: DomOverlay;
  private readonly read_windows: ReadWindowController;
  private overscan: number;
  private displayed_hidden_rows: Set<number>;
  /** The active sheet's merges in shown rows, made with the layout. */
  private readonly merges: ShownMerges;
  private displayed_has_view: boolean;
  private readonly transaction_resource_limits: Readonly<TransactionResourceLimits>;
  private read_only: boolean;
  private max_element_height = MAX_ELEMENT_HEIGHT_FALLBACK;
  private last_device_pixel_ratio = 1;
  private tab_bar: HTMLDivElement | null = null;
  private sheet_tabs: SheetTabs | null = null;
  private tab_bar_height = 0;
  /**
   * The tab bar's and the toolbar's heights come from the stylesheet, so they
   * change with the text size and density; the viewport follows them. The
   * ribbon reports its own through `onHeightChange`.
   */
  private readonly chrome_resized: ResizeObserver | null =
    typeof ResizeObserver === "undefined"
      ? null
      : new ResizeObserver((entries) => {
          for (const { target } of entries) {
            if (!target.isConnected) continue;
            const height = target.getBoundingClientRect().height;
            if (target === this.tab_bar) {
              if (height !== this.tab_bar_height) this.set_tab_bar_height(height);
            } else if (height !== this.toolbar_height) {
              this.set_toolbar_height(height);
            }
          }
        });
  private keyboard_policy: boolean | KeyboardOptions | ((e: KeyboardEvent) => boolean) = true;
  private keymap: Keymap;
  /** The active sheet's zoom: its saved `Sheet.zoom` until zoomed here. */
  private zoom = 1;
  /** Each sheet's selection, scroll, split and zoom while another sheet shows. */
  private readonly view_states = new ViewStateController({
    geometry: () => this.geometry,
    scroller: () => this.scroller,
    activeSheet: () => this.active_sheet,
    sheet: () => this.sheet(),
    sheetById: (id) => this.sheet_by_id(id),
    zoom: () => this.zoom,
    toViewRow: (row) => this.to_view_row(row),
    toDataRow: (row) => this.to_data_row(row),
    nearestShownRow: (row, direction) => this.nearest_shown_row(row, direction),
    selection: () => this.getSelection(),
    activeCell: () => this.getActiveSheetCell(),
    setActiveSheet: (id) => this.setActiveSheet(id),
    setZoom: (zoom) => this.setZoom(zoom),
    setSelection: (selection) => this.setSelection(selection),
    scrolled: () => {
      this.read_windows.noteViewportMoved();
      this.schedule_render();
    },
    reachColumn: (col) => void this.reach_column(col),
  });
  private base_theme: Theme;
  /**
   * `base_theme` with the workbook default font as its font: what cells,
   * headers and the editor draw in before zoom. Built once per theme or
   * workbook change, so painting resolves no font per cell.
   */
  private content_theme: Theme;
  /**
   * The grid's root scope. `destroy()` closes it, which closes every scope
   * below: chrome builds, the find bar, the side panel, auto-fit jobs,
   * clipboard actions, summaries and exports.
   */
  private readonly lifetime = new Scope();
  /** The toolbar or ribbon build; a rebuild closes it, so a chunk that loads late is dropped. */
  private readonly chrome_builds = new ScopeSlot(this.lifetime);
  /** The loaded find bar; `null` until its first open, and again after a reset. */
  private find_bar: FindBar | null = null;
  /** The find bar build; a reset closes it, so a chunk that loads late is dropped. */
  private readonly find_bar_builds = new ScopeSlot(this.lifetime);
  /** Built on first use by `auto_filter()`, whose doc says what uses it. */
  private auto_filter_host: (AutoFilterHost & AutoFilterCommandsHost) | null = null;
  /** The dropdown chunk's build; a destroy closes it, so a chunk that loads late is dropped. */
  private readonly auto_filter_builds = new ScopeSlot(this.lifetime);
  /** The open dialog; opening another or destroying the grid closes it. */
  private readonly dialogs = new ScopeSlot(this.lifetime);
  /** What the lazily loaded dialogs use; one is open at a time. */
  private readonly dialog_host: DialogSurface;
  /** Built on first use by `cell_commands()`, whose doc says what uses it. */
  private cell_commands_host: CellCommandsHost | null = null;
  /** Find, dialogs, panels and the dashboard builder whose code is loading on first use. */
  private command_loads = 0;
  /** Keys pressed on the grid while they load, in order. */
  private readonly held_keys: KeyboardEvent[] = [];
  /** The note popover, made once its code is here (see lazy-ui.ts). */
  private notes: NotePopover | null = null;
  /** What the note popover is made with, but its theme, which is the current one then. */
  private readonly note_options: Omit<NotePopoverDependencies, "theme">;
  private readonly action_feedback: ActionFeedback;
  /** A skeleton `renderGridSkeleton` put in the host; it covers it until the first frame. */
  private skeleton: HTMLElement | null;
  /** The renderer has drawn the grid's first frame. */
  private is_first_frame_drawn = false;
  /**
   * Tabs that show with the first frame hold it back while their code loads
   * (see `render_tabs`): the host keeps its skeleton, or stays blank, until
   * the frame and the tabs show together.
   */
  private is_first_frame_held = false;
  private config: GridConfig | undefined;
  private readonly presentation: GridPresentation;
  private readonly hyperlink_activation: NonNullable<GridOptions["hyperlinkActivation"]>;
  private toolbar_height = 0;
  private readonly viewport_el: HTMLDivElement;
  private readonly custom_renderers = new Map<string, CellRenderer>();
  private readonly custom_editors = new Map<string, CellEditor>();

  /** The shell's formula bar hearing the cell edit's draft (internal, see `edit-draft.ts`). */
  private readonly edit_draft_listeners = new Set<EditDraftSink>();
  /**
   * The active cell when {@link goToCell} went to a row the view hides, in
   * sheet coordinates; null otherwise. The selection is then empty.
   */
  private hidden_active: CellAddress | null = null;

  private readonly listeners: { [K in keyof GridEvents]: Set<(e: GridEvents[K]) => void> } = {
    change: new Set(),
    selection: new Set(),
    scroll: new Set(),
    "edit-begin": new Set(),
    "edit-commit": new Set(),
    "cell-mode": new Set(),
    search: new Set(),
    "command-state-change": new Set(),
    "active-sheet": new Set(),
    "history-step": new Set(),
    "hyperlink-activate": new Set(),
    "renderer-fallback": new Set(),
    "datasource-error": new Set(),
    "data-problem": new Set(),
    "loading-change": new Set(),
    "mutation-rejected": new Set(),
    "export-error": new Set(),
    "theme-change": new Set(),
    "chart-select": new Set(),
    "picture-select": new Set(),
    "chart-activate": new Set(),
    "engine-failed": new Set(),
    "engine-restarted": new Set(),
    "engine-family-error": new Set(),
    "key-bindings-change": new Set(),
    "custom-lists-change": new Set(),
    "row-selection-change": new Set(),
    "circular-reference": new Set(),
  };
  /** The loops the store reports and the cell the status bar names. */
  private readonly circular: CircularReferences;
  /** `GridOptions.rowSelection`, which widens the gutter, and its column once made. */
  private readonly row_selection_option: GridOptions["rowSelection"];
  private has_protection_resolver: boolean;
  private row_selection: RowSelection | null = null;

  /** Which renderer actually constructed; set by `create_renderer`. */
  private active_renderer_kind: "canvas" | "worker" = "canvas";

  private theme: Theme;
  private active_sheet: SheetId;
  /** The sheet whose rows the view waits on; a `loading-change` stop reports it. */
  private loading_sheet: SheetId = "";
  private is_loading = false;
  /** Memoized active `Sheet` object; invalidated on store change / tab switch. */
  private active_sheet_cache: Sheet | null = null;
  /** Shows the dashboard view while a dashboard sheet is active; spreadsheet grids only. */
  private dashboard_view: DashboardViewHook | null = null;
  /** Pre-change worksheet state retained for deterministic session fallback through remote batches. */
  private session_sheets: Array<{ id: SheetId; visibility?: SheetVisibility }> = [];
  /** How many columns a sheet keeps open, because the reader went to an empty one. */
  private readonly reached_columns = new Map<SheetId, number>();
  /** The host's width as last observed, so counting columns forces no layout. */
  private host_width: number;
  /** Format Cells' preview of the selection while the dialog is open; nothing reaches the document. */
  private format_preview: PaintedWindowTransform | null = null;
  /**
   * `table-styles.ts`'s `tableRegion`, once loaded: the first sheet with a
   * table loads it, so a workbook without tables never downloads it.
   */
  private table_region: ((table: WorkbookTable, theme: Theme) => StyledRegion | null) | null = null;
  private table_styles_requested = false;
  /** The `min_columns` option, as constructed or last set. */
  private min_columns: number | undefined;
  /**
   * Each sheet's split once View › Split or a split bar changed it (null:
   * removed); a sheet not here shows the split it was loaded with. It is view
   * state, as in Excel: saves write it and no undo step records it.
   */
  private readonly splits = new Map<SheetId, SheetSplit | null>();
  /** The split bars, in their own chunk, loaded the first time a sheet shows a split. */
  private split_bars: SplitBars | null = null;
  /** The freeze bars' grips, from the lazy grid UI. */
  private freeze_bars: FreezeBars | null = null;
  private move_grips: MoveGrips | null = null;
  private move_lines_host: MoveLinesHost | null = null;
  /** Removes the tint of the cells the last undo or redo changed. */
  private flash_timer: number | undefined;
  private readonly refused_edit = new RefusedEdit({
    activeCell: () => {
      const focus = this.selection.focusCell;
      if (!focus) return null;
      const { dataRow: row, col } = this.merges.anchorCell(focus.row, focus.col);
      return { sheet: this.active_sheet, row, col };
    },
    isLoading: (addr) => this.store.getCellLoadState?.(addr) === "unloaded",
    revealActiveCell: () => {
      const focus = this.selection.focusCell;
      if (focus) this.scrollToCell({ sheet: this.active_sheet, ...focus });
      this.schedule_render();
    },
    notify: (message) => this.action_feedback.show(message, "warning"),
  });
  private selection: SelectionModel;
  private readonly mutation_revisions = new MutationRevisionIndex();
  /** The open side panel; closing it runs the panel's cleanup. */
  private readonly side_panels = new ScopeSlot(this.lifetime);
  /** The panel `side_panels` holds open, which `trimMemory` asks to trim. */
  private open_side_panel: GridPanel | null = null;
  /** Engine generation of this grid's store; traps from its reads stop that instance only. */
  private engine_generation: number;
  /** Set once the engine stopped; read-only stays on until the host recreates the grid. */
  private engine_failure: SheetwriteError | null = null;
  /** The epoch in which the last restart ended, or -1. */
  private restarted_at = -1;
  /** Set from the wait for a quiet moment until the document is kept. */
  private keep_timer: number | undefined;
  /** Whether the app has heard that the document isn't kept. */
  private is_unkept_told = false;
  private readonly remove_engine_failure_listener: () => void;
  private store_epoch = 0;
  private window_content_revision = 0;
  private source_sheet: SheetId | null = null;
  private sheet_has_sources = true;
  /** The running auto-fit job; a new job or an edit closes it. */
  private readonly auto_fits = new ScopeSlot(this.lifetime);
  private measure_context: CanvasRenderingContext2D | null = null;
  /** Text widths a pivot's autofit measured, by font and text; its labels repeat from edit to edit. */
  private readonly fit_text_widths = new Map<string, number>();
  private imports: ScopeSlot | null = null;
  private document_operations: ScopeSlot | null = null;
  private readonly has_datasource: boolean;
  private command_state_queued = false;
  private command_state_generation = 0;

  private readonly auto_fit_stats = {
    windowRequests: 0,
    maxWindowCells: 0,
    scheduledChunks: 0,
    completedJobs: 0,
    cancelledJobs: 0,
    committedPatches: 0,
  };

  private resolution_media_query: MediaQueryList | null = null;

  private readonly on_resolution_change = (): void => {
    if (this.lifetime.closed) return;
    this.arm_resolution_listener();
    this.sync_sizer();
    this.read_windows.invalidate();
    this.schedule_render();
  };

  private readonly on_scroll = () => {
    this.read_windows.noteViewportMoved();
    this.schedule_render();
  };
  private readonly dispose_store: () => void;
  /** The object layer, made once its code is here; it loads with the first chart. */
  private object_layer: ObjectLayer | null = null;
  /** ID of the selected slicer or timeline on the active sheet. */
  private selected_slicer: string | null = null;
  private readonly object_layer_options: ObjectLayerOptions;
  /** The chart `selectChart` picked while the object layer's code was loading. */
  private pending_chart: string | null = null;
  /** The picture `selectPicture` picked while the object layer's code was loading. */
  private pending_picture: string | null = null;
  /** Pictures' files, pastes and copies, once their code is here; it loads with the first. */
  private picture_input: PictureInput | null = null;
  private picture_input_load: Promise<PictureInput> | null = null;
  /** Insert › Pictures' file picker, made on first use. */
  private picture_picker: HTMLInputElement | null = null;
  private readonly panel_host: HTMLDivElement;
  /** The side panel's width, kept for every panel this grid opens. */
  private readonly panel_width: PanelWidth;
  /** The cell selection last emitted, to tell a real move from a re-emit. */
  private last_selection_key = "";

  constructor(
    host: HTMLElement,
    opts: GridImplOptions,
    store?: Store,
    ownsStore = store === undefined,
  ) {
    // Settings for an add-on that `initSheetwrite` did not install reject before anything is built.
    for (const name in opts.addons) {
      if (!addons?.has(name)) {
        throw new SheetwriteError(
          "invalid-argument",
          "create-grid",
          errorMessage("addon-not-installed", `Sheetwrite: add-on "${name}" is not installed.`),
          { context: { addon: name } },
        );
      }
    }

    assertRibbonConfig(opts.config?.ribbon);
    assertDatePicker(opts.datePicker);
    this.keymap = new Keymap(opts.config);
    this.transaction_resource_limits = resolveTransactionResourceLimits(
      opts.transactionResourceLimits,
    );
    this.host = host;
    this.presentation = opts.presentation ?? "spreadsheet";
    this.hyperlink_activation =
      opts.hyperlinkActivation === undefined
        ? "open"
        : opts.hyperlinkActivation === "open" ||
            opts.hyperlinkActivation === "event-only" ||
            opts.hyperlinkActivation === "internal-navigation" ||
            opts.hyperlinkActivation === "disabled"
          ? opts.hyperlinkActivation
          : "disabled";
    const workbook = opts.workbook;
    if (!(store instanceof SheetwriteStore)) {
      assertWorkbookAllocationLimits(workbook, {
        storage: opts.datasourceStorage?.mode ?? "dense",
      });
    }

    this.store =
      store ??
      new SheetwriteStore(workbook, opts.data, {
        storage: opts.datasourceStorage?.mode ?? "dense",
        chunkRows: opts.datasourceStorage?.chunkRows,
        cacheBytes: opts.datasourceStorage?.cacheBytes,
        dirtyCellLimit: opts.datasourceStorage?.dirtyCellLimit,
        protectionResolver: opts.protectionResolver,
        mutationPolicy: opts.mutationPolicy,
        transactionResourceLimits: this.transaction_resource_limits,
        onDataProblem: (problem) => {
          warnDataProblem(problem);
          this.tell_problem(problem);
        },
      });
    // A store that the app made has told its own callback, but not this grid's listeners.
    if (store) for (const problem of this.getLoadProblems()) this.tell_problem(problem);

    this.loadable = this.store instanceof SheetwriteStore ? this.store : null;
    // A host store keeps the generation of the engine it was built on.
    this.engine_generation = storeGeneration(this.store) ?? engineGeneration();
    this.store.setProtectionResolver?.(opts.protectionResolver, opts.mutationPolicy);
    this.owns_store = ownsStore;
    this.min_columns = opts.minColumns;

    const datasource = opts.datasource;
    this.has_datasource = datasource !== undefined;
    this.read_only = opts.readOnly ?? false;
    this.config = opts.config;
    this.overscan = opts.overscan ?? DEFAULT_OVERSCAN;
    host.classList.add("sheetwrite");
    this.base_theme = { ...DEFAULT_THEME, ...resolveThemeFromCss(host), ...opts.theme };
    this.host_width = host.clientWidth;
    this.active_sheet = resolveActiveSheet(workbook.sheets, opts.workbook.activeSheet);

    this.session_sheets = workbook.sheets.map(({ id, visibility }) => ({ id, visibility }));
    this.zoom = this.view_states.savedZoom(this.active_sheet);
    this.displayed_hidden_rows = new Set(this.sheet().hiddenRows);
    this.displayed_has_view = this.loadable?.hasView(this.active_sheet) ?? false;
    this.content_theme = withWorkbookFont(this.base_theme, this.store.getWorkbook().defaultFont);
    this.row_selection_option = opts.rowSelection;
    this.has_protection_resolver = opts.protectionResolver !== undefined;
    this.theme = this.with_adaptive_gutter(
      workbook.sheets.find((sheet) => sheet.id === this.active_sheet)?.rowCount ?? 0,
    );

    this.document = new DocumentController({
      store: this.store,
      readOnly: () => this.read_only,
      epoch: () => this.store_epoch,
      materializeVirtualColumns: (patches) => this.materialize_virtual_columns(patches),
      fitPivotOutputs: (applied) => this.fit_pivot_outputs(applied),
      onMutationRejected: (issues) => {
        for (const fn of this.listeners["mutation-rejected"]) fn({ issues });
      },
      onEditRefused: (refusal) => this.refused_edit.onRefused(refusal),
      onHistoryApplied: (patches, step) => {
        this.select_changed_cells(patches);
        this.emit_selection();
        this.show_history_step(patches, step);
        this.render();
      },
      transactionResourceLimits: this.transaction_resource_limits,
      admitTransaction: (operations) => beginGridTransactionAdmission(this, operations),
      trustedResourceCallbacks: true,
    });
    registerGridDocument(this, this.document);
    this.lifetime.add(() => window.clearTimeout(this.flash_timer));
    this.lifetime.add(() => window.clearTimeout(this.keep_timer));
    // Turned, stacked and spread text paints level until its painter loads.
    this.lifetime.add(
      onExcelTextLayoutInstalled(() => {
        this.read_windows.invalidateData();
        this.schedule_render();
      }),
    );
    registerEditDraft(this, {
      subscribe: (listener) => {
        this.edit_draft_listeners.add(listener);
        return () => this.edit_draft_listeners.delete(listener);
      },
      setText: (text, start, end, before_reference) => {
        if (!this.interactions.setEditText(text, start, end, before_reference)) return false;

        // The other surfaces show it too; the one that wrote it holds the text already.
        for (const listener of this.edit_draft_listeners) listener.text(text);
        return true;
      },
      key: (event) => this.run_edit_key(event),
      read: () => this.interactions.openEditor?.draft ?? null,
      focus: () => this.interactions.openEditor?.focus(),
      commit: (navigate) => this.interactions.commitEdit(navigate),
      cancel: () => this.interactions.cancelEdit(),
    });

    // Headless hosts opt out of (or intercept) the stock key bindings once at
    // construction; the input controller consults this on every keydown.
    const keyboard_opt = opts.config?.keyboard ?? true;
    this.keyboard_policy =
      typeof keyboard_opt === "function"
        ? (e: KeyboardEvent) => keyboard_opt(e, this)
        : keyboard_opt;

    for (const [name, r] of Object.entries(opts.renderers ?? {})) {
      this.custom_renderers.set(name, r);
    }

    for (const [name, editor] of Object.entries(opts.editors ?? {})) {
      this.custom_editors.set(name, editor);
    }
    // A grid with custom editors uses their host on the first edit of their cells.
    if (this.custom_editors.size > 0) this.load_lazy_ui(customEditorModule);

    const sheet = this.sheet();
    this.max_element_height = measureMaxElementHeight();
    this.last_device_pixel_ratio = globalThis.devicePixelRatio ?? 1;

    this.geometry = new GeometryLayoutController(
      {
        sheet: () => this.sheet(),
        split: () => this.shown_split(),
        activeSheet: () => this.active_sheet,
        loadable: this.loadable,
        theme: () => this.theme,
        zoom: () => this.zoom,
        maxElementHeight: () => this.max_element_height,
      },
      host.clientHeight - this.tab_bar_height,
    );
    this.merges = new ShownMerges(this.geometry);

    this.selection = new SelectionModel(sheet.rowCount, this.first_col(), this.last_col());

    this.datasource_controller = new DatasourceController(
      {
        datasource,
        columns: (sheet_id) => {
          const live_sheet = this.sheet_by_id(sheet_id);
          if (!live_sheet) throw unknownSheetError(sheet_id);
          return live_sheet.columns;
        },
        loadable: this.loadable,
        activeSheet: () => this.active_sheet,
        rowCount: (sheet_id) => this.sheet(sheet_id).rowCount,
        revision: () => this.store_epoch,
        isCellNewerThan: (address, revision) =>
          this.mutation_revisions.isNewerThan(address, revision),
        retainRevision: (revision) => this.mutation_revisions.retainRevision(revision),
        onRowsLoaded: () => {
          this.store_epoch += 1;
          this.window_content_revision += 1;
          this.schedule_render();
        },
        onVisibleWaitChange: (waiting) => {
          if (waiting) this.loading_sheet = this.active_sheet;
          this.aria_mirror.setBusy(waiting);
          this.is_loading = waiting;
          const event = { sheet: this.loading_sheet, waiting };
          this.tell_later(() => {
            for (const fn of this.listeners["loading-change"]) fn(event);
          });
        },
        onError: (request, cause, retry_in_ms) => {
          const error = datasourceRequestError(request, cause);

          for (const fn of this.listeners["datasource-error"]) {
            fn({ request, error, retryInMs: retry_in_ms });
          }
        },
      },
      sheet.rowCount,
    );
    if (this.has_datasource) storeEngine(this.store)?.loads.awaitPages();

    this.search_controller = new SearchController({
      store: this.store,
      loadable: this.loadable,
      activeSheet: () => this.active_sheet,
      activateSheet: (sheet) => this.setActiveSheet(sheet),
      sheet: (id) => this.sheet(id),
      toViewRow: (data_row) => this.to_view_row(data_row),
      viewportAnchor: () =>
        this.geometry.viewportAnchor(
          this.geometry.toContent(this.scroller.scrollTop),
          this.scroll_left(),
        ),
      scrollToCell: (addr) => this.scrollToCell(addr),
      selectCell: (addr) => this.setSelection({ kind: "cell", addr }),
      setActiveCell: (addr) => {
        this.selection.setActiveCell(addr.row, addr.col);
        this.emit_selection();
        this.schedule_render();
      },
      selectionScope: () => this.find_scope(),
      scheduleRender: () => this.schedule_render(),
      emit: (result) => {
        for (const fn of this.listeners.search) fn(result);
      },
      readOnly: () => this.read_only,
      commit: (patches) => this.document.commit(patches, "replace"),
    });

    this.clipboard = new ClipboardController({
      lifetime: this.lifetime,
      store: this.store,
      selection: () => this.selection,
      hiddenActive: () => this.hidden_active,
      activeSheet: () => this.active_sheet,
      sheet: () => this.sheet(),
      colIndices: () => this.geometry.columnIndices,
      readOnly: () => this.read_only,
      mergeAnchorAt: (row, col) => this.merges.at(row, col),
      toDataRow: (view_row) => this.to_data_row(view_row),
      toViewRow: (data_row) => this.to_view_row(data_row),
      rowSpan: (first, last) => this.row_span(first, last),
      commit: (patches, reason) => this.document.commit(patches, reason),
      undo: () => this.undo(),
      redo: () => this.redo(),
      lastUndo: () => this.document.lastUndo,
      onCutChange: (range) => this.overlay_painter.setCutMark(range),
      loadPasteSpecial: () => import("./paste-special.js"),
      askPasteSpecial: (own_copy) =>
        this.open_dialog(import("./paste-special.js"), (special, host) =>
          special.pasteSpecialDialog(host, own_copy),
        ),
      sheetName: (sheet) => this.sheet_by_id(sheet)?.name,
      keepValidation: () => this.config?.paste?.keepValidation === true,
      onValidationRefused: (refused, warned) => {
        this.validation_refused_notice(refused, warned);
      },
      onPasteRefused: (reason) => {
        this.action_feedback.show(`Nothing was pasted: ${reason}`, "warning");
      },
      onCopyRefused: (reason) => {
        this.action_feedback.show(`Nothing was copied: ${reason}`, "warning");
      },
      pastePicture: async (image, token) =>
        (await this.picture_inputs()).paste(image, token, this.picture_cell()),
      validationReads: () => storeEngine(this.store)?.validationReads,
      // Excel moves or overwrites hidden rows without a word; say so.
      onHiddenRowsMoved: (count, step, spans) => {
        const rows = count === 1 ? "1 hidden row" : `${count} hidden rows`;
        // The rows are the sheet's that is active now; Show them acts on it
        // even after a switch to another sheet.
        const sheet_id = this.active_sheet;
        this.action_feedback.show(
          step === "cut"
            ? `This cut includes ${rows}.`
            : step === "paste"
              ? `This paste moved ${rows}.`
              : `This paste wrote into ${rows}. Paste Options › Paste into visible rows only skips them.`,
          "info",
          {
            label: "Show them",
            run: () => {
              const sheet = this.sheet_by_id(sheet_id);
              if (!sheet) return;
              const shown = [...(sheet.hiddenRows ?? [])].filter((row) =>
                spans.some(({ start, end }) => row >= start && row <= end),
              );
              const patches = rowVisibilityPatches(sheet, shown, false);
              if ((sheet.filters?.length ?? 0) > 0) {
                patches.push({ op: "setSheetMeta", sheet: sheet.id, patch: { filters: [] } });
              }
              if (patches.length > 0) this.document.commit(patches, "structure");
            },
          },
        );
      },
    });

    this.style_deps = {
      store: this.store,
      loadable: this.loadable,
      selection: () => this.selection,
      activeSheet: () => this.active_sheet,
      sheet: () => this.sheet(),
      readOnly: () => this.read_only,
      merges: () => this.sheet().merges ?? [],
      shownMerges: () => this.merges.all,
      anchorCell: (row, col) => this.merges.anchorCell(row, col),
      toDataRow: (view_row) => this.to_data_row(view_row),
      commit: (patches) => this.document.commit(patches, "style"),
    };
    this.style_actions = new StyleActions(this.style_deps);
    this.dialog_host = {
      host: this.host,
      theme: () => this.base_theme,
      returnFocus: () => {
        if (!this.lifetime.closed) this.host.focus();
      },
      adopt: (close) => {
        this.dialogs.next().add(close);
      },
      icons: () => this.config?.icons,
      lookOf: (style) => storeEngine(this.store)?.lookOf(style) ?? PLAIN_LOOK,
    };
    registerDialogHost(this, this.dialog_host, (title, message) => this.alert(title, message));
    registerDialogCode(this, {
      dialogs: () => import("./dialog.js"),
      formatCells: () => import("./format-cells.js"),
    });
    registerConditionalPreview(this, (rule) => {
      storeEngine(this.store)?.setConditionalPreview(rule);
      this.read_windows.invalidateData();
      this.schedule_render();
    });
    registerTableCommands(this, {
      resize: (table) =>
        this.load_command(
          this.with_dialogs(import("./table-commands.js")),
          ([{ resizeTableCommand: resize }, dialogs]) => {
            if (!this.lifetime.closed) void resize({ dialogs, cells: this.cell_commands() }, table);
          },
        ),
      setRow: (table, part, on) =>
        this.load_command(import("./table-commands.js"), ({ tableRowCommand: set_row }) => {
          if (!this.lifetime.closed) set_row(this.cell_commands(), table, part, on);
        }),
      filterHeader: (table) =>
        this.load_command(import("./table-commands.js"), ({ tableFilterHeaderCommand: filter }) => {
          if (!this.lifetime.closed) filter(this.cell_commands(), table);
        }),
      regions: async () => {
        const { tableRegion: table_region } = await import("./table-styles.js");
        return (table) => table_region(table, this.theme);
      },
    });
    registerSelectedSlicer(this, () => {
      const slicers = this.sheet_by_id(this.active_sheet)?.slicers ?? [];
      return slicers.find((slicer) => slicer.id === this.selected_slicer) ?? null;
    });
    registerPivotFitHost(this, {
      joinToken: () => this.document.historyJoin,
      fitColumns: (range, join, widths) => this.fit_columns_to(range, join, widths),
      commitJoined: (patches, join) => this.document.commit(patches, "api", undefined, join),
      revertLast: (join) => {
        if (!this.read_only) this.document.revert(join);
        this.queue_command_state_change();
      },
    });
    // The spreadsheet shell's tab bar, built outside the grid, asks the same questions.
    registerSheetTabActions(this, (tabs) => this.sheet_tab_actions(tabs));
    // Insert › Chart, in the lazy panels chunk, places a new chart in view.
    registerVisibleCells(this, () => this.visible_cells());
    // Saves (`exportSnapshot`, XLSX export) write each sheet's active cell, zoom and
    // split; they are view state.
    registerSheetViews(this, () => this.saved_views());

    this.actions = this.build_actions();

    // host chrome: optional toolbar (top) + viewport (cells) + optional tab bar.
    checkStylePart(host, "grid", "The grid");
    host.style.position = host.style.position || "relative";
    host.style.overflow = "hidden";
    if (!host.hasAttribute("tabindex")) host.tabIndex = 0;
    // Said once, when the focus enters the grid: Tab stays inside it, so name the way out.
    if (!host.hasAttribute("aria-description")) {
      host.setAttribute("aria-description", GRID_EXIT_HINT);
      this.lifetime.add(() => host.removeAttribute("aria-description"));
    }
    const notices = attachNoticeCenter(this, {
      host,
      lifetime: this.lifetime,
      icons: () => this.config?.icons,
      activeCell: () => this.selection.focusCell,
      cellRect: (row, col) => this.cell_client_rect(row, col),
      headerHeight: () => this.theme.headerHeight,
      bottomInset: () => this.tab_bar_height,
    });
    this.action_feedback = attachActionFeedback(this, notices);
    first_frame_waiters.set(this, []);
    this.skeleton = host.querySelector<HTMLElement>(":scope > .sheetwrite-skeleton");
    this.lifetime.add(() => this.remove_skeleton());

    const config = this.config;
    this.create_toolbar(config);

    this.viewport_el = h("div", {
      class: "sheetwrite-viewport",
      style: {
        position: "absolute",
        left: "0",
        right: "0",
        top: `${this.toolbar_height}px`,
        bottom: `${this.tab_bar_height}px`,
      },
    });
    host.appendChild(this.viewport_el);
    this.seed_theme_colors();

    this.sizer = h("div", "sheetwrite-sizer");
    this.scroller = h(
      "div",
      {
        class: "sheetwrite-scroller",
        style: { position: "absolute", inset: "0", overflow: "auto", willChange: "transform" },
      },
      this.sizer,
    );
    this.viewport_el.appendChild(this.scroller);

    // The side panel docks on the right edge, between the ribbon and the tab
    // bar. On a narrow grid it covers the cells, so it stacks above their
    // overlays (selection, editor, objects: up to 7) and below menus (1000).
    this.panel_host = h("div", {
      class: "sheetwrite-panel-host",
      hidden: true,
      style: {
        position: "absolute",
        zIndex: "8",
        right: "0",
        top: `${this.toolbar_height}px`,
        bottom: `${this.tab_bar_height}px`,
      },
    });
    this.panel_width = new PanelWidth(
      () => this.host.clientWidth,
      () => {
        this.place_panel();
        this.sync_sizer();
        this.render();
      },
    );
    host.appendChild(this.panel_host);

    this.renderer = this.create_renderer(opts, this.viewport_el);
    this.renderer.setRenderers(this.custom_renderers);

    const interaction_deps: InteractionDependencies = {
      host,
      scroller: this.scroller,
      viewportEl: this.viewport_el,
      geometry: this.geometry,
      grid: this,
      customEditors: this.custom_editors,
      rowSelection: () => this.row_selection,
      datePicker: opts.datePicker ?? true,
      highlightCells: (ranges) => this.highlightCells(ranges),
      columnHeader: (col) => this.column_header(col),
      toViewRow: (row) => this.to_view_row(row),
      viewRowOf: (cell) => this.merges.viewRowOf(cell),
      editListeners: this.listeners,
      hiddenActive: () => this.hidden_active,
      nearestShownRow: (row, direction) => this.nearest_shown_row(row, direction),
      editActiveCell: (initial) => {
        for (const listener of this.edit_draft_listeners) {
          if (listener.edit?.(initial)) return true;
        }
        return false;
      },
      editDraft: {
        text: (value) => {
          for (const listener of this.edit_draft_listeners) listener.text(value);
        },
        end: () => {
          for (const listener of this.edit_draft_listeners) listener.end();
        },
      },
      openFind: (options) => this.open_find_bar(options),
      editKey: (event) => this.run_edit_key(event),
      keyCommand: (command) => {
        if (command === "nextSheet" || command === "previousSheet" || command === "insertSheet")
          runSheetKey(this, command);
        else runCellCommand(this.cell_commands(), command);
      },
      openAutoFilter: (row, col) =>
        this.with_filter_menu(
          () => import("./autofilter-actions.js"),
          (filters, host) => filters.openAutoFilterMenu(host, row, col),
        ),
      pivotButtonAt: (row, col) => {
        const data_row = this.to_data_row(row);
        return (
          this.pivot_field_buttons().find(
            (button) => button.row === data_row && button.col === col,
          ) ?? null
        );
      },
      pivotExpandButtonAt: (row, col) => {
        if (!pivotsInstalled()) return null;
        const data_row = this.to_data_row(row);
        return (
          storeEngine(this.store)
            ?.pivotExpandButtons(this.active_sheet, { start: data_row, end: data_row + 1 })
            .find((button) => button.col === col) ?? null
        );
      },
      togglePivotItem: (cell) => pivotUiOf(this)?.toggleItem(cell),
      openPivotDropdown: (button) =>
        this.with_filter_menu(
          () => import("./pivot-dropdown.js"),
          (pivots, host) => pivots.openPivotDropdown(host, button),
        ),
      // A pivot's output never opens the cell editor; Show Details comes with the pivots add-on.
      pivotDoubleClick: (cell) => {
        if (placedPivotAt(this, cell) === null) return false;
        pivotUiOf(this)?.doubleClick(cell);
        return true;
      },
      pivotEntry: (cell, text) => pivotUiOf(this)?.entry(cell, text) ?? false,
      pivotReference: (cell, from) =>
        this.config?.generateGetPivotData === false
          ? null
          : (pivotUiOf(this)?.reference(cell, from) ?? null),
      holdKey: (key) => this.command_loads > 0 && this.held_keys.push(key) > 0,
      autoComplete: () => this.config?.autoComplete !== false,
      store: this.store,
      loadable: this.loadable,
      selection: () => this.selection,
      activeSheet: () => this.active_sheet,
      sheet: () => this.sheet(),
      theme: () => this.theme,
      colIndices: () => this.geometry.columnIndices,
      firstCol: () => this.first_col(),
      lastCol: () => this.last_col(),
      nextVisibleCol: (col, dir) => this.next_visible_col(col, dir),
      previousVisibleColumn: (col) => this.geometry.previousVisibleColumn(col),
      colAtX: (content_x) => this.col_at_x(content_x),
      rowAtOffset: (content_y) => this.geometry.rowAtOffset(content_y),
      rowCount: () => this.geometry.rowCount,
      contentTop: () => this.geometry.toContent(this.scroller.scrollTop),
      viewOrigin: () => this.read_windows.paintedView() ?? this.measured_view(),
      viewportH: () => this.viewport_h(),
      colLeftOf: (col) => this.col_left_of(col),
      rowTop: (row) => this.geometry.rowOffset(row),
      rowHeight: (row) => this.geometry.rowHeight(row),
      autoFitColumns: (cols) => this.autoFitColumns(cols),
      previewColumnWidth: (col, width) => {
        this.geometry.previewColumnWidth(col, width);
        this.apply_layout();
        this.schedule_render();
      },
      previewRowHeight: (row, height) => {
        this.geometry.previewRowHeight(row, height);
        this.sync_sizer();
        this.read_windows.invalidate();
        this.schedule_render();
      },
      clearResizePreview: () => {
        this.geometry.clearResizePreview();
        this.apply_layout();
        this.schedule_render();
      },
      dataEdge: (row, col, d_row, d_col) => {
        const capability = this.loadable?.queryCapability(this.active_sheet);
        // While rows are on their way, nobody knows where the data ends.
        if (capability?.status === "incomplete") return d_row === 0 ? col : row;
        return this.dataEdge(row, col, d_row, d_col);
      },
      keyboard: () => this.keyboard_policy,
      keymap: () => this.keymap,
      contentXAt: (viewport_x) => this.content_x_at(viewport_x),
      contentYAt: (viewport_y) => this.content_y_at(viewport_y),
      zoom: () => this.zoom,
      screenRect: (row, col, content_top, scroll_left) =>
        this.screen_rect(row, col, content_top, scroll_left),
      anchorCell: (row, col) => this.merges.anchorCell(row, col),
      toDataRow: (view_row) => this.to_data_row(view_row),
      rowSpan: (first, last) => this.row_span(first, last),
      customLists: () => allCustomLists(this.config?.customLists),
      clearSelection: () => this.clear_selection(),
      emitSelection: () => this.emit_selection(),
      scrollToCell: (addr) => this.scrollToCell(addr),
      activateHyperlink: (addr) => followHyperlink(this, addr),
      hasHyperlink: (addr) => this.getHyperlink(addr) !== null,
      canActivateHyperlinks: this.hyperlink_activation !== "disabled",
      scheduleRender: () => this.schedule_render(),
      undo: () => this.undo(),
      redo: () => this.redo(),
      copy: () => this.run_keyboard_clipboard(this.clipboard.copy()),
      cut: () => this.run_keyboard_clipboard(this.clipboard.cut()),
      paste: () => this.run_keyboard_clipboard(this.clipboard.paste()),
      pasteValues: () => this.run_keyboard_clipboard(this.clipboard.pasteValues()),
      pasteSpecial: () => this.run_keyboard_clipboard(this.clipboard.pasteSpecial({ ask: true })),
      commit: (patches, reason) => this.document.commit(patches, reason),
      refuseUnloaded: (cells) => {
        this.document.refuseUnloaded(unloadedCellsIssue(cells, 0), "fill");
      },
      readOnly: () => this.read_only,
      onEditStart: () => {
        this.notes?.hideCard();
        // As in Excel, a new edit ends the cut that waits for a paste.
        this.clipboard.cancelCut();
      },
      cancelCut: () => this.clipboard.cancelCut(),
      dialogs: this.dialog_host,
    };
    this.interactions = new InteractionSessions(interaction_deps);

    this.interactions.configureMenu(config);

    this.note_options = {
      host,
      scroller: this.scroller,
      cellAt: (client_x, client_y) => {
        // The row header column is not a cell, though hit-testing clamps it to the first one.
        const viewport = this.viewport_el.getBoundingClientRect();
        if (this.geometry.viewportX(client_x, viewport) < this.theme.rowHeaderWidth) return null;

        const cell = this.interactions.cellAtPointer(client_x, client_y);
        return cell ? this.note_cell(cell.row, cell.col) : null;
      },
      noteAt: (address) => this.note_at(address),
      cellRect: (cell) => this.cell_client_rect(cell.row, cell.col),
      shownNotes: (all) => this.shown_notes(all),
      cellsRect: () => {
        const box = this.scroller.getBoundingClientRect();
        const top = box.top + this.scroller.clientTop;
        const row_header = this.theme.rowHeaderWidth;
        const width = this.scroller.clientWidth - row_header;
        const left = box.left + this.geometry.mirrorX(row_header, width, box.width);
        return {
          left,
          top: top + this.theme.headerHeight,
          right: left + width,
          bottom: top + this.scroller.clientHeight,
        };
      },
      rightToLeft: () => this.geometry.rightToLeft,
      // A1 references and the row headers count sheet rows, not view rows.
      editorLabel: ({ address }) =>
        this.presentation === "spreadsheet"
          ? `Note for ${cellA1(address.row, address.col)}`
          : `Note for ${this.column_header(address.col)}, row ${address.row + 1}`,
      commit: (address, text) => this.refused_edit.explain(this.setNote(address, text)),
      returnFocus: () => this.host.focus(),
    };

    this.overlay_painter = new OverlayPainter(this.viewport_el, {
      theme: () => this.theme,
      activeSheet: () => this.active_sheet,
      sheet: () => this.sheet(),
      selection: () => this.selection,
      rowOffsetOf: (row) => this.geometry.rowOffset(row),
      rowPanes: () => this.geometry.rowPanes(),
      columnPanes: () => this.geometry.columnPanes(),
      cellBox: (row, col) => this.cell_box(row, col),
      paneVersion: () => this.geometry.paneVersion,
      zoom: () => this.zoom,
      colLeftOf: (col) => this.col_left_of(col),
      screenRect: (row, col, content_top, scroll_left) =>
        this.screen_rect(row, col, content_top, scroll_left),
      toViewRow: (data_row) => this.to_view_row(data_row),
      isEditing: () => this.interactions.isEditing,
      fillTarget: () => this.interactions.fillPreview,
      fillHandleScreen: (content_top, scroll_left) =>
        this.interactions.fillHandleScreen(content_top, scroll_left),
      fillTip: () => this.interactions.fillTip,
      autoFillTarget: () => this.interactions.autoFillTarget,
      openAutoFillOptions: (client_x, client_y) => {
        this.interactions.openAutoFillOptions(client_x, client_y);
      },
      viewportX: (client_x, viewport) => this.geometry.viewportX(client_x, viewport),
      icons: () => this.config?.icons,
      searchMatches: () => this.search_controller.matches,
      searchActive: () => this.search_controller.active,
      searchVersion: () => this.search_controller.version,
      geometryVersion: () => this.read_windows.geometryVersion,
      shownMerges: () => this.merges.all,
      validationRuleAt: (row, col) => this.validation_rule_at(row, col),
      refusedEdit: () => this.refused_edit.message(),
      pivotButtons: () => this.pivot_field_buttons(),
      pivotExpandButtons: (content_top, height) => this.pivot_expand_buttons(content_top, height),
      scheduleRender: () => this.schedule_render(),
    });

    this.dom_overlay = new DomOverlay(this.viewport_el, {
      host,
      geometry: this.geometry,
    });

    this.dom_overlay.setRenderers(this.custom_renderers);
    this.dom_overlay.setTheme(this.theme);

    this.object_layer_options = {
      viewport: this.viewport_el,
      scroller: this.scroller,
      store: this.store,
      geometry: this.geometry,
      activeSheet: () => this.active_sheet,
      charts: () => {
        // A dashboard draws its charts in its items, not over cells.
        const sheet = this.sheet_by_id(this.active_sheet);
        return isDashboard(sheet) ? [] : (sheet?.charts ?? []);
      },
      theme: () => this.theme,
      zoom: () => this.zoom,
      readOnly: () => this.read_only,
      setChart: (chart) => this.setChart(chart, this.active_sheet),
      removeChart: (id) => this.removeChart(id, this.active_sheet),
      slicers: () => this.sheet_by_id(this.active_sheet)?.slicers ?? [],
      setSlicer: (slicer) => this.setSlicer(slicer, this.active_sheet),
      removeSlicer: (id) => this.removeSlicer(id),
      selectSlicerItems: (slicer, selection) => this.setSlicerSelection(slicer.id, selection),
      onSelectSlicer: (slicer) => {
        this.selected_slicer = slicer?.id ?? null;
        // The Slicer and Timeline tabs follow the selected object.
        this.queue_command_state_change();
      },
      // PivotChart field buttons come with the pivots add-on.
      pivotChartFields: (chart) => pivotUiOf(this)?.chartFields(chart) ?? [],
      openPivotChartField: (chart, button, at) => {
        if (chart.pivot === undefined) return;
        const header: PivotFieldButton = {
          pivot: chart.pivot,
          row: -1,
          col: -1,
          axis: button.axis,
          fields: [button.field],
          filtered: button.filtered,
        };
        this.with_filter_menu(
          () => import("./pivot-dropdown.js"),
          (pivots, host) => pivots.openPivotDropdown(host, header, 0, at),
        );
      },
      focusGrid: () => this.host.focus({ preventScroll: true }),
      icons: () => this.config?.icons,
      onSelect: (chart) => {
        for (const fn of this.listeners["chart-select"]) fn(chart);
      },
      onActivate: (chart) => {
        for (const fn of this.listeners["chart-activate"]) fn(chart);
      },
      openPanel: (chart) => requestPanel(this, (panels) => panels.openChartPanel(this, chart)),
      onElements: (chart, anchor) => showChartElements(this, chart, anchor),
      onFormat: (chart) => showFormatChart(this, chart),
      openMenu: (items, client_x, client_y, opening) =>
        this.interactions.openMenu(items, client_x, client_y, opening),
      isHistoryShortcut: (event) => {
        const action = this.keymap.action(event);
        return action === "undo" || action === "redo";
      },
      pictureClipboardKey: (event, picture) => {
        const action = this.keymap.action(event);
        if (action === "copy" || action === "cut") {
          this.run_keyboard_clipboard(this.copy_picture(picture, action === "cut"));
        } else if (action === "paste") {
          this.run_keyboard_clipboard(this.clipboard.paste());
        } else return false;
        return true;
      },
      pictures: () => this.sheet_by_id(this.active_sheet)?.pictures ?? [],
      media: (id) => this.store.getWorkbook().media?.find((entry) => entry.id === id),
      setPicture: (picture) => this.setPicture(picture, this.active_sheet),
      removePicture: (id) => this.removePicture(id, this.active_sheet),
      pictureMenu: (id) => ({
        editable: () => !this.read_only,
        arrange: (to) => this.arrangePicture(id, to, this.active_sheet),
        editAltText: () => this.editPictureAltText(id),
        remove: () => {
          this.removePicture(id, this.active_sheet);
          // As Delete chart: the frame the menu would refocus is gone.
          this.host.focus({ preventScroll: true });
        },
      }),
      onSelectPicture: (picture) => {
        // Copy writes the clipboard inside the key's gesture, so its code is here first.
        if (picture) void this.picture_inputs();
        for (const fn of this.listeners["picture-select"]) fn(picture);
      },
    };
    // The grid emits no selection at construction; start from the real one so
    // the first re-emit (an undo, say) does not count as a move.
    this.last_selection_key = JSON.stringify(this.getSelection());

    this.aria_mirror = new AriaMirror({
      host,
      scroller: this.scroller,
      overlay: this.overlay_painter.element,
      viewport: this.viewport_el,
      rowCount: sheet.rowCount,
      colCount: this.geometry.columnIndices.length,
      readOnly: this.read_only,
      presentation: this.presentation,
      columnHeader: (col) => this.column_header(col),
      column: (col) => this.sheet().columns[col],
      focusCell: () => this.selection.focusCell,
      descriptionAt: (row, col) => this.cell_description(row, col),
      selection: () => this.selection.toSelection(this.active_sheet),
      rowSelection: () => this.row_selection,
    });

    this.read_windows = new ReadWindowController({
      rowChecks: (rows) => this.row_selection?.checks(rows),
      // Under a filter or hidden rows the headers show sheet row numbers, as in
      // Excel; a view sort keeps view positions, as rows have no order to keep.
      rowNumbers: (rows) => {
        if (!this.displayed_has_view || (this.sheet().sortKeys?.length ?? 0) > 0) return undefined;
        const numbers = new Uint32Array(Math.max(0, rows.end - rows.start));
        for (let index = 0; index < numbers.length; index++) {
          numbers[index] = this.to_data_row(rows.start + index) + 1;
        }
        return numbers;
      },
      // A filtered list's row numbers are blue in Excel. With several
      // filtered lists (the worksheet's and tables'), the rows from the first
      // list's to the last's.
      filteredRows: () => {
        let span: { start: number; end: number } | undefined;
        for (const { autoFilter: auto_filter, filters } of filterScopes(this.sheet())) {
          if (!auto_filter || filters.size === 0) continue;
          const body = autoFilterBody(auto_filter);
          span = span
            ? { start: Math.min(span.start, body.start), end: Math.max(span.end, body.end) }
            : body;
        }
        return span;
      },
      // Header text ends before the filter buttons of an AutoFilter, a
      // table's and of a pivot's fields, as in Excel.
      filterHeaders: () => {
        const spans: FilterHeaderSpan[] = [];
        for (const { autoFilter: auto_filter, hiddenButtons: hidden } of filterScopes(
          this.sheet(),
        )) {
          const range = auto_filter?.range;
          const row = range ? this.to_view_row(range.start.row) : null;
          if (!range || row === null) continue;
          if (!hidden) {
            spans.push({ row, start: range.start.col, end: range.end.col });
            continue;
          }
          for (let col = range.start.col; col <= range.end.col; col++) {
            if (!hidden.has(col)) spans.push({ row, start: col, end: col });
          }
        }
        for (const button of this.pivot_field_buttons()) {
          const view_row = this.to_view_row(button.row);
          if (view_row !== null) spans.push({ row: view_row, start: button.col, end: button.col });
        }
        return spans.length > 0 ? spans : undefined;
      },
      renderer: () => this.renderer,
      domOverlay: this.dom_overlay,
      overlayPainter: this.overlay_painter,
      ariaMirror: this.aria_mirror,
      geometry: this.geometry,
      datasource: this.datasource_controller,
      datasourceEnabled: Boolean(datasource),
      store: this.store,
      activeSheet: () => this.active_sheet,
      theme: () => this.theme,
      overscan: () => this.overscan,
      zoom: () => this.zoom,
      storeEpoch: () => this.window_content_revision,
      viewportHeight: () => this.viewport_h(),
      viewportWidth: () => this.viewport_el.clientWidth,
      datasourceColumnCount: () => this.sheet_by_id(this.active_sheet)?.columns.length ?? 0,
      scrollTop: () => this.scroller.scrollTop,
      scrollLeft: () => this.scroll_left(),
      scrollerWidth: () => this.scroller.clientWidth,
      scrollerHeight: () => this.scroller.clientHeight,
      repositionEditor: (content_top, scroll_left) =>
        this.reposition_editor(content_top, scroll_left),
      emitScroll: (event) => {
        for (const fn of this.listeners.scroll) fn(event);
      },
      onEngineTrap: (cause) => {
        this.on_engine_failed(stopEngine(cause, this.engine_generation));
      },
      regionStyles: () => this.region_styles_window(),
      hiddenStartsIn: (rows, cols) => this.merges.hiddenStartsIn(rows, cols),
      previewWindow: () => this.format_preview,
    });
    this.row_selection = createRowSelection(opts.rowSelection, interaction_deps, {
      listeners: this.listeners["row-selection-change"],
      menu: this.interactions,
      readWindows: this.read_windows,
      mirror: this.aria_mirror,
    });

    // With their code here (a page that has preloaded it), the lazy parts are
    // made at once, as when they were part of the first load.
    this.mount_lazy_ui();
    this.sync_objects();
    if (config?.tabs !== false) this.build_tab_bar();

    this.dispose_store = this.store.on("change", (event) => this.on_store_change(event));
    this.circular = new CircularReferences(this.store.circularReferences());

    this.apply_layout();
    this.scroller.addEventListener("scroll", this.on_scroll, {
      passive: true,
      signal: this.lifetime.signal,
    });
    // Image files dropped on the cells become pictures where they drop.
    this.scroller.addEventListener(
      "dragover",
      (event) => {
        if (!this.takes_picture_drop(event)) return;
        // Taking the drag shows the copy cursor and keeps the browser from opening the file.
        event.preventDefault();
        if (event.dataTransfer) event.dataTransfer.dropEffect = "copy";
      },
      { signal: this.lifetime.signal },
    );
    this.scroller.addEventListener("drop", (event) => this.drop_pictures(event), {
      signal: this.lifetime.signal,
    });

    if (typeof ResizeObserver !== "undefined") {
      const resize_observer = new ResizeObserver(() => this.on_resize());
      resize_observer.observe(host);
      this.lifetime.add(() => resize_observer.disconnect());
      this.lifetime.add(() => this.chrome_resized?.disconnect());
    }

    this.arm_resolution_listener();
    this.attach_panels();
    // A host store built before an engine stop starts this grid read-only.
    if (this.engine_generation !== engineGeneration()) this.on_engine_failed(engineFailedError());
    // Excel always has an active cell, so selection commands work from the
    // start. Setting it moves no focus; a host's own `setSelection` replaces it.
    this.selection.set(this.start_selection());
    this.open_split_at_top_left_cell();
    this.render();
    if (this.active_renderer_kind === "canvas") this.first_frame_painted();
    // Paint code that arrives later (colour scales, data bars, icon sets)
    // needs the windows read again: they carry what it draws.
    this.lifetime.add(onPaintModuleLoaded(() => this.read_windows.readAgain()));
    // The lazy grid UI loads once this first frame has painted and the page is idle.
    schedulePreload(this.host, this.lifetime.signal, () => this.preload_ui());
    this.lifetime.add(
      onEngineFamilyFailure((families, error) => {
        // The cells that wait for the code now show their text, not a loading bar.
        this.read_windows.readAgain();
        for (const fn of this.listeners["engine-family-error"]) fn({ families, error });
      }),
    );
    // Registered last: a constructor that throws earlier leaves no listener
    // behind. A trap in the first paint reaches `on_engine_failed` through `onEngineTrap`.
    this.remove_engine_failure_listener = onEngineFailure((failure, store) => {
      if (store === null || store === this.store) this.on_engine_failed(failure);
    });
    // A failing add-on hook destroys this grid and rethrows.
    addons?.attach(this, opts.addons);
  }

  /**
   * The engine stopped. Its instance can be half-written, so this grid keeps
   * its last frame, refuses edits at once and never reads the store again.
   * The chrome update and the event run one microtask later, so host code
   * cannot replace the `engine-failed` error of the failing call.
   */
  private on_engine_failed(failure: SheetwriteError): void {
    if (this.lifetime.closed || this.engine_failure) return;

    this.engine_failure = failure;
    const was_read_only = this.read_only;
    this.read_only = true;
    this.read_windows.freeze();
    runApart(() => this.loadable?.answerNotLoaded());
    // A microtask cannot be cancelled, so it reads the closed state instead.
    queueMicrotask(() => {
      if (this.lifetime.closed) return;

      const stopped = this.loadable?.stoppedChange ?? null;
      let is_prevented = false;
      const event: GridEvents["engine-failed"] = {
        error: failure,
        change: stopped,
        get defaultPrevented() {
          return is_prevented;
        },
        preventDefault: () => {
          is_prevented = true;
        },
      };
      runApart(() => this.sync_read_only_chrome(true, this.interactions.openEditor !== null));
      for (const fn of this.listeners["engine-failed"]) runApart(() => fn(event));
      // A listener may have destroyed the grid to make a new one.
      if (this.lifetime.closed) return;
      if (is_prevented) this.interactions.reconcile("read-only");
      else void this.restart_after_stop(stopped, was_read_only);
    });
  }

  private async restart_after_stop(stopped: Transaction | null, read_only: boolean): Promise<void> {
    const store = this.loadable;
    const stopped_at = store?.currentEpoch;
    // Without a change, the same picture or calculation would stop the next engine too.
    // Two grids of a page share the engine. When a picture of one stops the new engine as well,
    // the other can't tell that it wasn't its own and gives up too, if it wasn't edited in between.
    const stops_again = stopped === null && this.restarted_at === this.store_epoch;
    if (!store?.isKept || stopped_at === undefined) {
      this.say_stopped();
      return;
    }

    try {
      const { restartAfterStop: restart_after_stop } = await import("./engine-restart.js");
      await restart_after_stop(
        {
          store,
          stoppedAt: stopped_at,
          signal: this.lifetime.signal,
          resume: () => this.resume(read_only),
          tellRestarted: (notMade) => {
            for (const fn of this.listeners["engine-restarted"]) runApart(() => fn({ notMade }));
          },
          notify: (options) => this.notify(options),
          sayStopped: (action) => this.say_stopped(action),
        },
        stopped,
        stops_again,
      );
    } catch (error) {
      if (this.lifetime.closed) return;
      this.say_stopped();
      reportError(error);
    }
  }

  private say_stopped(action?: NoticeOptions["action"]): void {
    this.notify({
      kind: "error",
      duration: 0,
      message:
        "The spreadsheet stopped and can't go on. You see its last picture. Reload the page.",
      action,
    });
  }

  /** Shows the store again, whose workbook a new engine made, at the same place. */
  private resume(read_only: boolean): void {
    const editor = this.interactions.openEditor;
    const draft = editor?.draft;
    const edited = this.interactions.editedCell;
    const selection_start = editor?.selectionStart ?? 0;
    const root = this.host.getRootNode() as Document | ShadowRoot;
    const focused = root.activeElement ?? document.activeElement;
    // He may be typing in the formula bar or in another part of the page.
    const is_elsewhere = !this.host.contains(focused) && focused?.contains(this.host) === false;
    this.engine_failure = null;
    this.engine_generation = engineGeneration();
    this.read_only = read_only;

    this.document_operations?.close();
    this.read_windows.thaw();
    this.read_windows.resetDocument();
    this.document.destroy();
    this.clipboard.cancel();
    this.reached_columns.clear();
    this.store_epoch += 1;
    this.window_content_revision += 1;
    this.restarted_at = this.store_epoch;

    runApart(() => this.sync_read_only_chrome(read_only));
    this.view_states.leave(this.geometry.splitView);
    runApart(() => this.show_sheet(this.active_sheet));
    if (!draft || !edited) return;
    // A click may have moved the selection while nothing could be stored.
    this.setSelection({ kind: "cell", addr: edited });
    this.interactions.setEditText(draft.text, selection_start, draft.caret);
    if (is_elsewhere && focused instanceof HTMLElement) focused.focus();
    else this.interactions.openEditor?.focus();
  }

  /**
   * Keeps the document outside the engine, so that nobody loses his work when
   * that stops. A grid that is only read has none to lose. It waits a moment,
   * for the first picture or for the next change of somebody who is typing.
   */
  private keep_document(): void {
    const store = this.loadable;
    const is_done = !store || (store.isKept && !store.isKeptOutdated);
    if (is_done || this.read_only || this.keep_timer !== undefined) return;

    this.keep_timer = window.setTimeout(() => {
      whenIdle(this.lifetime.signal, () => {
        void this.keep_when_idle(store);
      });
    }, KEEP_AFTER_MS);
  }

  private async keep_when_idle(store: SheetwriteStore): Promise<void> {
    try {
      if (!this.interactions.isEditing) {
        // The restart's own code comes now too: later there may be no network.
        await Promise.all([loadEngineFamilies(["memory"]), import("./engine-restart.js")]);
        if (this.lifetime.closed || this.engine_failure) return;
        await store.keepDocument();
        this.is_unkept_told = false;
      }
    } catch (error) {
      // Everything but the restart works without the copy, and the next change tries again.
      if (!this.is_unkept_told) reportError(error);
      this.is_unkept_told = true;
      return;
    } finally {
      this.keep_timer = undefined;
    }

    // Again, when something changed meanwhile.
    if (!this.lifetime.closed) this.keep_document();
  }

  /** Listen for first use without fetching the panel chunk on ordinary grids. */
  private attach_panels(): void {
    if (this.presentation !== "spreadsheet") return;
    this.lifetime.add(attachPanelTriggers(this, this.config?.icons));
  }

  private refresh_source_presence(): void {
    const engine = storeEngine(this.store);
    this.source_sheet = this.active_sheet;
    if (!engine || engine.isPaged(this.active_sheet)) {
      this.sheet_has_sources = true;
      return;
    }
    const sources = engine.captureSheetSources(this.active_sheet);
    this.sheet_has_sources = !sources || sources.formulaOffsets.length > 0;
  }

  /** Bring every grid part up to date with one committed store change. */
  private on_store_change(event: ChangeEvent): void {
    this.store_epoch += 1;
    this.cancel_auto_fit();
    this.mutation_revisions.record(event.transaction.patches, this.store_epoch);
    this.active_sheet_cache = null;
    this.clipboard.storeChanged(event);

    // Presence learned during this change describes the state after it, which
    // cannot vouch for cells it just stopped computing (e.g. a removed spill).
    const presence_known = this.source_sheet === this.active_sheet;
    const window_changed = this.transaction_affects_window(event.transaction.patches);
    if (window_changed) this.window_content_revision += 1;

    const effects = this.classify_patches(event);
    const view_changed = (effects & VIEW_EFFECTS) !== 0;
    this.follow_session_sheets(event.transaction.patches);

    const had_view = this.displayed_has_view;
    this.displayed_has_view = this.loadable?.hasView(this.active_sheet) ?? false;
    if (effects & (RESET_DATASOURCE | REFETCH_MOVED_CELLS)) {
      this.datasource_controller.reset(this.sheet().rowCount);
    }
    if (effects & RESET_DATASOURCE) {
      this.mutation_revisions.clear();
      this.displayed_hidden_rows = new Set(this.sheet().hiddenRows);
    }

    const change = effects & RESET_DATASOURCE ? "structure" : view_changed ? "view" : "value";
    this.interactions.reconcile(change);

    // A note edit holds a data address that a structure change moves; geometry
    // changes move the shown card away from its cell.
    if (change === "structure") this.notes?.dismiss();
    else if (change === "view") this.notes?.hideCard();

    if (effects & (REBUILD_ROWS | RECONCILE_VIEW)) this.rebuild_index();
    else if (effects & RESIZE_ROWS) this.resize_rows(event.transaction.patches);
    // More rows can widen the row numbers, so the columns have less room.
    if (effects & (REBUILD_COLUMNS | REBUILD_ROWS)) this.rebuild_column_index();
    // Rows that hide, show or move take the merged cells along.
    if (effects & (REBUILD_COLUMNS | REBUILD_ROWS | RECONCILE_VIEW | APPLY_LAYOUT))
      this.apply_layout();
    if (effects & GEOMETRY_CHANGED) this.read_windows.invalidateData();
    this.search_controller.refreshAfterChange(
      event.transaction.patches,
      this.active_sheet,
      presence_known && !this.sheet_has_sources,
    );

    if (effects & RECONCILE_VIEW) {
      this.selection.setBounds(this.geometry.rowCount, this.first_col(), this.last_col());
      if (this.selection_keeps_through_filter(event.transaction.patches, had_view)) {
        // An AutoFilter hides only rows below its header, so a selection on
        // the header (where its button was pressed) or above stays, as in Excel;
        // so does any selection while no row was or is hidden.
        this.read_windows.invalidateData();
      } else {
        // Selection uses view-row positions: remote/history permutations must reset
        // it and scroll just like named actions, before change listeners run.
        this.selection.clear();
        this.emit_selection();
        this.scroller.scrollTop = 0;
        this.read_windows.noteViewportMoved();
        this.read_windows.invalidateData();
      }
    }

    // A filter cleared or changed: the hidden active cell is selected once its
    // row shows.
    const hidden = this.hidden_active;
    if (hidden && effects & RECONCILE_VIEW) {
      const row = this.to_view_row(hidden.row);
      if (row !== null) {
        const cell = { ...hidden, row };
        this.setSelection({ kind: "cell", addr: cell });
        this.scrollToCell(cell);
      }
    }

    if (effects & SHEETS_CHANGED) this.render_tabs();
    if (
      event.transaction.patches.some(
        (patch) => patch.op === "setNote" && patch.addr.sheet === this.active_sheet,
      )
    ) {
      this.aria_mirror.bumpVersion();
      this.notes?.refresh();
    }

    this.row_selection?.applyOps(event.transaction.patches);
    this.move_grips?.follow(event.transaction.patches);
    // Chart edits, undo and sheet changes all arrive here.
    this.sync_objects();
    this.schedule_render();
    this.keep_document();
    this.follow_circular_references(event);
    for (const fn of this.listeners.change) fn(event);
    this.queue_command_state_change();
  }

  /** Reports a loop `event` closed, and warns of the first one, as Excel does. */
  private follow_circular_references(event: ChangeEvent): void {
    const closed = this.circular.follow(this.store.circularReferences(), event);
    if (closed === null) return;
    const { cell, loops } = closed;
    for (const fn of this.listeners["circular-reference"]) fn({ cell, loops });
    if (closed.warn) this.alert(CIRCULAR_REFERENCE_TITLE, CIRCULAR_REFERENCE_WARNING);
  }

  /** Row metadata edits also update `displayed_hidden_rows`, which decides whether the view is rebuilt. */
  private classify_patches({ source, transaction }: ChangeEvent): number {
    let effects = 0;

    for (const patch of transaction.patches) {
      if (changesSheetTabs(patch)) effects |= SHEETS_CHANGED;
      if (movedCellSheets(patch).includes(this.active_sheet)) {
        // A block move carries merged cells along.
        if (patch.op === "moveCells") effects |= APPLY_LAYOUT;
        if (source === "remote") effects |= REFETCH_MOVED_CELLS;
      }
      if (!("sheet" in patch) || patch.sheet !== this.active_sheet) continue;

      if (!annotates_sheet(patch)) effects |= GEOMETRY_CHANGED;

      if (
        (patch.op === "setSheetMeta" &&
          (patch.patch.sortKeys !== undefined ||
            patch.patch.filters !== undefined ||
            patch.patch.autoFilter !== undefined ||
            patch.patch.rowGroups !== undefined)) ||
        // A table's filters, AutoFilter or rows changed while it or the view filters.
        (patch.op === "updateTable" &&
          (patch.patch.columns !== undefined ||
            patch.patch.autoFilter !== undefined ||
            patch.patch.headerRow !== undefined ||
            patch.patch.totalsRow !== undefined ||
            patch.patch.range !== undefined) &&
          (this.displayed_has_view || (this.loadable?.hasView(this.active_sheet) ?? false)))
      ) {
        effects |= RECONCILE_VIEW;
      } else if (patch.op === "setRowMeta") {
        const hidden = this.sheet().hiddenRows?.has(patch.row) ?? false;
        if (hidden !== this.displayed_hidden_rows.has(patch.row)) effects |= RECONCILE_VIEW;
        if (hidden) this.displayed_hidden_rows.add(patch.row);
        else this.displayed_hidden_rows.delete(patch.row);
      }

      if (isAxisEdit(patch)) {
        effects |= RESET_DATASOURCE;
        // The store has already removed a query that the edit cleared.
        if (
          (effects & RECONCILE_VIEW) === 0 &&
          (this.displayed_has_view || (this.loadable?.hasView(this.active_sheet) ?? false))
        ) {
          effects |= RECONCILE_VIEW;
        }
      }

      if (
        patch.op === "addRows" ||
        patch.op === "removeRows" ||
        patch.op === "moveRows" ||
        (patch.op === "setSheetMeta" && patch.patch.rowGroups !== undefined)
      ) {
        effects |= REBUILD_ROWS;
      } else if (patch.op === "setRowMeta") {
        effects |= RESIZE_ROWS;
      } else if (
        patch.op === "addColumns" ||
        patch.op === "removeColumns" ||
        patch.op === "moveColumns" ||
        patch.op === "setColumn"
      ) {
        effects |= REBUILD_COLUMNS;
      }

      if (patch.op === "addMerge" || patch.op === "removeMerge" || patch.op === "setSheetMeta") {
        effects |= APPLY_LAYOUT;
      }
    }

    return effects;
  }

  /**
   * Replay sheet adds, removals, moves and visibility changes on the session's
   * sheet list, so the active sheet moves to the neighbour a user would expect.
   */
  private follow_session_sheets(patches: readonly DocumentOp[]): void {
    const session_sheets = this.session_sheets.map((sheet) => ({ ...sheet }));
    let session_active = this.active_sheet;

    for (const patch of patches) {
      if (patch.op === "addSheet") {
        session_sheets.splice(patch.sheet.order, 0, {
          id: patch.sheet.id,
          visibility: patch.sheet.visibility,
        });
      } else if (patch.op === "removeSheet") {
        const index = session_sheets.findIndex((sheet) => sheet.id === patch.sheet);
        if (index < 0) continue;

        session_sheets.splice(index, 1);
        if (session_active === patch.sheet) {
          session_active =
            visibleSheetNeighbor(session_sheets, patch.sheet, index) ?? session_active;
        }
      } else if (patch.op === "moveSheet") {
        const index = session_sheets.findIndex((sheet) => sheet.id === patch.sheet);
        const [sheet] = index >= 0 ? session_sheets.splice(index, 1) : [];
        if (sheet) session_sheets.splice(patch.to, 0, sheet);
      } else if (patch.op === "setSheetVisibility") {
        const sheet = session_sheets.find((candidate) => candidate.id === patch.sheet);
        if (!sheet) continue;

        sheet.visibility = patch.visibility;
        if (session_active === patch.sheet && patch.visibility !== "visible") {
          session_active = visibleSheetNeighbor(session_sheets, patch.sheet) ?? session_active;
        }
      }
    }

    const sheets = this.store.getWorkbook().sheets;
    session_active = resolveActiveSheet(sheets, session_active);

    if (session_active !== this.active_sheet) this.setActiveSheet(session_active);
    this.session_sheets = sheets.map(({ id, visibility }) => ({ id, visibility }));
  }

  private transaction_affects_window(patches: readonly DocumentOp[]): boolean {
    // The handler runs before a removed or hidden active sheet is replaced, so
    // the old sheet may be gone; the sheet switch repaints everything anyway.
    const sheet = this.sheet_by_id(this.active_sheet);
    if (!sheet) return true;
    // Presence is read after the first change on each sheet, so that change may
    // have removed the last formula (and its spill); repaint it conservatively.
    if (this.source_sheet !== this.active_sheet) {
      this.refresh_source_presence();
      return true;
    }
    // A change without operations is a recalculation: volatile functions, or
    // an engine family arriving (pivots and the data model wait for theirs).
    // Any computed cell may hold a new value, so the window is read again.
    if (patches.length === 0) return true;

    let affects_window = false;
    const engine = storeEngine(this.store);
    // A source-free active sheet cannot receive computed values from another
    // cell or sheet. Formula/ref presence is sticky until a sheet switch, so
    // removing a spill anchor still refreshes its former children. Unknown
    // stores, paged loads, conditional formats, validation and merge anchors
    // stay conservative: their displayed result may depend on off-window data.
    const dependent_display = Boolean(
      this.sheet_has_sources ||
      !engine ||
      engine.isPaged(this.active_sheet) ||
      sheet.conditionalFormats?.length ||
      sheet.validationRules?.length ||
      sheet.merges?.length ||
      sheet.pivots?.length,
    );
    let painted: PaintedCells | null = null;
    for (const patch of patches) {
      let range: Range | CellAddress;
      switch (patch.op) {
        case "set":
          if (patch.addr.sheet === this.active_sheet && patch.value.kind === "formula")
            this.sheet_has_sources = true;
          range = patch.addr;
          break;

        case "setRange":
          if (
            patch.range.sheet === this.active_sheet &&
            patch.cells.some((cell) => cell.value.kind === "formula")
          )
            this.sheet_has_sources = true;
          range = patch.range;
          break;

        case "setBlock":
          if (patch.range.sheet === this.active_sheet && patch.block.formulas?.length)
            this.sheet_has_sources = true;
          range = patch.range;
          break;

        case "restoreBlock":
          if (patch.range.sheet === this.active_sheet) this.sheet_has_sources = true;
          range = patch.range;
          break;

        case "setRangeStyle":
        case "clearRange":
        case "permuteRows":
          range = patch.range;
          break;

        case "setNote":
          continue;

        default:
          affects_window = true;
          continue;
      }

      if (affects_window || dependent_display || this.sheet_has_sources) {
        affects_window = true;
        continue;
      }

      // Large off-screen batches pay for one window snapshot, not one per patch.
      painted ??= this.read_windows.paintedCells();
      affects_window =
        "start" in range
          ? painted.intersects(range.sheet, range.start, range.end)
          : painted.intersects(range.sheet, range, range);
    }

    return affects_window;
  }

  private create_renderer(opts: GridOptions, host: HTMLElement): Renderer {
    if (opts.renderer === "worker") {
      try {
        let worker: WorkerRenderer;
        worker = new WorkerRenderer(
          opts.workerUrl,
          {},
          (error) => this.fallback_worker_renderer(worker, error),
          () => this.first_frame_painted(),
        );
        worker.mount(host, this.theme);
        this.active_renderer_kind = "worker";
        return worker;
      } catch (error) {
        // Worker unavailable (no OffscreenCanvas / construction blocked) —
        // fall back observably after post-construction subscribers can attach.
        this.emit_renderer_fallback(error);
      }
    }
    const canvas = new CanvasRenderer();
    canvas.mount(host, this.theme);
    this.active_renderer_kind = "canvas";
    return canvas;
  }

  private fallback_worker_renderer(worker: WorkerRenderer, error: unknown): void {
    if (
      this.lifetime.closed ||
      this.renderer !== worker ||
      this.active_renderer_kind !== "worker"
    ) {
      return;
    }

    worker.destroy();
    const canvas = new CanvasRenderer();
    canvas.mount(this.viewport_el, this.theme);
    canvas.setRenderers(this.custom_renderers);
    this.renderer = canvas;
    this.active_renderer_kind = "canvas";
    this.apply_layout();
    // A worker that failed before its first frame leaves the host covered: paint now.
    this.render();
    this.first_frame_painted();
    this.emit_renderer_fallback(error);
  }

  /**
   * The first frame is on screen: release the adapters waiting for it, and
   * take the skeleton off the host at once, so the sheet looks ready as soon
   * as its values show.
   */
  private first_frame_painted(): void {
    this.is_first_frame_drawn = true;
    if (this.is_first_frame_held) return;
    const waiters = first_frame_waiters.get(this);
    if (!waiters) return;

    first_frame_waiters.delete(this);
    this.remove_skeleton();
    for (const waiter of waiters) waiter();
  }

  /** Show the first frame that tabs still loading held back, now that they are here or failed. */
  private release_first_frame(): void {
    if (!this.is_first_frame_held) return;
    this.is_first_frame_held = false;
    this.host.classList.remove(TABS_LOADING_CLASS);
    if (this.is_first_frame_drawn) this.first_frame_painted();
  }

  private remove_skeleton(): void {
    if (!this.skeleton) return;

    this.skeleton.remove();
    this.skeleton = null;
    this.host.removeAttribute("aria-busy");
  }

  /**
   * Tells listeners a microtask later: much can happen in the constructor, and
   * the controller of the framework components adds its own right after it.
   */
  private tell_later(tell: () => void): void {
    queueMicrotask(() => {
      if (!this.lifetime.closed) tell();
    });
  }

  private tell_problem(problem: Problem): void {
    this.tell_later(() => {
      for (const fn of this.listeners["data-problem"]) fn(problem);
    });
  }

  private emit_renderer_fallback(error: unknown): void {
    const failure = normalizeSheetwriteError(error, "renderer-fallback", "renderer-worker", {
      requested: "worker",
    });
    console.warn(`Sheetwrite: the grid draws on the page, without its worker: ${failure.message}`);
    this.tell_later(() => {
      for (const fn of this.listeners["renderer-fallback"]) {
        fn({ requested: "worker", error: failure });
      }
    });
  }

  rendererKind(): "canvas" | "worker" {
    return this.active_renderer_kind;
  }

  isLoading(): boolean {
    return this.is_loading;
  }

  getLoadProblems(): readonly Problem[] {
    return this.engine_failure ? [] : (storeEngine(this.store)?.problems() ?? []);
  }

  private sheet(id: SheetId = this.active_sheet): Sheet {
    if (id === this.active_sheet && this.active_sheet_cache) return this.active_sheet_cache;

    const stored = this.store.getWorkbook().sheets.find((sheet) => sheet.id === id);
    if (!stored) throw unknownSheetError(id);
    const target = this.column_count(stored);
    const sheet =
      target > stored.columns.length ? { ...stored, columns: [...stored.columns] } : stored;
    if (sheet !== stored) append_pad_columns(sheet.columns, target);
    if (id === this.active_sheet) this.active_sheet_cache = sheet;
    return sheet;
  }

  /**
   * How many columns `stored` shows: its own, `min_columns`, up to the reader's or the file's cell, and
   * in a spreadsheet for the free width, with one past the edge; an exact fit does not scroll sideways.
   */
  private column_count(stored: Sheet): number {
    const own = stored.columns.length;
    const reached = this.reached_columns.get(stored.id) ?? (stored.activeCell?.col ?? -1) + 1;
    const open = Math.max(own, this.min_columns ?? 0, reached);
    if (this.presentation === "data-grid") return Math.max(own, this.min_columns ?? 0);
    let free = this.host_width / this.zoom;
    free -= adaptiveRowHeaderWidth(this.base_theme, stored.rowCount);
    for (const column of stored.columns) {
      if (free <= 0) return open;
      if (column.visible !== false) free -= column.width;
    }
    return free <= 0 ? open : Math.max(open, own + Math.ceil(free / DEFAULT_COL_WIDTH) + 1);
  }

  /** Counts the active sheet's columns again and shows as many. */
  private refill_columns(): void {
    const shown = this.sheet().columns.length;
    this.active_sheet_cache = null;
    if (this.sheet().columns.length === shown) return;
    this.rebuild_column_index();
    this.apply_layout();
    this.schedule_render();
  }

  /** Keeps the selected column open when a smaller width or zoom would no longer need it. */
  private keep_selected_column(): void {
    const selected = this.selection.focusCell?.col ?? 0;
    const own = this.sheet_by_id(this.active_sheet)?.columns.length ?? 0;
    if (selected >= own) this.reached_columns.set(this.active_sheet, selected + 1);
  }

  private sheet_by_id(id: SheetId): Sheet | null {
    return this.store.getWorkbook().sheets.find((sheet) => sheet.id === id) ?? null;
  }

  private viewport_h(): number {
    return this.viewport_el.clientHeight;
  }

  private build_tab_bar(): void {
    // Positioning is behavior (the viewport ends above the bar); its height
    // and everything cosmetic live in tabs.css behind CSS custom properties
    // seeded from the theme, so host CSS can restyle freely.
    const bar = h("div", {
      class: "sheetwrite-scope sheetwrite-tabbar",
      "data-density": "compact",
      style: { position: "absolute", left: "0", right: "0", bottom: "0" },
    });
    this.host.appendChild(bar);
    this.tab_bar = bar;
    this.chrome_resized?.observe(bar);
    const sheet_count = this.store.getWorkbook().sheets.length;
    if (
      sheetTabsModule.loaded &&
      !this.is_first_frame_drawn &&
      !tabsShowAtOnce(sheet_count, this.config?.tabs)
    ) {
      // A single sheet's tabs may follow its cells (`tabsShowAtOnce`), and
      // building them took 8 of the 38 ms `createGrid` spent on a 2,000-row
      // sheet, so they fill the bar right after the first frame. The empty
      // bar keeps their height, so nothing moves, and a pointer or focus that
      // reaches the grid sooner fills it at once, so nobody reaches it empty.
      this.sync_tab_bar_theme();
      schedulePreload(this.host, this.lifetime.signal, () => this.mount_lazy_ui(), {
        idle: false,
      });
      return;
    }

    const tabs = sheetTabsModule.loaded;
    if (tabs) this.mount_tabs(tabs.SheetTabs);
    this.sync_tab_bar_theme();
    this.render_tabs();
  }

  /** Fill the tab bar with its tabs once their code is here. */
  private mount_tabs(sheet_tabs: typeof SheetTabs): void {
    const bar = this.tab_bar;
    if (!bar) return;
    const tab_actions = this.sheet_tab_actions(() => this.sheet_tabs);
    this.sheet_tabs = new sheet_tabs(bar, {
      onActivate: (id) => this.setActiveSheet(id),
      focusSheet: () => this.host.focus({ preventScroll: true }),
      onAdd: (index) => insertSheet(this, index),
      onRemove: (id) => tab_actions.remove(id),
      onRename: (id, name) => this.renameSheet(id, name),
      onMove: (id, to_index) => this.moveSheet(id, to_index),
      onCommand: (command, id) => tab_actions.command(command, id),
      onHide: (id) => this.setSheetVisibility(id, "hidden"),
      onUnhide: (id) => this.setSheetVisibility(id, "visible"),
      readOnly: this.read_only,
      icons: () => this.config?.icons,
    });
  }

  /**
   * Re-seed the tab bar's CSS custom properties from the (base) theme, then
   * end the viewport above the bar's height, which tabs.css derives from the
   * bar's text.
   */
  private sync_tab_bar_theme(): void {
    const bar = this.tab_bar;
    if (!bar) return;
    bar.style.setProperty("--sheetwrite-tab-bg", this.base_theme.bg);
    bar.style.setProperty("--sheetwrite-tab-fg", this.base_theme.headerFg);
    bar.style.setProperty("--sheetwrite-tab-border", this.base_theme.gridLine);
    bar.style.setProperty("--sheetwrite-tab-active-fg", this.base_theme.selectionBorder);
    this.tab_bar_height = bar.getBoundingClientRect().height;
    this.viewport_el.style.bottom = `${this.tab_bar_height}px`;
    this.panel_host.style.bottom = `${this.tab_bar_height}px`;
  }

  /**
   * Show the sheets in the tab bar. Tabs that show with the grid (several
   * sheets, or `tabs: true`) are part of its first frame: until their code
   * arrives, that frame is held back. A single sheet's tabs load at idle.
   */
  private render_tabs(): void {
    if (this.sheet_tabs) {
      this.sheet_tabs.update(this.store.getWorkbook().sheets, this.active_sheet);
      return;
    }
    if (!this.tab_bar) return;
    if (!tabsShowAtOnce(this.store.getWorkbook().sheets.length, this.config?.tabs)) return;
    if (!this.is_first_frame_drawn && !this.is_first_frame_held) {
      this.is_first_frame_held = true;
      this.host.classList.add(TABS_LOADING_CLASS);
      this.lifetime.add(() => this.host.classList.remove(TABS_LOADING_CLASS));
    }
    sheetTabsModule.load().then(
      () => this.mount_lazy_ui(),
      (error: unknown) => {
        this.release_first_frame();
        reportError(error);
      },
    );
  }

  /** Load `module` at once, then build the grid UI it holds. */
  private load_lazy_ui(module: LazyModule<unknown>): void {
    if (module.loaded) return;
    module.load().then(
      () => this.mount_lazy_ui(),
      (error: unknown) => reportError(error),
    );
  }

  /** Load every lazy grid UI module, then build what this grid lacks. */
  private preload_ui(): void {
    preloadGridUi().then(
      () => this.mount_lazy_ui(),
      (error: unknown) => reportError(error),
    );
    this.keep_document();
  }

  /**
   * Build the note popover, the object layer and the tabs that this grid
   * lacks and whose code has arrived (see lazy-ui.ts).
   */
  private mount_lazy_ui(): void {
    if (this.lifetime.closed) return;
    const notes = notePopoverModule.loaded;
    if (notes && !this.notes) {
      // Made on first use, perhaps after a theme switch: it seeds the grid's
      // widget theme, so it takes the grid's current one.
      this.notes = new notes.NotePopover({ ...this.note_options, theme: this.base_theme });
      this.schedule_render();
    }
    const objects = objectLayerModule.loaded;
    if (objects && !this.object_layer) {
      const layer = new objects.ObjectLayer(this.object_layer_options);
      this.object_layer = layer;
      layer.sync();
      if (this.pending_chart !== null) layer.select(this.pending_chart);
      if (this.pending_picture !== null) layer.selectPicture(this.pending_picture);
      this.pending_chart = null;
      this.pending_picture = null;
      this.schedule_render();
    }
    const freeze = freezeBarsModule.loaded;
    if (freeze && !this.freeze_bars) {
      this.freeze_bars = new freeze.FreezeBars({
        viewport: this.viewport_el,
        scroller: this.scroller,
        geometry: this.geometry,
        grid: this.host,
        theme: () => this.theme,
        canFreeze: () =>
          this.config?.freezeBars !== false &&
          !this.read_only &&
          !this.geometry.split() &&
          !isDashboard(this.sheet()),
        setFrozen: (rows, cols) => this.setFrozen(rows, cols),
      });
      this.lifetime.add(() => this.freeze_bars?.destroy());
      this.schedule_render();
    }
    const moves = moveGripsModule.loaded;
    if (moves && !this.move_grips) {
      this.move_grips = new moves.MoveGrips({
        viewport: this.viewport_el,
        scroller: this.scroller,
        geometry: this.geometry,
        theme: () => this.theme,
        lines: this.move_lines(),
        canDrag: () => this.can_drag_lines(),
      });
      this.lifetime.add(() => this.move_grips?.destroy());
      this.schedule_render();
    }
    const tabs = sheetTabsModule.loaded;
    if (tabs && this.tab_bar && !this.sheet_tabs) {
      this.mount_tabs(tabs.SheetTabs);
      this.sync_tab_bar_theme();
      this.render_tabs();
      this.release_first_frame();
    }
  }

  /** Match the object layer to the active sheet's objects; its code loads with the first one. */
  private sync_objects(): void {
    if (this.object_layer) this.object_layer.sync();
    else if (
      this.object_layer_options.charts().length > 0 ||
      this.object_layer_options.slicers().length > 0 ||
      this.object_layer_options.pictures().length > 0
    ) {
      this.load_lazy_ui(objectLayerModule);
    }
  }

  /** Run `use` on the note popover now, or once its code arrives. */
  private with_notes(use: (notes: NotePopover) => void): void {
    if (this.notes) {
      use(this.notes);
      return;
    }
    notePopoverModule.load().then(
      () => {
        this.mount_lazy_ui();
        if (this.notes) use(this.notes);
      },
      (error: unknown) => reportError(error),
    );
  }

  private first_col(): number {
    return this.geometry.firstColumn();
  }

  private last_col(): number {
    return this.geometry.lastColumn();
  }

  private col_left_of(col: number): number {
    return this.geometry.columnLeft(col);
  }

  private col_at_x(content_x: number): number {
    return this.geometry.columnAtX(content_x);
  }

  private next_visible_col(col: number, dir: 1 | -1): number {
    return this.geometry.nextVisibleColumn(col, dir);
  }

  /** The scrolling cells on screen, at zoom 1; see {@link VisibleCells}. */
  private visible_cells(): VisibleCells {
    const { geometry, zoom, scroller } = this;
    const rows = geometry.rowPanes();
    const columns = geometry.columnPanes();
    const view = this.measured_view();
    const covers = this.panel_width.covers;
    // A panel that opens now takes its width from the cells' right.
    const opening = this.panel_host.hidden && !covers ? this.panel_width.value : 0;
    // The cells' edges in the window, so the part past the window's edges, its
    // scrollbars left out, drops out. clientWidth and clientHeight round to
    // whole pixels, so the scroller's own box bounds them.
    const box = scroller.getBoundingClientRect();
    const client_left = box.left + scroller.clientLeft;
    const cells_y = box.top + scroller.clientTop + this.theme.headerHeight;
    const docked_right = Math.min(client_left + view.scrollerWidth, box.right) - opening;
    const cells_right = covers ? docked_right : docked_right - DOCKED_PANEL_GAP;
    const cells_bottom = Math.min(box.top + scroller.clientTop + view.scrollerHeight, box.bottom);
    const { clientWidth: window_width, clientHeight: window_height } =
      this.host.ownerDocument.documentElement;
    // The window's part of the cells in layout x, whichever screen side column A is on.
    const edges = { left: client_left, right: box.right };
    const at_left = geometry.viewportX(Math.max(0, client_left), edges);
    const at_right = geometry.viewportX(Math.min(cells_right, window_width), edges);
    const near = Math.min(at_left, at_right) - this.theme.rowHeaderWidth;
    const far = Math.max(at_left, at_right) - this.theme.rowHeaderWidth;
    const column_width = (col: number) =>
      this.sheet().columns[col]?.visible === false ? 0 : geometry.columnWidth(col) * zoom;
    // The scrolling (trailing) pane starts past frozen panes or a split's
    // leading pane; content there is the scroller's offset plus its shift.
    const content_left = view.scrollLeft + columns.shift - columns.start;
    const content_top = view.contentTop + rows.shift - rows.start;
    return {
      left: (content_left + Math.max(columns.start, near)) / zoom,
      top: (content_top + Math.max(rows.start, -cells_y)) / zoom,
      right: (content_left + far) / zoom,
      bottom: (content_top + Math.min(cells_bottom, window_height) - cells_y) / zoom,
      panelCovers: covers,
      columnLeft: (col) => geometry.columnLeft(col) / zoom,
      columnRight: (col) => (geometry.columnLeft(col) + column_width(col)) / zoom,
      columnAt: (x) => geometry.columnAtX(x * zoom),
      rowTop: (row) => geometry.rowOffset(row) / zoom,
      rowBottom: (row) => (geometry.rowOffset(row) + geometry.rowHeight(row)) / zoom,
      rowAt: (y) => geometry.rowAtOffset(y * zoom),
    };
  }

  /** View `row`, `col` in client coordinates, a merge's whole area for its cells. */
  private cell_client_rect(
    row: number,
    col: number,
  ): { left: number; top: number; right: number; bottom: number } {
    const viewport = this.viewport_el.getBoundingClientRect();
    const rect = this.screen_rect(
      row,
      col,
      this.geometry.toContent(this.scroller.scrollTop),
      this.scroll_left(),
    );
    const left = viewport.left + this.geometry.mirrorX(rect.x, rect.w, viewport.width);
    const top = viewport.top + rect.y;
    return { left, top, right: left + rect.w, bottom: top + rect.h };
  }

  /** The layout scroll of the scroller (see `GeometryLayoutController.scrollLeftOf`). */
  private scroll_left(): number {
    return this.geometry.scrollLeftOf(this.scroller);
  }

  /**
   * Show the active sheet in its direction: on a right-to-left sheet the
   * geometry mirrors the layout and the cell layers and the scroller follow
   * (grid.css), keeping where the sheet is scrolled to.
   */
  private sync_direction(): void {
    const right_to_left = this.sheet().rightToLeft === true;
    if (right_to_left === this.geometry.rightToLeft) return;

    const scroll_left = this.scroll_left();
    this.geometry.rightToLeft = right_to_left;
    this.viewport_el.classList.toggle("sheetwrite-rtl", right_to_left);
    this.geometry.setScrollLeft(this.scroller, scroll_left);
  }

  private screen_rect(
    row: number,
    col: number,
    content_top: number,
    scroll_left: number,
  ): {
    x: number;
    y: number;
    w: number;
    h: number;
  } {
    const merge = this.merges.at(row, col);
    return this.geometry.rangeRect(
      {
        sheet: this.active_sheet,
        start: { row: merge?.r0 ?? row, col: merge?.c0 ?? col },
        end: { row: merge?.r1 ?? row, col: merge?.c1 ?? col },
      },
      content_top,
      scroll_left,
    );
  }

  /** The content offsets of view `row`, `col`: a merge's whole area for its cells. */
  private cell_box(
    row: number,
    col: number,
  ): { top: number; bottom: number; left: number; right: number } {
    const merge = this.merges.at(row, col);
    const { geometry } = this;
    const top = geometry.rowOffset(merge?.r0 ?? row);
    const left = geometry.columnLeft(merge?.c0 ?? col);
    return {
      top,
      bottom: geometry.rowOffset((merge?.r1 ?? row) + 1),
      left,
      right: geometry.columnLeft((merge?.c1 ?? col) + 1),
    };
  }

  private content_x_at(viewport_x: number): number {
    return this.geometry.pointerContentX(viewport_x, this.scroll_left());
  }

  private content_y_at(viewport_y: number): number {
    return this.geometry.pointerContentY(viewport_y, this.scroller.scrollTop);
  }

  private column_header(col: number): string {
    if (this.presentation === "spreadsheet") return colToA1(col);
    const column = this.sheet().columns[col];
    return (
      column?.header ||
      (column?.key.startsWith("__pad_") ? colToA1(col) : column?.key) ||
      colToA1(col)
    );
  }

  private apply_layout(): void {
    const sheet = this.sheet();
    const columns = sheet.columns.map((column, c) => ({
      ...column,
      header: column.visible === false ? "" : this.column_header(c),
      // Paint geometry is zoomed to match the column index; base widths stay
      // untouched on the workbook.
      width: column.visible === false ? 0 : this.geometry.columnWidth(c) * this.zoom,
    }));
    const dom_renderer_columns = new Uint8Array(columns.length);
    for (let col = 0; col < columns.length; col++) {
      const renderer_name = columns[col]?.renderer;
      if (renderer_name && this.custom_renderers.get(renderer_name)?.dom) {
        dom_renderer_columns[col] = 1;
      }
    }
    this.merges.update(sheet.merges ?? [], {
      hidesLines:
        this.loadable?.hasView(this.active_sheet) === true ||
        this.geometry.columnIndices.length < sheet.columns.length,
      isSorted: (sheet.sortKeys?.length ?? 0) > 0,
    });
    const layout = {
      columns,
      rowHeight: this.theme.rowHeight,
      headerHeight: this.theme.headerHeight,
      totalRows: this.geometry.rowCount,
      zoom: this.zoom,
      merges: this.merges.all,

      domRendererColumns: dom_renderer_columns,
      headerLooks: storeEngine(this.store)?.headerLooks(sheet.id),
      rightToLeft: sheet.rightToLeft === true,
    };
    this.sync_direction();
    this.read_windows.setColumns(columns);
    this.renderer.setLayout(layout);
    this.dom_overlay.setLayout(layout);
    this.selection.setBounds(this.geometry.rowCount, this.first_col(), this.last_col());
    this.sync_sizer();
  }

  private sync_sizer(): void {
    // Browser zoom moves the layout clamp; a stale cap truncates tall documents.
    const device_pixel_ratio = globalThis.devicePixelRatio ?? 1;
    if (device_pixel_ratio !== this.last_device_pixel_ratio) {
      this.last_device_pixel_ratio = device_pixel_ratio;
      this.max_element_height = measureMaxElementHeight();
    }
    // The scroller's client area leaves out classic scrollbars; the room a
    // scroll into view needs past the last column and row depends on it.
    const size = this.geometry.layoutSize(
      this.viewport_h(),
      this.scroller.clientWidth,
      this.scroller.clientHeight,
    );
    this.sizer.style.width = `${size.width}px`;
    this.sizer.style.height = `${size.height}px`;
    // A new size can add or drop a classic scrollbar, which resizes the scroller.
    this.read_windows.noteViewportMoved();
  }

  /** The zoomed theme, its gutter fitting the digit count and the row selection column. */
  private with_adaptive_gutter(row_count: number): Theme {
    const theme = zoomed_theme(this.content_theme, this.zoom);
    // Whole pixels, as `zoomed_theme` keeps the gutter.
    const row_header_width = Math.round(
      adaptiveRowHeaderWidth(theme, row_count) +
        rowCheckWidth(this.row_selection_option, this.zoom),
    );
    return row_header_width === theme.rowHeaderWidth
      ? theme
      : { ...theme, rowHeaderWidth: row_header_width };
  }

  private rebuild_index(): void {
    this.geometry.rebuildRows(
      this.loadable?.viewRowCount(this.active_sheet) ?? this.sheet().rowCount,
    );
    this.datasource_controller.resize(this.sheet().rowCount);
    // Row-count changes can grow the row-number gutter (e.g. crossing 1M rows).
    const adjusted = this.with_adaptive_gutter(this.sheet().rowCount);
    if (adjusted.rowHeaderWidth !== this.theme.rowHeaderWidth) {
      this.theme = adjusted;
      this.renderer.setTheme(this.theme);
      this.dom_overlay.setTheme(this.theme);
    }
    this.sync_sizer();
  }

  /** Give the row index the committed heights of a change that only resized rows. */
  private resize_rows(patches: readonly DocumentOp[]): void {
    const rows: number[] = [];
    for (const patch of patches) {
      if (patch.op === "setRowMeta" && patch.sheet === this.active_sheet) rows.push(patch.row);
    }
    this.geometry.updateRowHeights(rows);
    this.sync_sizer();
  }

  private rebuild_column_index(): void {
    this.geometry.rebuildColumns();
    this.read_windows.invalidateColumns();
    this.aria_mirror?.setColumnCount(this.geometry.columnIndices.length);
  }

  /**
   * The window transform that draws the active sheet's table and PivotTable
   * styles under the cells' own. A pivot's output and row depths follow its
   * data, so each window reads them again; tables come from the sheet.
   */
  private region_styles_window(): PaintedWindowTransform | null {
    const sheet = this.sheet();
    const theme = this.theme;
    const table_region = sheet.tables?.length ? this.loaded_table_region() : null;
    const tables =
      table_region === null
        ? []
        : (sheet.tables ?? []).flatMap((table) => table_region(table, theme) ?? []);
    const to_data_row = (row: number) => this.to_data_row(row);
    if (!sheet.pivots?.length) return regionStylesTransform(tables, to_data_row);

    return (view) => {
      const engine = storeEngine(this.store);
      if (engine === null || view.rows.end <= view.rows.start) {
        return regionStylesTransform(tables, to_data_row)?.(view) ?? view;
      }

      // A sorted or filtered view shows data rows out of order; read the span they cover.
      let start = Number.POSITIVE_INFINITY;
      let end = 0;
      for (let row = view.rows.start; row < view.rows.end; row++) {
        const data_row = this.to_data_row(row);
        start = Math.min(start, data_row);
        end = Math.max(end, data_row + 1);
      }
      const pivots = engine
        .pivotStyleLayouts(sheet.id, { start, end })
        .map((layout) => pivotRegion(sheet.id, layout, theme));
      return regionStylesTransform([...tables, ...pivots], to_data_row)?.(view) ?? view;
    };
  }

  /** `tableRegion`, or null while it loads; the frame after it loads draws the tables. */
  private loaded_table_region(): typeof this.table_region {
    if (this.table_region === null && !this.table_styles_requested) {
      this.table_styles_requested = true;
      void import("./table-styles.js").then(({ tableRegion: table_region }) => {
        if (this.lifetime.closed) return;
        this.table_region = table_region;
        this.read_windows.invalidateData();
        this.schedule_render();
      });
    }
    return this.table_region;
  }

  private to_data_row(view_row: number): number {
    return this.geometry.toDataRow(view_row);
  }

  private to_view_row(data_row: number): number | null {
    return this.geometry.toViewRow(data_row);
  }

  /**
   * The data rows that view rows `first` to `last` span, with the rows hidden
   * by hand (Hide Rows or a collapsed group) between them, as Excel's copy and
   * fill take them. Null when a sort orders the view or a filter hides a row
   * between them: then only the rows the view shows count, as in Excel.
   */
  private row_span(first: number, last: number): { first: number; last: number } | null {
    const sheet = this.sheet();
    if ((sheet.sortKeys?.length ?? 0) > 0) return null;
    const start = this.to_data_row(first);
    const end = this.to_data_row(last);
    const gaps = end - start - (last - first);
    if (gaps === 0) return { first: start, last: end };
    const hidden = new Set<number>();
    for (const row of sheet.hiddenRows ?? []) {
      if (row > start && row < end) hidden.add(row);
    }
    for (const group of sheet.rowGroups ?? []) {
      if (!group.collapsed) continue;
      for (let row = Math.max(group.start, start + 1); row <= Math.min(group.end, end - 1); row++) {
        hidden.add(row);
      }
    }
    return hidden.size === gaps ? { first: start, last: end } : null;
  }

  /**
   * Select the cells that `patches` change and scroll to them, as Excel's
   * undo and redo do. When they change no cell of the active sheet, the
   * sheet of the first changed cell becomes active first, so the change is
   * never out of sight. Row, column and object edits leave the selection
   * alone.
   */
  private select_changed_cells(patches: readonly DocumentOp[]): void {
    let target: SheetId | null = null;
    for (const patch of patches) {
      const sheet = changed_cells(patch)?.sheet;
      if (sheet === this.active_sheet) {
        target = sheet;
        break;
      }
      target ??= sheet ?? null;
    }
    if (target === null) return;
    // A hidden sheet cannot become active, so its change stays out of view.
    if (target !== this.active_sheet) this.setActiveSheet(target);
    if (target !== this.active_sheet) return;

    let top = Number.POSITIVE_INFINITY;
    let left = Number.POSITIVE_INFINITY;
    let bottom = -1;
    let right = -1;
    for (const patch of patches) {
      const range = changed_cells(patch);
      if (range?.sheet !== target) continue;
      const first = this.to_view_row(range.start.row);
      const last = this.to_view_row(range.end.row);
      if (first === null || last === null) continue;
      top = Math.min(top, first, last);
      bottom = Math.max(bottom, first, last);
      left = Math.min(left, range.start.col, range.end.col);
      right = Math.max(right, range.start.col, range.end.col);
    }
    if (bottom < 0) return;

    const sheet = this.active_sheet;
    const start = { row: top, col: left };
    this.selection.set(
      top === bottom && left === right
        ? { kind: "cell", addr: { sheet, ...start } }
        : { kind: "range", range: { sheet, start, end: { row: bottom, col: right } } },
    );
    this.scrollToCell({ sheet, ...start });
  }

  /**
   * After an undo or redo, tint the cells it changed on the active sheet for
   * a moment and report the step with `history-step`, so the user sees what
   * changed and what the step was, even over many cells.
   */
  private show_history_step(
    patches: readonly DocumentOp[],
    { direction, name, shortened, spared }: ReportedStep,
  ): void {
    const sheet = this.active_sheet;
    const flash: Range[] = [];
    let top = Number.POSITIVE_INFINITY;
    let left = Number.POSITIVE_INFINITY;
    let bottom = -1;
    let right = -1;
    for (const patch of patches) {
      const range = changed_cells(patch);
      if (range?.sheet !== sheet) continue;
      if (flash.length < FLASH_RANGES) flash.push(range);
      top = Math.min(top, range.start.row, range.end.row);
      bottom = Math.max(bottom, range.start.row, range.end.row);
      left = Math.min(left, range.start.col, range.end.col);
      right = Math.max(right, range.start.col, range.end.col);
    }

    window.clearTimeout(this.flash_timer);
    this.overlay_painter.setFlash(flash);
    if (flash.length > 0) {
      this.flash_timer = window.setTimeout(() => this.overlay_painter.setFlash([]), FLASH_MS);
    }

    const range =
      bottom < 0
        ? null
        : { sheet, start: { row: top, col: left }, end: { row: bottom, col: right } };
    for (const fn of this.listeners["history-step"]) {
      fn({ direction, step: name, range, shortened, spared });
    }
  }

  /**
   * What a screen reader hears after the cell at view `row`, `col`: its note,
   * and the input message of its validation rule, which Excel shows beside it.
   * The mirror asks for each cell it shows whenever its window moves, so a
   * sheet without notes or rules answers at once, and a cell without both
   * builds no list.
   */
  private cell_description(row: number, col: number): string | null {
    if (
      !this.sheet_by_id(this.active_sheet)?.notes?.length &&
      !this.sheet().validationRules?.length
    ) {
      return null;
    }
    const note = this.getNote({ sheet: this.active_sheet, row: this.to_data_row(row), col });
    const rule = this.validation_rule_at(row, col);
    const input =
      rule && hasInputMessage(rule)
        ? [rule.inputTitle, rule.inputMessage].filter(Boolean).join(": ")
        : "";
    if (!note) return input || null;
    return input ? `Note: ${note}. ${input}` : `Note: ${note}`;
  }

  /**
   * The status notice after a paste that kept the target's validation rules
   * (`paste.keepValidation`): the cells whose values it refused, and those it
   * pasted against a `warn` rule, with a button that selects them.
   */
  private validation_refused_notice(
    refused: readonly CellAddress[],
    warned: readonly CellAddress[],
  ): void {
    const SHOWN = 3;
    const named = (cells: readonly CellAddress[], what: string): string => {
      const names = cells.slice(0, SHOWN).map((cell) => cellA1(cell.row, cell.col));
      const more = cells.length > SHOWN ? ` and ${cells.length - SHOWN} more` : "";
      return `${cells.length} ${cells.length === 1 ? "cell" : "cells"} ${what}: ${names.join(", ")}${more}.`;
    };
    const parts = [
      ...(refused.length > 0 ? [named(refused, "refused")] : []),
      ...(warned.length > 0 ? [named(warned, "outside the rules")] : []),
    ];
    const cells = [...refused, ...warned];
    const ranges = cells.map(({ sheet, row, col }) => ({
      sheet,
      start: { row, col },
      end: { row, col },
    }));
    this.action_feedback.show(parts.join(" "), "warning", {
      label: "Select them",
      run: () => this.setSelection({ kind: "multi", ranges }),
    });
  }

  /** The validation rule over the cell at view `row`, `col`, if any; a merge answers for its anchor. */
  private validation_rule_at(row: number, col: number): DataValidationRule | undefined {
    const rules = this.sheet().validationRules;
    if (!rules?.length) return undefined;
    const cell = this.merges.anchorCell(row, col);
    const addr = { sheet: this.active_sheet, row: cell.dataRow, col: cell.col };
    return rules.find((rule) => rangeContains(rule.range, addr));
  }

  /**
   * The selected rectangles when they hold more than one cell: Excel's Find
   * and Replace search only those. One cell, or one merged cell, gives null.
   */
  private find_scope(): SelRect[] | null {
    const rects: SelRect[] = [];
    this.selection.forEachRect((rect) => rects.push({ ...rect }));
    const [first] = rects;
    if (first === undefined) return null;
    if (rects.length > 1) return rects;

    const cell = this.merges.at(first.r0, first.c0) ?? {
      ...first,
      r1: first.r0,
      c1: first.c0,
    };
    const is_one_cell =
      cell.r0 === first.r0 && cell.c0 === first.c0 && cell.r1 === first.r1 && cell.c1 === first.c1;
    return is_one_cell ? null : rects;
  }

  private schedule_render(): void {
    this.read_windows.schedule();
  }

  private render(): void {
    this.read_windows.renderNow();
  }

  private reposition_editor(content_top: number, scroll_left: number): void {
    this.interactions.reposition(content_top, scroll_left);
    if (this.notes) this.notes.reposition();
    // A sheet with notes shows their cards on hover, and some stay shown.
    else if (this.sheet().notes?.length) this.load_lazy_ui(notePopoverModule);
    this.object_layer?.place(content_top, scroll_left);
    this.sync_split_bars();
    this.freeze_bars?.sync();
    this.move_grips?.place(content_top, scroll_left);
  }

  /**
   * Whether the selected rows or columns can be dragged. A protected range
   * refuses a move anywhere on its sheet unless the host's resolver allows it.
   */
  private can_drag_lines(): boolean {
    const sheet = this.sheet();
    return (
      !this.read_only &&
      !this.interactions.isEditing &&
      !this.geometry.split() &&
      !isDashboard(sheet) &&
      (this.has_protection_resolver || !sheet.protectedRanges?.length)
    );
  }

  /** A view cell, resolved to its merge anchor, with the data address its note lives at. */
  private note_cell(row: number, col: number): NoteCell {
    const anchor = this.merges.anchorCell(row, col);
    return {
      row: anchor.row,
      col: anchor.col,
      address: { sheet: this.active_sheet, row: anchor.dataRow, col: anchor.col },
    };
  }

  /**
   * The active sheet's notes shown with Show/Hide Note, or with `all` every
   * note, on rows and columns that show, at their view cells.
   */
  private shown_notes(all: boolean): NotedCell[] {
    const sheet = this.sheet();
    const noted: NotedCell[] = [];
    for (const note of sheet.notes ?? []) {
      if (!all && note.visible !== true) continue;
      const row = this.to_view_row(note.addr.row);
      if (row === null || sheet.columns[note.addr.col]?.visible === false) continue;
      noted.push({ cell: this.note_cell(row, note.addr.col), text: note.text });
    }
    return noted;
  }

  /**
   * Previous Note and Next Note: select the note before or after the active
   * cell, in the workbook's sheet order and each sheet's reading order (by
   * rows, as Find searches), wrapping at the ends; hidden sheets are skipped.
   * As in Excel, its editor opens; a read-only grid shows the note instead.
   */
  private step_note(direction: 1 | -1): void {
    const sheets = this.store.getWorkbook().sheets;
    const here = this.getActiveSheetCell();
    const current = {
      sheet_index: sheets.findIndex((sheet) => sheet.id === this.active_sheet),
      row: here?.row ?? -1,
      col: here?.col ?? -1,
    };
    const compare = (a: typeof current, b: typeof current): number =>
      a.sheet_index - b.sheet_index || a.row - b.row || a.col - b.col;

    const notes = sheets
      .flatMap((sheet, sheet_index) =>
        (sheet.visibility ?? "visible") === "visible"
          ? (sheet.notes ?? []).map(({ addr }) => ({ sheet_index, ...addr }))
          : [],
      )
      .sort(compare);
    // The sorted notes after the active cell, and from it on; an index of -1
    // (none) falls through to the wrap.
    const after = notes.findIndex((note) => compare(note, current) > 0);
    const from = notes.findIndex((note) => compare(note, current) >= 0);
    const target =
      direction === 1
        ? (notes[after] ?? notes[0])
        : (notes[(from === -1 ? notes.length : from) - 1] ?? notes.at(-1));
    if (!target) return;

    const address = { sheet: target.sheet, row: target.row, col: target.col };
    if (!this.goToCell(address)) return;
    const row = this.merges.viewRowOf(address);
    if (row === null) return;

    const cell = this.note_cell(row, address.col);
    this.with_notes((notes) => {
      if (this.read_only) notes.showCard(cell);
      else notes.edit(cell);
    });
  }

  beginEdit(row: number, col: number, initial?: string, selectAll = false): void {
    this.interactions.beginEdit(row, col, initial, selectAll);
  }

  /**
   * Delete and Clear Contents: the selected cells' values and formulas go,
   * and their formats stay, as Excel's Delete does. In a merge, its first
   * cell is cleared.
   */
  private clear_selection(): void {
    // Delete on a hidden active cell clears it, as in Excel.
    const hidden = this.hidden_active;
    if (hidden) {
      if (this.read_only) return;
      const cell = { row: hidden.row, col: hidden.col };
      this.document.commit(
        [
          {
            op: "clearRange",
            range: { sheet: hidden.sheet, start: cell, end: cell },
            style: false,
          },
        ],
        "clear",
      );
      return;
    }
    if (this.read_only || this.selection.isEmpty) return;

    const sheet = this.sheet();
    const patches: DocumentOp[] = [];
    const rects: SelRect[] = [];
    this.selection.forEachRect((rect) => rects.push(rect));
    const merge_index = prepareMergeIndex(this.merges.all);
    const intersects_merge = rects.some(
      (rect) =>
        intersectingMerges(merge_index, rect.r0, rect.r1 + 1, [rect.c0, rect.c1]).length > 0,
    );
    if (!intersects_merge) {
      for (const rect of rects) {
        let run_start = this.to_data_row(rect.r0);
        let previous = run_start;
        for (let view_row = rect.r0 + 1; view_row <= rect.r1 + 1; view_row++) {
          const data_row = view_row <= rect.r1 ? this.to_data_row(view_row) : -1;
          if (view_row <= rect.r1 && Math.abs(data_row - previous) === 1) {
            previous = data_row;
            continue;
          }

          patches.push({
            op: "clearRange",
            range: {
              sheet: this.active_sheet,
              start: { row: run_start, col: rect.c0 },
              end: { row: previous, col: rect.c1 },
            },
            style: false,
          });

          run_start = data_row;
          previous = data_row;
        }
      }
    } else {
      const seen = new Set<number>();
      for (const rect of rects) {
        for (let r = rect.r0; r <= rect.r1; r++) {
          for (let c = rect.c0; c <= rect.c1; c++) {
            const cell = this.merges.anchorCell(r, c);
            const key = cell.row * sheet.columns.length + cell.col;
            if (seen.has(key)) continue;
            seen.add(key);
            const addr = { row: cell.dataRow, col: cell.col };
            patches.push({
              op: "clearRange",
              range: { sheet: this.active_sheet, start: addr, end: addr },
              style: false,
            });
          }
        }
      }
    }

    this.document.commit(patches, "clear");
  }

  private emit_selection(): void {
    this.aria_mirror.bumpVersion();
    const selection = this.getSelection();

    // One thing is selected at a time: a new cell selection, by any route,
    // deselects the chart. Undo re-emits an unchanged selection and must keep it.
    const selection_key = JSON.stringify(selection);
    if (selection_key !== this.last_selection_key) {
      this.last_selection_key = selection_key;
      this.object_layer?.select(null);
      this.pending_chart = null;
      this.pending_picture = null;
    }

    const focus = this.selection.focusCell;
    // A selected cell ends a hidden active cell.
    if (focus) this.hidden_active = null;
    const sheet_focus = focus
      ? { sheet: this.active_sheet, row: this.to_data_row(focus.row), col: focus.col }
      : this.hidden_active && { ...this.hidden_active };
    for (const listener of this.listeners.selection)
      listener({ selection, sheetFocus: sheet_focus });
    this.emit_command_state_change();
  }

  search(query: string, opts: SearchOptions = {}): SearchResult {
    return this.search_controller.search(query, opts);
  }

  findNext(): SearchResult {
    return this.search_controller.findNext();
  }

  findPrev(): SearchResult {
    return this.search_controller.findPrev();
  }

  selectMatch(index: number): SearchResult {
    return this.search_controller.selectMatch(index);
  }

  clearSearch(): void {
    this.search_controller.clearSearch();
  }

  replaceCurrent(replacement: string): SearchResult {
    return this.search_controller.replaceCurrent(replacement);
  }

  replaceAll(replacement: string): ReplaceResult {
    return this.search_controller.replaceAll(replacement);
  }

  previewReplaceAll(replacement: string, limit?: number): ReplacePreview {
    return this.search_controller.previewReplaceAll(replacement, limit);
  }

  getShortcutLabel(action: KeyboardAction): string {
    return this.keymap.label(action);
  }

  /** The panel's code is a chunk of its own, loaded on first use. */
  openKeyboardSettings(): void {
    if (!this.config?.keyboardSettings || this.lifetime.closed) return;
    const opener = this.host.ownerDocument.activeElement;
    this.load_command(
      this.with_dialogs(import("./keyboard-settings.js")),
      ([{ openKeyboardSettings: open_keyboard_settings }, dialogs]) => {
        if (this.lifetime.closed) return;
        open_keyboard_settings({
          grid: this,
          dialogs,
          opener,
          config: () => this.config,
          changed: (bindings) => {
            for (const fn of this.listeners["key-bindings-change"]) fn({ bindings });
          },
        });
      },
    );
  }

  highlightCells(ranges: readonly HighlightRange[] | null, color?: string): void {
    this.overlay_painter.highlightCells(ranges, color);
  }

  setPresenceOverlays(overlays: readonly PresenceOverlay[] | null): void {
    this.overlay_painter.setPresenceOverlays(overlays);
  }

  styleRange(range: Range, style: Style | null): void {
    if (this.read_only) return;

    this.document.commit(
      [
        {
          op: "setRangeStyle",
          range: {
            sheet: range.sheet,
            start: {
              row: Math.min(range.start.row, range.end.row),
              col: Math.min(range.start.col, range.end.col),
            },
            end: {
              row: Math.max(range.start.row, range.end.row),
              col: Math.max(range.start.col, range.end.col),
            },
          },
          style,
        },
      ],
      "style",
    );
  }

  dataEdge(row: number, col: number, dRow: number, dCol: number): number | null {
    // View-aware in the store: with an active sort/filter view, `row` is a
    // view position and vertical moves return view positions.
    if (!this.loadable) return null;
    return this.loadable.dataEdge(this.active_sheet, row, col, dRow, dCol);
  }

  /** The one detached 2D context that auto-fit measures text with; `trimMemory` drops it. */
  private measurement_context(): CanvasRenderingContext2D | null {
    this.measure_context ??= h("canvas").getContext("2d");
    return this.measure_context;
  }

  private require_auto_fit_range_loaded(range: Range): void {
    if (!this.loadable || this.loadable.isRangeFullyLoaded(range)) return;
    const capability = this.loadable.queryCapability(range.sheet);
    if (capability.status === "incomplete") throw new IncompleteDataError(range.sheet, capability);
  }

  private note_auto_fit_window(rows: number, columns: number): void {
    const cells = rows * columns;
    this.auto_fit_stats.windowRequests += 1;
    this.auto_fit_stats.maxWindowCells = Math.max(this.auto_fit_stats.maxWindowCells, cells);
  }

  /** A new auto-fit job closes the running one; a job closed before it completes counts as cancelled. */
  private start_auto_fit(): AutoFitJob {
    const job: AutoFitJob = { scope: this.auto_fits.next(), completed: false };
    job.scope.add(() => {
      if (!job.completed) this.auto_fit_stats.cancelledJobs += 1;
    });
    return job;
  }

  private complete_auto_fit(job: AutoFitJob): void {
    job.completed = true;
    job.scope.close();
  }

  /** Run `step` in the next frame, unless the job closes first. */
  private schedule_auto_fit_chunk(job: AutoFitJob, step: () => void): void {
    this.auto_fit_stats.scheduledChunks += 1;

    // Some hosts run the callback synchronously; then no frame is left to cancel.
    let ran = false;
    let remove_cancel: (() => void) | undefined;
    const cancel = scheduleFrame(() => {
      ran = true;
      remove_cancel?.();
      step();
    });
    if (!ran) remove_cancel = job.scope.add(cancel);
  }

  private cancel_auto_fit(): void {
    this.auto_fits.close();
  }

  private measure_auto_fit_row_window(
    context: CanvasRenderingContext2D,
    sheet: Sheet,
    view: VisibleWindowView,
    columns: readonly number[],
    band_start: number,
    required_heights: Float64Array,
    merge_widths: ReadonlyMap<number, number>,
  ): void {
    const fallback_font_size =
      Number.parseFloat(/(\d+(?:\.\d+)?)px/.exec(this.content_theme.font)?.[1] ?? "") || 12;
    for (let row = view.rows.start; row < view.rows.end; row++) {
      const required_index = row - band_start;
      let required = required_heights[required_index] ?? this.base_theme.rowHeight;
      for (let column_index = 0; column_index < columns.length; column_index++) {
        const col = columns[column_index]!;
        const cell = auto_fit_cell(sheet, view, row, column_index, col);
        if (!cell) continue;
        const { value, style } = cell;
        const text = cellScalarToText(value);
        const rotation = style.textRotation;
        if (!rotation && !cellWrapsText(style) && !text.includes("\n")) continue;
        const width =
          merge_widths.get(row * sheet.columns.length + col) ?? sheet.columns[col]!.width;
        const font_size = style.fontSize ?? fallback_font_size;
        context.font = fontFor(this.content_theme, style);
        const text_height = rotation
          ? turnedTextSize(context, text, rotation, font_size).height
          : layoutTextLines(context, text, Math.max(0, width - CELL_TEXT_HORIZONTAL_PADDING))
              .length *
            font_size *
            1.2;
        required = Math.max(required, Math.ceil(text_height + 8));
      }
      required_heights[required_index] = required;
    }
  }

  private measure_auto_fit_column_window(
    context: CanvasRenderingContext2D,
    sheet: Sheet,
    view: VisibleWindowView,
    columns: readonly number[],
    target_offset: number,
    widths: Float64Array,
  ): void {
    const fallback_font_size =
      Number.parseFloat(/(\d+(?:\.\d+)?)px/.exec(this.content_theme.font)?.[1] ?? "") || 12;
    for (let row = view.rows.start; row < view.rows.end; row++) {
      for (let column_index = 0; column_index < columns.length; column_index++) {
        const col = columns[column_index]!;
        const cell = auto_fit_cell(sheet, view, row, column_index, col);
        if (!cell) continue;
        const { value, style, column } = cell;
        context.font = fontFor(this.content_theme, style);
        let width = widths[target_offset + column_index]!;
        const text = cellDisplayText(value, style.numberFormat, column.numberLocale);
        if (style.textRotation) {
          const font_size = style.fontSize ?? fallback_font_size;
          const turned = turnedTextSize(context, text, style.textRotation, font_size);
          width = Math.max(width, turned.width + CELL_TEXT_HORIZONTAL_PADDING);
        } else {
          for (const line of text.split("\n")) {
            width = Math.max(width, context.measureText(line).width + CELL_TEXT_HORIZONTAL_PADDING);
          }
        }
        widths[target_offset + column_index] = width;
      }
    }
  }

  /**
   * Fit the columns of `range` to its own cells, as Excel autofits a pivot's
   * columns to the pivot: one bulk read of the range, measured by
   * `fitted_widths`, and one commit that joins the undo step `join` if it still may.
   */
  private fit_columns_to(range: Range, join: StepNumber | null, fitted_widths: FitWidths): void {
    if (this.read_only || range.sheet !== this.active_sheet) return;
    const context = this.measurement_context();
    if (!context) return;
    const sheet = this.sheet();
    const targets: number[] = [];
    for (let col = range.start.col; col <= Math.min(range.end.col, sheet.columns.length - 1); col++)
      targets.push(col);
    const rows = { start: range.start.row, end: Math.min(range.end.row + 1, sheet.rowCount) };
    if (targets.length === 0 || rows.end <= rows.start) return;

    const view = this.store.getVisibleWindow(range.sheet, rows, targets);
    const widths = fitted_widths(
      view,
      targets.map((col) => sheet.columns[col]!),
      {
        context,
        fontOf: (style) => fontFor(this.base_theme, style),
        padding: CELL_TEXT_HORIZONTAL_PADDING,
        cache: this.fit_text_widths,
      },
    );
    const patches: DocumentOp[] = [];
    for (let index = 0; index < targets.length; index++) {
      const col = targets[index]!;
      const width = Math.max(1, Math.ceil(widths[index]!));
      if (sheet.columns[col]!.width !== width) {
        patches.push({ op: "setColumn", sheet: range.sheet, col, patch: { width } });
      }
    }
    if (patches.length === 0) return;
    this.document.commit(patches, "structure", undefined, join);
  }

  autoFitRows(range?: Range): void {
    if (this.read_only || (range && range.sheet !== this.active_sheet)) return;
    this.cancel_auto_fit();
    const sheet_id = this.active_sheet;
    const sheet = this.sheet();
    const r0 = Math.max(0, Math.min(range?.start.row ?? 0, range?.end.row ?? sheet.rowCount - 1));
    const r1 = Math.min(
      sheet.rowCount - 1,
      Math.max(range?.start.row ?? 0, range?.end.row ?? sheet.rowCount - 1),
    );
    const c0 = Math.max(
      0,
      Math.min(range?.start.col ?? 0, range?.end.col ?? sheet.columns.length - 1),
    );
    const c1 = Math.min(
      sheet.columns.length - 1,
      Math.max(range?.start.col ?? 0, range?.end.col ?? sheet.columns.length - 1),
    );
    if (r1 < r0 || c1 < c0) return;
    const measured_range: Range = {
      sheet: sheet_id,
      start: { row: r0, col: c0 },
      end: { row: r1, col: c1 },
    };

    this.require_auto_fit_range_loaded(measured_range);
    const context = this.measurement_context();
    if (!context) return;

    const merge_widths = new Map<number, number>();
    // Measurement walks view rows, so key each merge by the view row it shows on.
    for (const merge of sheet.merges ?? []) {
      const view_row = this.to_view_row(merge.r0);
      if (view_row === null) continue;
      let width = 0;
      for (let col = merge.c0; col <= merge.c1; col++) width += sheet.columns[col]?.width ?? 0;
      merge_widths.set(view_row * sheet.columns.length + merge.c0, width);
    }

    const row_count = r1 - r0 + 1;
    const column_count = c1 - c0 + 1;
    const patches: DocumentOp[] = [];
    const append_row_patches = (band_start: number, required: Float64Array): void => {
      for (let offset = 0; offset < required.length; offset++) {
        const view_row = band_start + offset;
        const data_row = this.to_data_row(view_row);
        const height = required[offset]!;
        if ((sheet.rowHeights?.get(data_row) ?? this.base_theme.rowHeight) === height) continue;
        patches.push({
          op: "setRowMeta",
          sheet: sheet_id,
          row: data_row,
          meta: { height },
        });
      }
    };

    if (row_count * column_count <= AUTO_FIT_CHUNK_CELLS) {
      const columns = Array.from({ length: column_count }, (_, index) => c0 + index);
      const view = this.store.getVisibleWindow(sheet_id, { start: r0, end: r1 + 1 }, columns);
      this.note_auto_fit_window(row_count, column_count);
      const required = new Float64Array(row_count);
      required.fill(this.base_theme.rowHeight);
      this.measure_auto_fit_row_window(context, sheet, view, columns, r0, required, merge_widths);
      append_row_patches(r0, required);
      this.auto_fit_stats.completedJobs += 1;
      this.auto_fit_stats.committedPatches += patches.length;
      this.document.commit(patches, "structure");
      return;
    }

    const columns_per_window = Math.min(column_count, AUTO_FIT_CHUNK_CELLS);
    const rows_per_band = Math.max(1, Math.floor(AUTO_FIT_CHUNK_CELLS / columns_per_window));
    let band_start = r0;
    let band_end = Math.min(r1 + 1, band_start + rows_per_band);
    let column_start = c0;
    let required = new Float64Array(band_end - band_start);
    required.fill(this.base_theme.rowHeight);
    const job = this.start_auto_fit();

    const step = (): void => {
      if (job.scope.closed || this.active_sheet !== sheet_id) return;
      const count = Math.min(columns_per_window, c1 - column_start + 1);
      const columns = Array.from({ length: count }, (_, index) => column_start + index);
      const view = this.store.getVisibleWindow(
        sheet_id,
        { start: band_start, end: band_end },
        columns,
      );
      this.note_auto_fit_window(band_end - band_start, columns.length);
      this.measure_auto_fit_row_window(
        context,
        sheet,
        view,
        columns,
        band_start,
        required,
        merge_widths,
      );
      column_start += count;
      if (column_start > c1) {
        append_row_patches(band_start, required);
        band_start = band_end;
        if (band_start > r1) {
          this.complete_auto_fit(job);
          this.auto_fit_stats.completedJobs += 1;
          this.auto_fit_stats.committedPatches += patches.length;
          this.document.commit(patches, "structure");
          return;
        }

        band_end = Math.min(r1 + 1, band_start + rows_per_band);
        column_start = c0;
        required = new Float64Array(band_end - band_start);
        required.fill(this.base_theme.rowHeight);
      }

      this.schedule_auto_fit_chunk(job, step);
    };

    this.schedule_auto_fit_chunk(job, step);
  }

  autoFitColumns(cols?: readonly number[]): void {
    if (this.read_only) return;
    this.cancel_auto_fit();
    const sheet_id = this.active_sheet;
    const sheet = this.sheet();
    const targets = cols
      ? [...new Set(cols)].filter((col) => col >= 0 && col < sheet.columns.length)
      : sheet.columns.map((_, col) => col);
    if (targets.length === 0) return;
    for (const col of targets) {
      this.require_auto_fit_range_loaded({
        sheet: sheet_id,
        start: { row: 0, col },
        end: { row: Math.max(0, sheet.rowCount - 1), col },
      });
    }

    const context = this.measurement_context();
    if (!context) return;
    const widths = new Float64Array(targets.length);
    const header_looks = storeEngine(this.store)?.headerLooks(sheet_id);
    for (let index = 0; index < targets.length; index++) {
      const column = sheet.columns[targets[index]!]!;
      const look = header_looks?.[targets[index]!] ?? { bold: true };
      context.font = fontFor(this.content_theme, look);

      widths[index] = context.measureText(column.header).width + CELL_TEXT_HORIZONTAL_PADDING;
    }

    const patches: DocumentOp[] = [];
    const commit_widths = (): void => {
      for (let index = 0; index < targets.length; index++) {
        const col = targets[index]!;
        const width = Math.max(1, Math.ceil(widths[index]!));
        if (sheet.columns[col]!.width === width) continue;
        patches.push({ op: "setColumn", sheet: sheet_id, col, patch: { width } });
      }

      this.auto_fit_stats.completedJobs += 1;
      this.auto_fit_stats.committedPatches += patches.length;
      this.document.commit(patches, "structure");
    };

    const total_cells = sheet.rowCount * targets.length;
    if (total_cells <= AUTO_FIT_CHUNK_CELLS) {
      const view = this.store.getVisibleWindow(
        sheet_id,
        { start: 0, end: sheet.rowCount },
        targets,
      );
      this.note_auto_fit_window(sheet.rowCount, targets.length);
      this.measure_auto_fit_column_window(context, sheet, view, targets, 0, widths);
      commit_widths();
      return;
    }

    const columns_per_window = Math.min(targets.length, AUTO_FIT_CHUNK_CELLS);
    const rows_per_window = Math.max(1, Math.floor(AUTO_FIT_CHUNK_CELLS / columns_per_window));
    let target_offset = 0;
    let columns = targets.slice(target_offset, target_offset + columns_per_window);
    let row_start = 0;
    const job = this.start_auto_fit();

    const step = (): void => {
      if (job.scope.closed || this.active_sheet !== sheet_id) return;
      const row_end = Math.min(sheet.rowCount, row_start + rows_per_window);
      const view = this.store.getVisibleWindow(
        sheet_id,
        { start: row_start, end: row_end },
        columns,
      );
      this.note_auto_fit_window(row_end - row_start, columns.length);
      this.measure_auto_fit_column_window(context, sheet, view, columns, target_offset, widths);
      row_start = row_end;
      if (row_start >= sheet.rowCount) {
        target_offset += columns.length;
        if (target_offset >= targets.length) {
          this.complete_auto_fit(job);
          commit_widths();
          return;
        }

        columns = targets.slice(target_offset, target_offset + columns_per_window);
        row_start = 0;
      }

      this.schedule_auto_fit_chunk(job, step);
    };

    this.schedule_auto_fit_chunk(job, step);
  }

  setRowHeight(row: number, height: number): void {
    this.document.commit(
      [
        {
          op: "setRowMeta",
          sheet: this.active_sheet,
          row: this.to_data_row(row),
          meta: { height: Math.max(1, height) },
        },
      ],
      "structure",
    );
  }

  setColumnWidth(col: number, width: number): void {
    this.document.commit(
      [{ op: "setColumn", sheet: this.active_sheet, col, patch: { width: Math.max(1, width) } }],
      "structure",
    );
  }

  setMinColumns(minColumns?: number): void {
    this.min_columns = minColumns;
    this.refill_columns();
  }

  setOverscan(overscan?: number): void {
    const next = overscan === undefined ? DEFAULT_OVERSCAN : Math.max(0, Math.floor(overscan));
    if (next === this.overscan) return;
    this.overscan = next;
    // Read per frame by the window calculations; a repaint picks it up.
    this.read_windows.invalidate();
    this.schedule_render();
  }

  /** Internal structural counters used by allocation regression tests and range benchmarks. */
  getMutationRevisionStats(): MutationRevisionStats {
    return this.mutation_revisions.stats();
  }

  getAutoFitResourceStats(): AutoFitResourceStats {
    return { ...this.auto_fit_stats, chunkCellLimit: AUTO_FIT_CHUNK_CELLS };
  }

  resetAutoFitResourceStats(): void {
    this.auto_fit_stats.windowRequests = 0;
    this.auto_fit_stats.maxWindowCells = 0;
    this.auto_fit_stats.scheduledChunks = 0;
    this.auto_fit_stats.completedJobs = 0;
    this.auto_fit_stats.cancelledJobs = 0;
    this.auto_fit_stats.committedPatches = 0;
  }

  setActiveSheet(id: SheetId, reset = false): void {
    const target = this.store.getWorkbook().sheets.find((sheet) => sheet.id === id);
    if (
      !target ||
      (target.visibility ?? "visible") !== "visible" ||
      (id === this.active_sheet && !reset)
    )
      return;
    // The open text can't be stored until the new engine is there, and it would be lost.
    if (this.engine_failure && this.interactions.openEditor) return;

    if (reset) {
      this.view_states.clear();
      this.splits.clear();
    } else if (this.sheet_by_id(this.active_sheet)) {
      // The split keeps its trailing pane's top-left cell, which a save writes.
      // A sheet that was just removed keeps nothing.
      const split = this.geometry.split();
      if (split) this.splits.set(this.active_sheet, this.with_top_left_cell(split));
      this.view_states.leave(this.geometry.splitView);
    }
    this.show_sheet(id);
  }

  /** Shows a sheet as it was left. */
  private show_sheet(id: SheetId): void {
    this.interactions.reconcile("sheet");
    this.hidden_active = null;
    this.notes?.dismiss();
    this.cancel_auto_fit();
    this.dom_overlay.reset();
    this.mutation_revisions.clear();
    this.active_sheet = id;
    this.active_sheet_cache = null;
    const sheet = this.sheet();
    // Each sheet shows at its own zoom, as in Excel.
    const zoom = this.view_states.savedZoom(id);
    if (zoom !== this.zoom) {
      this.zoom = zoom;
      this.apply_zoomed_theme();
    }
    this.displayed_hidden_rows = new Set(sheet.hiddenRows);
    this.displayed_has_view = this.loadable?.hasView(id) ?? false;

    this.rebuild_column_index();
    this.geometry.rebuildRows(this.loadable?.viewRowCount(id) ?? sheet.rowCount);
    this.selection = new SelectionModel(this.geometry.rowCount, this.first_col(), this.last_col());
    this.datasource_controller.reset(sheet.rowCount);

    // As in Excel, a sheet shows the selection and scroll it was left with (see
    // `viewSelection`); a sheet shown for the first time opens on its saved active cell.
    const view = this.view_states.views.get(id);
    this.selection.set(
      view ? this.view_states.viewSelection(view.selection) : this.start_selection(),
    );
    this.geometry.splitView = this.view_states.split(id);
    this.geometry.paneVersion += 1;
    this.sync_direction();
    this.view_states.scrollTo(view?.scroll);
    this.read_windows.noteViewportMoved();

    this.sync_objects();
    this.apply_layout();
    if (!view) this.open_split_at_top_left_cell();
    this.render_tabs();
    for (const fn of this.listeners["active-sheet"]) fn({ sheet: id });
    this.emit_selection();
    this.render();
  }

  /**
   * Scroll a sheet shown for the first time so a loaded split's trailing
   * pane starts at its saved top-left cell, as Excel opens it.
   */
  private open_split_at_top_left_cell(): void {
    const top_left = this.geometry.split()?.topLeftCell;
    if (top_left) this.scroll_to_top_left_cell(top_left);
  }

  /** Scroll the trailing panes to start at `top_left`, a sheet row and column. */
  private scroll_to_top_left_cell(top_left: { row: number; col: number }): void {
    const row = this.to_view_row(top_left.row);
    if (row !== null)
      this.scroller.scrollTop = this.geometry.toScroll(this.geometry.rowOffset(row));
    this.geometry.setScrollLeft(this.scroller, this.geometry.columnLeft(top_left.col));
    this.read_windows.noteViewportMoved();
  }

  /**
   * The selection a sheet opens with. Excel always has an active cell: the
   * one saved with the sheet (`Sheet.activeCell`) while its row and column
   * show, else the top-left cell that shows. None on a dashboard or a sheet
   * without rows.
   */
  private start_selection(): Selection | null {
    const sheet = this.sheet();
    const id = this.active_sheet;
    if (isDashboard(sheet) || this.geometry.rowCount === 0) return null;

    const saved = sheet.activeCell;
    const row = saved ? this.to_view_row(saved.row) : null;
    if (
      saved &&
      row !== null &&
      saved.col >= this.first_col() &&
      saved.col <= this.last_col() &&
      sheet.columns[saved.col]?.visible !== false
    ) {
      return { kind: "cell", addr: { sheet: id, row, col: saved.col } };
    }
    return { kind: "cell", addr: { sheet: id, row: 0, col: this.first_col() } };
  }

  /**
   * Each shown sheet's active cell (as sheet rows), zoom and split, for a save
   * (see `registerSheetViews`).
   */
  private saved_views(): Map<SheetId, SavedSheetView> {
    const views = new Map<SheetId, SavedSheetView>();
    for (const [id, view] of this.view_states.views) {
      views.set(id, { activeCell: view.active ?? undefined, split: this.splits.get(id) });
    }
    const split = this.geometry.split();
    views.set(this.active_sheet, {
      activeCell: this.getActiveSheetCell() ?? undefined,
      split: split ? this.with_top_left_cell(split) : this.splits.get(this.active_sheet),
    });
    for (const [id, zoom] of this.view_states.zooms) views.set(id, { ...views.get(id), zoom });
    return views;
  }

  getScrollPosition(): ScrollPosition {
    return this.view_states.scrollPosition();
  }

  setScrollPosition(position: ScrollPosition): void {
    this.view_states.setScrollPosition(position);
  }

  getViewState(): GridViewState {
    return this.view_states.viewState();
  }

  restoreViewState(state: GridViewState): void {
    this.view_states.restore(state);
  }

  /** `split` with its trailing pane's top-left cell where the scroller is now, in sheet rows. */
  private with_top_left_cell(split: SheetSplit): SheetSplit {
    const anchor = this.geometry.viewportAnchor(
      this.geometry.toContent(this.scroller.scrollTop),
      this.scroll_left(),
    );
    return {
      x: split.x,
      y: split.y,
      topLeftCell: { row: this.to_data_row(anchor.row), col: anchor.col },
    };
  }

  /** The split the active sheet shows, before frozen panes take its place (see `GeometryLayoutController.split`). */
  private shown_split(): SheetSplit | null {
    const changed = this.splits.get(this.active_sheet);
    return changed === undefined ? (this.sheet().split ?? null) : changed;
  }

  getActiveSheet(): SheetId {
    return this.active_sheet;
  }

  getCellAtPoint(clientX: number, clientY: number): CellAddress | null {
    const cell = this.interactions.cellAtPointer(clientX, clientY);
    return cell ? { sheet: this.active_sheet, row: cell.row, col: cell.col } : null;
  }

  getCellText(addr: CellAddress): string {
    const cell = this.store.getCell(addr);
    const column = this.sheet(addr.sheet).columns[addr.col];
    const { numberFormat: format } = shownLook(this.store, addr);
    return cellDisplayText(cell.resolved, format, column?.numberLocale);
  }

  /**
   * View-aware editable snapshot of a cell: `(row, col)` are active-sheet view
   * coordinates; the returned address is the translated data address, so a
   * formula-bar commit through `applyTransaction` targets the correct row even
   * under an active sort/filter view.
   */
  getCellInput(row: number, col: number): CellInputSnapshot | null {
    const sheet = this.sheet();
    const column = sheet.columns[col];
    if (!column || row < 0 || row >= this.geometry.rowCount) return null;

    const cell = this.merges.anchorCell(row, col);
    return this.cell_input_at(
      { sheet: this.active_sheet, row: cell.dataRow, col: cell.col },
      column,
    );
  }

  getActiveCellInput(): CellInputSnapshot | null {
    const hidden = this.hidden_active;
    if (!hidden) {
      const focus = this.selection.focusCell;
      return focus ? this.getCellInput(focus.row, focus.col) : null;
    }
    const column = this.sheet().columns[hidden.col];
    return column ? this.cell_input_at({ ...hidden }, column) : null;
  }

  /** The editable snapshot of the cell at sheet address `address` in `column`. */
  private cell_input_at(address: CellAddress, column: Column): CellInputSnapshot {
    const formula = this.loadable?.getFormula(address) ?? this.store.getFormula(address);
    const stored = this.store.getCell(address);
    const { numberFormat: number_format } = shownLook(this.store, address);
    // The text the cell editor opens with, so the formula bar reads it back the same.
    const text =
      formula ?? stored.error ?? cellEditText(stored.resolved, number_format, column.numberLocale);

    return { address, text, numberFormat: number_format, numberLocale: column.numberLocale };
  }

  scrollToCell(addr: CellAddress): void {
    if (addr.sheet !== this.active_sheet) this.setActiveSheet(addr.sheet);

    // Most moves stay on screen, which the last paint tells without reading
    // the scroller's layout; it is read only when the last paint may be stale
    // or the cell is not wholly in it.
    const painted = this.read_windows.paintedView();
    if (painted === null || this.scroll_target(addr, painted) !== null) {
      const target = this.scroll_target(addr, this.measured_view());
      if (target !== null) {
        if (target.top !== null) this.scroller.scrollTop = this.geometry.toScroll(target.top);
        if (target.left !== null) this.geometry.setScrollLeft(this.scroller, target.left);
        const split_view = this.geometry.splitView;
        if (target.leadTop !== null) split_view.top = target.leadTop;
        if (target.leadLeft !== null) split_view.left = target.leadLeft;
        this.geometry.paneVersion += 1;
        this.read_windows.noteViewportMoved();
      }
    }
    this.schedule_render();
  }

  /** Where the scroller is and how big, read from its layout. */
  private measured_view(): PaintedView {
    return {
      contentTop: this.geometry.toContent(this.scroller.scrollTop),
      scrollLeft: this.scroll_left(),
      scrollerWidth: this.scroller.clientWidth,
      scrollerHeight: this.scroller.clientHeight,
    };
  }

  /**
   * The scroll from `view` that shows the cell at `addr` whole: null when it
   * shows already, else the scroller's content top and left to go to, or a
   * split's top and left pane scroll, each null on an axis that stays. Under
   * a split the active pane scrolls, as in Excel. A scroll into view moves by
   * whole rows and columns, as in Excel: going down or right it stops at the
   * first row or column boundary that shows the target whole, so the first
   * row and column on screen start at their gridlines. A target larger than
   * the pane aligns its own top or left edge. Cells inside the frozen bands
   * are always visible on their pinned axis.
   */
  private scroll_target(
    addr: CellAddress,
    view: PaintedView,
  ): {
    top: number | null;
    left: number | null;
    leadTop: number | null;
    leadLeft: number | null;
  } | null {
    const { geometry } = this;
    const rows = geometry.rowPanes();
    const columns = geometry.columnPanes();
    let top: number | null = null;
    let lead_top: number | null = null;
    if (addr.row >= geometry.frozenRowCount()) {
      const lead = rows.split && geometry.splitView.leadRowActive;
      const row_top = geometry.rowOffset(addr.row);
      const target = scroll_into_band(
        row_top,
        row_top + geometry.rowHeight(addr.row),
        lead ? rows.leadScroll : view.contentTop,
        lead ? 0 : rows.shift,
        lead ? rows.lead : Math.max(0, view.scrollerHeight - this.theme.headerHeight - rows.start),
        (offset) => geometry.rowStartFrom(offset),
      );
      if (lead) lead_top = target;
      else top = target;
    }

    let left: number | null = null;
    let lead_left: number | null = null;
    if (geometry.frozenColumnCount() === 0 || addr.col >= geometry.firstBodyColumn()) {
      const lead = columns.split && geometry.splitView.leadColumnActive;
      const cell_left = this.col_left_of(addr.col);
      const target = scroll_into_band(
        cell_left,
        cell_left + (this.sheet().columns[addr.col]?.width ?? 0) * this.zoom,
        lead ? columns.leadScroll : view.scrollLeft,
        lead ? 0 : columns.shift,
        lead
          ? columns.lead
          : Math.max(0, view.scrollerWidth - this.theme.rowHeaderWidth - columns.start),
        (offset) => geometry.columnStartFrom(offset),
      );
      if (lead) lead_left = target;
      else left = target;
    }
    return top === null && left === null && lead_top === null && lead_left === null
      ? null
      : { top, left, leadTop: lead_top, leadLeft: lead_left };
  }

  getSelection(): Selection | null {
    return this.selection.toSelection(this.active_sheet);
  }

  getCellMode(): CellMode {
    return this.interactions.cellMode;
  }

  getCircularReference(): CellAddress | null {
    return this.circular.cell;
  }

  notify(options: NoticeOptions): Notice {
    return this.action_feedback.notices.notify(options);
  }

  progress(options: ProgressOptions): ProgressTask {
    return this.action_feedback.notices.progress(options);
  }

  setSelection(sel: Selection | null): void {
    // The host's selection replaces a hidden active cell, an empty one too.
    this.hidden_active = null;
    this.selection.set(sel);
    this.emit_selection();
    this.schedule_render();
  }

  getTheme(): Theme {
    return { ...this.base_theme };
  }

  setTheme(theme: Partial<Theme>): void {
    this.base_theme = { ...this.base_theme, ...theme };
    this.apply_zoomed_theme();
    this.seed_theme_colors();
    this.emit_theme_change();
  }

  replaceTheme(theme: Partial<Theme> | undefined): void {
    // Resolve the theme as the constructor does: defaults,
    // then host CSS custom properties, then the new option value.
    this.base_theme = { ...DEFAULT_THEME, ...resolveThemeFromCss(this.host), ...(theme ?? {}) };
    this.apply_zoomed_theme();
    this.seed_theme_colors();
    this.emit_theme_change();
  }

  /**
   * Everything outside the canvas reads its colours from custom properties:
   * the widgets around the cells from the host, the parts over them from the
   * viewport. Set at the start and on every theme change, so they match it.
   */
  private seed_theme_colors(): void {
    seedWidgetTheme(this.host, this.base_theme);
    seedViewportTheme(this.viewport_el, this.base_theme);
  }

  /**
   * The toolbar and the ribbon render the command model, which loads as its
   * own chunk: grids without chrome never download it. The chrome's height is
   * reserved now, so the grid does not move when it arrives. Each call closes
   * the previous build, so a chunk that arrives after a rebuild, or after
   * destroy, is dropped.
   */
  private create_toolbar(config: GridConfig | undefined): void {
    const build = this.chrome_builds.next();
    if (!config || config.toolbar === false) return;

    const ribbon = Boolean(config.ribbon) && !Array.isArray(config.toolbar);
    // The ribbon spans the host, so the host's width decides its layout now.
    const layout = typeof config.ribbon === "object" ? config.ribbon : {};
    const placeholder = chromePlaceholder(ribbon ? layout : null, this.host.clientWidth);
    this.place_chrome(placeholder);
    build.add(() => placeholder.remove());
    this.toolbar_height = placeholder.getBoundingClientRect().height;

    const failed = (error: unknown): void => {
      if (build.closed) return;

      // Give the space back and tell the user; the load error still reaches the host.
      placeholder.remove();
      this.set_toolbar_height(0);
      this.action_feedback.show(
        `The ${ribbon ? "ribbon" : "toolbar"} could not load: ${errorDetail(error)}`,
      );
      throw error;
    };

    if (!ribbon) {
      void import("./ribbon/command-toolbar.js").then(({ CommandToolbar: ToolbarClass }) => {
        if (build.closed) return;
        placeholder.remove();
        this.mount_toolbar(build, ToolbarClass, config);
      }, failed);
      return;
    }

    void import("./ribbon/ribbon.js").then(({ Ribbon: RibbonClass }) => {
      if (build.closed) return;
      placeholder.remove();
      this.mount_ribbon(build, RibbonClass, config);
    }, failed);
  }

  /**
   * Open the find bar. Its code is in its own chunk, loaded on the first open,
   * so a grid that never searches does not download or build it. A chunk that
   * arrives after a reset or after destroy is dropped.
   */
  private open_find_bar(options?: { replace?: boolean }): void {
    if (this.config?.find === false || this.lifetime.closed) return;
    if (this.find_bar) {
      this.find_bar.open(options);
      return;
    }

    // Opens during the load share one build, so the bar is made once.
    const build = this.find_bar_builds.current();
    this.load_command(
      import("./find-bar.js"),
      ({ FindBar: FindBarClass }) => {
        if (build.closed) return;
        if (!this.find_bar) {
          const find_bar = new FindBarClass(this.host, this.base_theme, this, {
            readOnly: this.read_only,
            icons: this.config?.icons,
            session: this.search_controller,
          });
          this.find_bar = find_bar;
          build.add(() => {
            find_bar.destroy();
            this.find_bar = null;
          });
        }
        this.find_bar.open(options);
      },
      (error: unknown) => {
        if (build.closed) return;
        // Tell the user; the load error still reaches the host.
        this.action_feedback.show(`The find bar could not load: ${errorDetail(error)}`);
        throw error;
      },
    );
  }

  /**
   * Whether the selection can stay after `patches`, which changed the view:
   * they change only the AutoFilters or column filters of the active sheet,
   * the worksheet's or its tables', and either no row was or is hidden (view
   * rows are data rows on both sides), or the selection lies on or above the
   * header rows of the AutoFilters they change, whose rows keep their view
   * positions.
   */
  private selection_keeps_through_filter(
    patches: readonly DocumentOp[],
    had_view: boolean,
  ): boolean {
    if (this.selection.isEmpty) return false;
    const sheet = this.sheet();
    let header_row = Number.POSITIVE_INFINITY;
    for (const patch of patches) {
      if (patch.op !== "setSheetMeta" && patch.op !== "updateTable") return false;
      const keys =
        patch.op === "setSheetMeta" ? ["filters", "autoFilter"] : ["columns", "autoFilter"];
      if (
        patch.sheet !== this.active_sheet ||
        !Object.entries(patch.patch).every(
          ([key, value]) => value === undefined || keys.includes(key),
        )
      ) {
        return false;
      }
      const range =
        patch.op === "updateTable"
          ? sheet.tables?.find((table) => table.id === patch.tableId)?.range
          : sheet.autoFilter?.range;
      header_row = Math.min(header_row, range?.start.row ?? -1);
    }
    if (!had_view && !this.displayed_has_view) return true;

    const header = header_row >= 0 ? this.to_view_row(header_row) : null;
    // A view sort moves every row, those above the header too.
    if (header === null || (sheet.sortKeys?.length ?? 0) > 0) return false;
    let above = true;
    this.selection.forEachRect((rect) => {
      if (rect.r1 > header) above = false;
    });
    return above;
  }

  /**
   * What the AutoFilter commands and its dropdown read and change in the
   * grid; built on first use.
   */
  private auto_filter(): AutoFilterHost & AutoFilterCommandsHost {
    this.auto_filter_host ??= {
      grid: this,
      host: this.host,
      theme: this.base_theme,
      icons: () => this.config?.icons,
      sheet: () => this.sheet(),
      focus: () => {
        const focus = this.selection.focusCell;
        return focus
          ? { sheet: this.active_sheet, row: this.to_data_row(focus.row), col: focus.col }
          : null;
      },
      selectedRange: () => this.selected_sort_range(),
      commit: (op) => this.document.commit([op], "structure"),
      setColumnFilter: (table_id, col, filter) =>
        setColumnFilterIn(this.auto_filter(), table_id, col, filter),
      feedback: (message) => this.action_feedback.show(message, "warning"),
      anchor: (row, col) => {
        const view_row = this.to_view_row(row);
        return view_row === null ? null : this.cell_client_rect(view_row, col);
      },
      adopt: (dispose) => this.auto_filter_builds.current().add(dispose),
      alert: (title, message) => this.alert(title, message),
    };
    return this.auto_filter_host;
  }

  /**
   * The +/- buttons of the active sheet's pivots in the rows a viewport
   * `height` tall from content offset `content_top` shows, frozen rows
   * included; with the pivots add-on. A sorted or filtered view reads the
   * span of data rows it shows.
   */
  private pivot_expand_buttons(content_top: number, height: number): PivotExpandButton[] {
    const engine = storeEngine(this.store);
    if (engine === null || !this.sheet().pivots?.length || !pivotsInstalled()) return [];
    const count = this.geometry.rowCount;
    const frozen = this.geometry.frozenRowCount();
    const first = this.geometry.rowAtOffset(Math.max(0, content_top));
    const last = Math.min(count - 1, this.geometry.rowAtOffset(content_top + height));
    let start = Number.POSITIVE_INFINITY;
    let end = 0;
    const take = (view_row: number): void => {
      const data_row = this.to_data_row(view_row);
      start = Math.min(start, data_row);
      end = Math.max(end, data_row + 1);
    };
    for (let row = 0; row < Math.min(frozen, count); row++) take(row);
    for (let row = Math.max(first, frozen); row <= last; row++) take(row);
    return end > start ? engine.pivotExpandButtons(this.active_sheet, { start, end }) : [];
  }

  /** Excel's field buttons in the headers of the active sheet's pivots; with the pivots add-on. */
  private pivot_field_buttons(): PivotFieldButton[] {
    if (!pivotsInstalled()) return [];
    return storeEngine(this.store)?.pivotFieldButtons(this.active_sheet) ?? [];
  }

  /**
   * Run `run` with the code of the AutoFilter dropdown or of a pivot field's
   * dropdown, which share one menu and load on first use, as the find bar's does.
   */
  private with_filter_menu<Module>(
    load: () => Promise<Module>,
    run: (module: Module, host: AutoFilterHost) => void,
  ): void {
    if (this.lifetime.closed) return;
    const build = this.auto_filter_builds.current();
    this.load_command(
      load(),
      (module) => {
        if (!build.closed) run(module, this.auto_filter());
      },
      (error: unknown) => {
        if (build.closed) return;
        // Tell the user; the load error still reaches the host.
        this.action_feedback.show(`The filter could not load: ${errorDetail(error)}`);
        throw error;
      },
    );
  }

  /**
   * Merge or Merge & Center. With `ask`, as Excel's own command, a range in
   * which more than one cell holds a value merges after the warning's OK;
   * otherwise it merges now.
   */
  private merge_cells(center: boolean, options?: { ask?: boolean }): void {
    const warn = ({ message, details }: MergeWarning): Promise<boolean> =>
      this.open_dialog(
        import("./dialog.js"),
        (dialogs, host) =>
          dialogs.confirmDialog(host, { title: "Merge Cells", message, details, ok: "Merge" })
            .result,
      ).then((ok) => ok === true);
    mergeSelection(this.style_deps, center, options?.ask ? warn : undefined);
  }

  /**
   * Run UI whose code loads on first use: the find bar, a dialog, a panel or
   * the dashboard builder. Keys pressed on the grid while any such load is
   * pending wait, then act in order where the UI left the focus, as they
   * would have had the code been there.
   */
  private load_command<T>(
    load: Promise<T>,
    run: (module: T) => void,
    failed: (error: unknown) => void = (error) => {
      throw error;
    },
  ): void {
    this.command_loads++;
    void load.then(
      (module) => {
        try {
          run(module);
        } finally {
          this.release_keys();
        }
      },
      (error: unknown) => {
        this.release_keys();
        failed(error);
      },
    );
  }

  /** Once no command's code is loading, the keys pressed meanwhile act, in order. */
  private release_keys(): void {
    if (--this.command_loads > 0) return;
    for (const key of this.held_keys.splice(0)) this.interactions.replayKey(key);
  }

  /** Data › Data Validation; the command and its dialog load the first time it opens. */
  private data_validation(): void {
    this.load_command(
      this.with_dialogs(import("./data-validation-command.js")),
      ([{ dataValidationCommand: data_validation_command }, dialogs]) => {
        if (this.lifetime.closed) return;
        void data_validation_command({ dialogs, style: this.style_deps });
      },
    );
  }

  /** Insert › Table and Format as Table; the command and its dialog load the first time it opens. */
  private create_table(style?: string): void {
    this.load_command(
      this.with_dialogs(import("./table-commands.js")),
      ([{ createTableCommand: create_table }, dialogs]) => {
        if (!this.lifetime.closed)
          void create_table({ dialogs, cells: this.cell_commands() }, style);
      },
    );
  }

  /** Data › Custom Sort; the command and its dialog load the first time it opens. */
  private custom_sort(): void {
    this.load_command(
      this.with_dialogs(import("./sort-dialog.js")),
      ([{ sortDialogCommand: sort_dialog }, dialogs]) => {
        if (this.lifetime.closed) return;
        sort_dialog({
          sortView: (keys) => this.refused_edit.leaveToCaller(() => this.setViewSort(keys)),
          dialogs,
          cells: this.cell_commands(),
          lists: {
            user: () => this.config?.customLists ?? [],
            change: (lists) => {
              this.setConfig({ ...this.config, customLists: lists });
              const copy = lists.map((list) => [...list]);
              for (const fn of this.listeners["custom-lists-change"]) fn({ lists: copy });
            },
          },
        });
      },
    );
  }

  /** What moving rows and columns uses; built on first use. */
  private move_lines(): MoveLinesHost {
    this.move_lines_host ??= {
      geometry: this.geometry,
      selection: () => this.selection,
      sheet: () => this.sheet(),
      commit: (patches) => this.document.commit(patches, "structure"),
      notify: (message) => this.action_feedback.show(message, "warning"),
      moved: (axis, position) => {
        // Only the moved axis scrolls: whole rows and columns keep the view's other side.
        const view = this.measured_view();
        const corner = this.geometry.viewportAnchor(view.contentTop, view.scrollLeft);
        this.emit_selection();
        this.scrollToCell({
          sheet: this.active_sheet,
          row: axis === "rows" ? position : corner.row,
          col:
            axis === "columns" ? (this.geometry.columnIndices[position] ?? corner.col) : corner.col,
        });
      },
    };
    return this.move_lines_host;
  }

  /** What the commands of `cell-commands.ts` use; built on first use. */
  private cell_commands(): CellCommandsHost {
    this.cell_commands_host ??= {
      grid: this,
      style: this.style_deps,
      rect: () => this.active_selection_rect(),
      bounds: () => [this.geometry.rowCount, this.first_col(), this.last_col()],
      commit: (patches) => this.document.commit(patches, "structure").status === "applied",
      alert: (title, message) => this.alert(title, message),
      // The dialogs' lazy imports stay in this module, with the grid's others.
      insertDeleteDialog: (insert, wide) =>
        this.open_dialog(
          import("./dialog.js"),
          (dialogs, host) => dialogs.insertDeleteDialog(host, insert, wide).result,
        ),
      formatCellsDialog: (tab) =>
        this.open_dialog(import("./format-cells.js"), (dialogs, host) =>
          dialogs.formatSelectionDialog(host, this.style_deps, this.theme.font, tab, (preview) => {
            this.format_preview = preview;
            this.read_windows.invalidateData();
            this.schedule_render();
          }),
        ),
    };
    return this.cell_commands_host;
  }

  /** Tell the user `message` in an alert dialog with OK, as Excel's message boxes do. */
  private alert(title: string, message: string): void {
    void this.open_dialog(import("./dialog.js"), async (dialogs, host) => {
      await dialogs.alertDialog(host, { title, message });
      return null;
    });
  }

  /** Delete and the menu commands of a sheet tab bar; as in Excel, Delete asks unless the sheet is empty. */
  private sheet_tab_actions(tabs: () => SheetTabs | null): SheetTabActions {
    return {
      remove: (id) => {
        const contents = this.sheet_contents(id);
        if (contents === "blank") return this.removeSheet(id);
        void this.open_dialog(
          import("./dialog.js"),
          (dialogs, host) =>
            dialogs.confirmDialog(host, {
              title: "Delete Sheet",
              message: contents === "loading" ? DELETE_LOADING_SHEET_MESSAGE : DELETE_SHEET_MESSAGE,
              ok: "Delete",
            }).result,
        ).then((confirmed) => {
          if (confirmed === true) tabs()?.performLifecycle(id, () => this.removeSheet(id));
        });
        return { status: "noop", epoch: this.store_epoch, reason: "empty", sheet: id };
      },
      command: (command, id) => {
        const bar = tabs();
        if (!bar) return;
        if (command === "tabColor") {
          this.load_command(import("./sheet-tab-panels.js"), (panels) =>
            panels.openTabColor(this, bar, id),
          );
          return;
        }
        bar.closeMenu(false);
        void this.open_dialog(import("./sheet-tab-panels.js"), (panels, host) =>
          panels.moveCopyDialog(host, this, bar, id),
        );
      },
    };
  }

  /** A store without an engine is assumed to hold data. */
  private sheet_contents(id: SheetId): "blank" | "data" | "loading" {
    const engine = storeEngine(this.store);
    if (!engine) return "data";
    const unread: Range[] = [];
    const cells = engine.captureSheetCells(id, unread);
    if (unread.length > 0) return "loading";
    const has_data = cells.some(
      ({ value }) => value.kind !== "literal" || (value.value !== null && value.value !== ""),
    );
    return has_data ? "data" : "blank";
  }

  /**
   * `load`, a dialog module, with the dialog shell loaded beside it into the
   * host the module opens its dialogs on. Both load at once; the shell comes
   * only from here and `open_dialog`, so every bundler keeps it in one chunk
   * (`dialog.ts`).
   */
  private with_dialogs<M>(load: Promise<M>): Promise<[M, DialogHost]> {
    return Promise.all([load, import("./dialog.js")]).then(([module, code]) => [
      module,
      { ...this.dialog_host, code },
    ]);
  }

  /**
   * Open a dialog from `load`, a module that loads on first use with the
   * dialog shell, as `load_command` runs UI. Resolves with the dialog's
   * answer, or null when the grid is destroyed before it opens.
   */
  private open_dialog<M, T>(
    load: Promise<M>,
    open: (module: M, dialogs: DialogHost) => Promise<T | null>,
  ): Promise<T | null> {
    return new Promise((resolve, reject) => {
      this.load_command(
        this.with_dialogs(load),
        ([module, dialogs]) => resolve(this.lifetime.closed ? null : open(module, dialogs)),
        reject,
      );
    });
  }

  /** Drop the find bar, so the next open builds it for the current config and read-only state. */
  private reset_find_bar(): void {
    this.find_bar_builds.close();
  }

  /** Chrome sits first in the host, so keyboard users reach it before the grid. */
  private place_chrome(element: HTMLElement): void {
    // Grid layout offsets the viewport by the chrome's height, so chrome must leave normal flow.
    element.style.position = "absolute";
    element.style.top = "0";
    element.style.left = "0";
    element.style.right = "0";
    this.host.prepend(element);
  }

  private mount_toolbar(
    build: Scope,
    ToolbarClass: typeof CommandToolbar,
    config: GridConfig,
  ): void {
    const toolbar = new ToolbarClass(this.host, this, {
      label: "Spreadsheet formatting",
      className: "sheetwrite-toolbar",
      flags: config,
      ...(Array.isArray(config.toolbar) ? { items: config.toolbar } : {}),
      ...(config.icons === undefined ? {} : { icons: config.icons }),
    });
    this.place_chrome(toolbar.element);
    build.add(() => {
      this.chrome_resized?.unobserve(toolbar.element);
      toolbar.destroy();
    });
    this.chrome_resized?.observe(toolbar.element);
    const height = toolbar.element.getBoundingClientRect().height;
    if (height !== this.toolbar_height) this.set_toolbar_height(height);
  }

  private mount_ribbon(build: Scope, RibbonClass: typeof Ribbon, config: GridConfig): void {
    const ribbon = new RibbonClass(this.host, this, {
      onHeightChange: (height) => this.set_toolbar_height(height),
      flags: config,
      ...(typeof config.ribbon === "object" ? config.ribbon : {}),
      ...(config.icons === undefined ? {} : { icons: config.icons }),
    });
    this.place_chrome(ribbon.element);
    build.add(() => ribbon.destroy());
    if (ribbon.height !== this.toolbar_height) this.set_toolbar_height(ribbon.height);
  }

  private set_toolbar_height(height: number): void {
    this.toolbar_height = height;
    this.viewport_el.style.top = `${height}px`;
    this.panel_host.style.top = `${height}px`;
    this.apply_layout();
    this.render();
  }

  private set_tab_bar_height(height: number): void {
    this.tab_bar_height = height;
    this.viewport_el.style.bottom = `${height}px`;
    this.panel_host.style.bottom = `${height}px`;
    this.apply_layout();
    this.render();
  }

  private emit_theme_change(): void {
    const listeners = this.listeners["theme-change"];
    if (listeners.size === 0) return;
    for (const fn of listeners)
      fn({
        theme: {
          ...this.base_theme,
        },
      });
  }

  getEffectiveTheme(): Theme {
    return this.theme;
  }

  setReadOnly(readOnly: boolean): void {
    // Only a running engine can edit.
    if (this.engine_failure || readOnly === this.read_only) return;

    this.read_only = readOnly;
    this.sync_read_only_chrome(readOnly);
    this.keep_document();
  }

  /**
   * Bring editors, tabs, the find bar and command state in line with `read_only`. With
   * `keeps_editor`, somebody can type on in the open cell editor while the engine restarts.
   */
  private sync_read_only_chrome(read_only: boolean, keeps_editor = false): void {
    this.sheet_tabs?.setReadOnly(read_only);
    this.dashboard_view?.sync();
    if (read_only) {
      this.cancel_auto_fit();
      if (!keeps_editor) this.interactions.reconcile("read-only");
      this.notes?.dismiss();
    }
    this.aria_mirror.setReadOnly(read_only);

    this.reset_find_bar();
    this.emit_command_state_change();
    // Object handles show only while the grid can be edited.
    this.schedule_render();
  }

  setConfig(config: GridConfig | undefined): void {
    // Declarative hosts re-create option objects per render (`config={{...}}`).
    // A shallowly-equal config is the same configuration: adopt the new
    // reference but skip the chrome rebuild — rebuilding would drop widget
    // focus and, through layout-driven scroll events, could re-trigger the
    // host render that produced the object in the first place.
    if (sameChrome(config, this.config)) {
      this.config = config;
      return;
    }
    assertRibbonConfig(config?.ribbon);
    const keeps_toolbar = sameToolbar(config, this.config);
    const focus = this.selection.focusCell;
    const keymap = new Keymap(config, {
      cell: focus ? { sheet: this.active_sheet, ...focus } : null,
      clientX: 0,
      clientY: 0,
    });
    this.keymap = keymap;
    this.config = config;

    const keyboard = config?.keyboard ?? true;
    this.keyboard_policy =
      typeof keyboard === "function" ? (event: KeyboardEvent) => keyboard(event, this) : keyboard;

    // `create_toolbar` closes the previous build, which destroys its toolbar or ribbon.
    if (!keeps_toolbar) {
      this.toolbar_height = 0;
      this.create_toolbar(config);
    }

    this.interactions.configureMenu(config);

    this.reset_find_bar();

    this.sheet_tabs?.destroy();
    this.sheet_tabs = null;
    if (this.tab_bar) this.chrome_resized?.unobserve(this.tab_bar);
    this.tab_bar?.remove();
    this.tab_bar = null;
    this.tab_bar_height = 0;
    if (config?.tabs !== false) this.build_tab_bar();

    this.viewport_el.style.top = `${this.toolbar_height}px`;
    this.viewport_el.style.bottom = `${this.tab_bar_height}px`;
    this.panel_host.style.top = `${this.toolbar_height}px`;
    this.panel_host.style.bottom = `${this.tab_bar_height}px`;
    this.apply_layout();
    this.render();
    this.emit_command_state_change();
  }

  applyTransaction(transaction: GridTransaction): ApplyTransactionResult {
    // The controller receives a private copy of the caller's operations, with
    // each setBlock's cell arrays read once. Validation, the store and the
    // change event all see the copy, so they reuse this measurement.
    const patches = Array.isArray(transaction.patches)
      ? (readBlockArraysOnce(transaction.patches) ?? transaction.patches.slice())
      : transaction.patches;
    const resource_validation = validateTransactionResources(
      patches,
      this.transaction_resource_limits,
    );
    if (!resource_validation.ok) {
      return {
        status: "rejected",
        epoch: this.store_epoch,
        issues: [resource_validation.issue],
      };
    }
    const admitted = admitTransactionResources(
      patches,
      this.transaction_resource_limits,
      resource_validation,
    );
    return this.document.commit(patches, "api", admitted);
  }

  exportSnapshot(): WorkbookSnapshot {
    const snapshot = this.store.exportSnapshot?.();
    if (!snapshot) {
      throw new SheetwriteError(
        "unavailable",
        "store",
        errorMessage(
          "store-snapshot-export-unsupported",
          "Sheetwrite: the injected Store does not support snapshot export",
        ),
      );
    }
    // The grid's own view state: the sheet it shows and each sheet's active cell, zoom and split.
    return {
      ...snapshot,
      workbook: { ...snapshot.workbook, activeSheet: this.active_sheet },
      sheets: withSheetViews(this, snapshot.sheets),
    };
  }

  async importWorkbook(source: WorkbookSource, options?: { signal?: AbortSignal }): Promise<void> {
    this.lifetime.signal.throwIfAborted();
    const run = (this.imports ??= new ScopeSlot(this.lifetime)).next();

    try {
      // Replacement owns cold bootstrap and cleanup; normal grid hosts do not load it.
      const { replaceDocument: replace_document } = await import("./document-replace.js");
      await replace_document(
        {
          grid: this,
          element: this.host,
          store: this.loadable,
          cancelOperations: () => this.document_operations?.close(),
          windows: this.read_windows,
          history: this.document,
          clipboard: this.clipboard,
          closeFind: () => {
            this.find_bar_builds.close();
            this.find_bar?.destroy();
            this.find_bar = null;
          },
          activate: (workbook, active_sheet) => {
            this.reached_columns.clear();
            this.session_sheets = workbook.sheets.map(({ id, visibility }) => ({ id, visibility }));

            this.store_epoch += 1;
            this.window_content_revision += 1;

            this.setActiveSheet(active_sheet, true);
            this.apply_zoomed_theme();
            this.emit_command_state_change();
          },
        },
        source,
        run,
        options?.signal,
      );
    } finally {
      run.close();
    }
  }

  applyRemoteOperations(
    operations: readonly DocumentOp[],
    options: RemoteOperationOptions = {},
  ): ApplyTransactionResult {
    return this.refused_edit.applyRemote(this.store, this.document, operations, options);
  }

  setZoom(zoom: number): void {
    if (!Number.isFinite(zoom)) return;
    const next = Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, zoom));
    if (next === this.zoom) return;
    // Every pane keeps its first cell at the new zoom, and the split bars
    // move with the cells, so each leading pane keeps its rows and columns
    // (Excel 16.0.20625 doubles xSplit and ySplit at 200%).
    const ratio = next / this.zoom;
    const split = this.geometry.split();
    const top_left = split ? this.with_top_left_cell(split).topLeftCell : undefined;
    if (split) {
      this.splits.set(this.active_sheet, {
        ...split,
        x: Math.round(split.x * ratio),
        y: Math.round(split.y * ratio),
      });
    }
    const view = this.geometry.splitView;
    view.top *= ratio;
    view.left *= ratio;
    this.geometry.paneVersion += 1;
    this.keep_selected_column();
    this.zoom = next;
    this.view_states.zooms.set(this.active_sheet, next);
    this.apply_zoomed_theme();
    if (top_left) {
      this.scroll_to_top_left_cell(top_left);
      this.render();
    }
    this.notes?.hideCard();
  }

  getZoom(): number {
    return this.zoom;
  }

  /**
   * Re-derive the effective (zoom-scaled) theme from the base theme, then
   * rebuild every geometry consumer. Widgets (toolbar/find/menu) keep the base
   * theme: zoom scales grid content only, like Sheets.
   */
  private apply_zoomed_theme(): void {
    this.content_theme = withWorkbookFont(this.base_theme, this.store.getWorkbook().defaultFont);
    this.active_sheet_cache = null;
    this.theme = this.with_adaptive_gutter(this.sheet().rowCount);
    this.renderer.setTheme(this.theme);
    this.dom_overlay.setTheme(this.theme);
    this.object_layer?.setTheme(this.theme);
    this.sync_tab_bar_theme();
    this.rebuild_index();
    this.rebuild_column_index();
    this.apply_layout();
    this.render();
  }

  setFrozen(rows: number, cols = 0): void {
    const frozen_rows = Math.max(0, Math.floor(rows));
    const frozen_cols = Math.max(0, Math.floor(cols));
    const result = this.document.commit(
      [
        {
          op: "setSheetMeta",
          sheet: this.active_sheet,
          patch: { frozenRows: frozen_rows, frozenCols: frozen_cols },
        },
      ],
      "structure",
    );
    // Frozen panes take the split's place, as Excel keeps one or the other.
    if (result.status === "applied" && (frozen_rows > 0 || frozen_cols > 0)) {
      this.splits.set(this.active_sheet, null);
    }
  }

  /**
   * Show `split` on the active sheet, or remove its split with null, with
   * the scroller at the offsets `place` gives for the new panes (see
   * `SplitBars`). It is view state, so it records no undo step, as in Excel.
   */
  private set_split(split: SheetSplit | null, place: SplitPlacement): void {
    this.splits.set(this.active_sheet, split);
    const { top, left } = place(this.geometry.rowPanes(), this.geometry.columnPanes());
    this.sync_sizer();
    this.scroller.scrollTop = this.geometry.toScroll(top);
    this.geometry.setScrollLeft(this.scroller, left);
    this.read_windows.noteViewportMoved();
    this.read_windows.invalidate();
    this.emit_command_state_change();
    this.render();
  }

  /**
   * Excel's View › Split, in the split bars' chunk. Over frozen panes it
   * only unfreezes, leaving one pane, as Excel 16.0.20625 does: it keeps one
   * or the other and does not split at the active cell then.
   */
  private toggle_split(): void {
    const focus = this.selection.focusCell;
    const sheet = this.active_sheet;
    if (!this.geometry.split()) {
      if (!focus || isDashboard(this.sheet())) return;
      if (this.geometry.frozenRowCount() > 0 || this.geometry.frozenColumnCount() > 0) {
        this.setFrozen(0, 0);
        return;
      }
    }
    this.with_split_bars((bars) => {
      // A sheet that changed while the chunk loaded keeps its panes.
      if (this.active_sheet === sheet) bars.toggle(focus);
    });
  }

  /** Place the split bars, loading their chunk the first time a sheet shows a split. */
  private sync_split_bars(): void {
    if (this.split_bars) this.split_bars.sync();
    else if (this.geometry.split()) this.with_split_bars((bars) => bars.sync());
  }

  /** Run `use` with the split bars, loading their chunk the first time. */
  private with_split_bars(use: (bars: SplitBars) => void): void {
    if (this.split_bars) {
      use(this.split_bars);
      return;
    }
    this.load_command(import("./split-bars.js"), ({ SplitBars: SplitBarsClass }) => {
      if (this.lifetime.closed) return;
      if (!this.split_bars) {
        const bars = new SplitBarsClass({
          viewport: this.viewport_el,
          scroller: this.scroller,
          geometry: this.geometry,
          theme: () => this.theme,
          setSplit: (split, place) => this.set_split(split, place),
          scheduleRender: () => this.schedule_render(),
        });
        this.split_bars = bars;
        this.lifetime.add(() => bars.destroy());
      }
      use(this.split_bars);
    });
  }

  /**
   * Excel's Sheet Right-to-Left on the active sheet. It is view state, saved
   * with the sheet as its zoom is, so, as in Excel, it takes no undo step.
   */
  private set_right_to_left(right_to_left: boolean): void {
    const stored = this.sheet_by_id(this.active_sheet);
    if (!stored || isDashboard(stored)) return;

    if (right_to_left) stored.rightToLeft = true;
    else delete stored.rightToLeft;
    this.active_sheet_cache = null;
    this.notes?.hideCard();
    this.apply_layout();
    this.render();
    this.emit_command_state_change();
  }

  defineCellRenderer(name: string, renderer: CellRenderer): void {
    this.custom_renderers.set(name, renderer);
    this.renderer.setRenderers(this.custom_renderers);
    this.dom_overlay.setRenderers(this.custom_renderers);
    this.apply_layout();
    this.schedule_render();
  }

  insertRows(at: number, count = 1): void {
    if (count <= 0) return;
    this.document.commit([addBlankRows(this.sheet(), Math.max(0, at), count)], "structure");
  }

  removeRows(at: number, count = 1): void {
    const sheet = this.sheet();
    if (count <= 0 || at >= sheet.rowCount) return;

    const first = Math.max(0, at);
    this.document.commit(
      deleteRowsOperations(sheet, first, Math.min(count, sheet.rowCount - first)),
      "structure",
    );
  }

  insertColumns(at: number, count = 1): void {
    if (count <= 0) return;
    const insert_at = Math.max(0, Math.min(at, this.sheet().columns.length));
    this.document.commit([addBlankColumns(this.sheet(), insert_at, count)], "structure");
  }

  removeColumns(at: number, count = 1): void {
    const sheet = this.sheet();
    if (count <= 0 || at >= sheet.columns.length || sheet.columns.length <= 1) return;
    const remove_at = Math.max(0, at);
    this.document.commit(
      [
        {
          op: "removeColumns",
          sheet: this.active_sheet,
          at: remove_at,
          count: Math.min(count, sheet.columns.length - remove_at, sheet.columns.length - 1),
        },
      ],
      "structure",
    );
  }

  addSheet(input: AddSheetInput): SheetLifecycleResult {
    const id = addedSheetId(this.store, input.id);
    const columns = input.columns?.map((column) => ({ ...column })) ?? [
      { key: "a", header: "A", width: DEFAULT_COL_WIDTH },
    ];
    const name = validateSheetName(
      input.name,
      this.store.getWorkbook().sheets.map((sheet) => sheet.name),
    );
    // A dashboard has no rows or columns.
    const dashboard = input.kind === "dashboard";
    const snapshot: SheetSnapshot = {
      id,
      name: name.name,
      order: input.index ?? this.store.getWorkbook().sheets.length,
      ...(dashboard ? { kind: "dashboard", dashboard: { items: [] } } : {}),
      rowCount: dashboard ? 0 : (input.rowCount ?? 100),
      columns: dashboard ? [] : columns,
      cells: [],
    };
    const result = this.document.commit([{ op: "addSheet", sheet: snapshot }], "structure");
    return { ...result, sheet: id };
  }

  removeSheet(id: SheetId): SheetLifecycleResult {
    const result = this.document.commit([{ op: "removeSheet", sheet: id }], "structure");
    return { ...result, sheet: id };
  }

  renameSheet(id: SheetId, name: string): SheetLifecycleResult {
    const validation = validateSheetName(
      name,
      this.store
        .getWorkbook()
        .sheets.filter((sheet) => sheet.id !== id)
        .map((sheet) => sheet.name),
    );
    // Excel refuses History only when a user names a sheet; operations, undo
    // and version restore may give the name back.
    if (!validation.ok && validation.code === "reserved") {
      return this.reject_sheet(id, "reserved");
    }
    const result = this.document.commit(
      [{ op: "renameSheet", sheet: id, name: validation.name }],
      "structure",
    );
    return { ...result, sheet: id };
  }

  moveSheet(id: SheetId, toIndex: number): SheetLifecycleResult {
    const result = this.document.commit([{ op: "moveSheet", sheet: id, to: toIndex }], "structure");
    return { ...result, sheet: id };
  }

  copySheet(id: SheetId, options: { index?: number; name?: string } = {}): SheetLifecycleResult {
    const source = this.document.snapshotSheet(id);
    if (!source) return this.reject_sheet(id, "sheet-not-found");
    if ("message" in source) {
      return { ...this.document.refuseUnloaded(source, "structure"), sheet: id };
    }
    const plan = planSheetCopy(this.store, source, options);
    return { ...this.document.commit(plan.operations, "structure"), sheet: plan.sheet };
  }

  private reject_sheet(id: SheetId, code: "reserved" | "sheet-not-found"): SheetLifecycleResult {
    const issue: MutationIssue = {
      kind: "sheet-lifecycle",
      severity: "error",
      code,
      sheet: id,
      operationIndex: 0,
      message: SHEET_LIFECYCLE_MESSAGES[code],
    };
    for (const fn of this.listeners["mutation-rejected"]) fn({ issues: [issue] });
    return { status: "rejected", epoch: this.store_epoch, issues: [issue], sheet: id };
  }

  setSheetTabColor(id: SheetId, color: string | null): SheetLifecycleResult {
    const result = this.document.commit(
      [{ op: "setSheetMeta", sheet: id, patch: { tabColor: color } }],
      "structure",
    );
    return { ...result, sheet: id };
  }

  setSheetVisibility(id: SheetId, visibility: SheetVisibility): SheetLifecycleResult {
    const result = this.document.commit(
      [{ op: "setSheetVisibility", sheet: id, visibility }],
      "structure",
    );
    return { ...result, sheet: id };
  }

  setConditionalFormats(rules: readonly ConditionalFormatRule[]): void {
    this.document.commit(
      [
        {
          op: "setSheetMeta",
          sheet: this.active_sheet,
          patch: { conditionalFormats: rules.map((rule) => ({ ...rule })) },
        },
      ],
      "style",
    );
  }

  setHyperlink(hyperlink: CellHyperlink): ApplyTransactionResult {
    const sanitized = sanitizeCellHyperlink(hyperlink);
    const candidate: CellHyperlink = sanitized ?? {
      id: "",
      ranges: [],
      target: { kind: "external", url: "unsafe:" },
    };
    return this.document.commit(
      [
        {
          op: "setHyperlink",
          sheet: this.active_sheet,
          hyperlink: candidate,
        },
      ],
      "api",
    );
  }

  removeHyperlink(id: string): ApplyTransactionResult {
    return this.document.commit([{ op: "removeHyperlink", sheet: this.active_sheet, id }], "api");
  }

  getHyperlink(addr: CellAddress): CellHyperlink | null {
    return hyperlinkAt(this.store.getWorkbook(), addr);
  }

  activateHyperlink(addr: CellAddress): boolean {
    if (this.hyperlink_activation === "disabled") return false;
    const hyperlink = hyperlinkAt(this.store.getWorkbook(), addr);
    if (!hyperlink) return false;
    const target = resolveHyperlinkTarget(this.store.getWorkbook(), hyperlink.target);
    let is_prevented = false;
    const event = {
      address: { ...addr },
      hyperlink,
      target,
      get defaultPrevented() {
        return is_prevented;
      },
      preventDefault: () => {
        is_prevented = true;
      },
    };
    for (const listener of this.listeners["hyperlink-activate"]) listener(event);

    if (is_prevented || this.hyperlink_activation === "event-only") return true;
    if (target.kind === "external") {
      // `target` was revalidated above, so only an `http:`, `https:` or `mailto:` URL
      // reaches the browser; the new tab gets no handle back to this page.
      if (this.hyperlink_activation === "open") {
        this.host.ownerDocument.defaultView?.open(target.href, "_blank", "noopener,noreferrer");
      }
      return true;
    }

    // As in Excel, the link's cells are selected. `goToCell` selects the first
    // one, scrolled into view and in view rows, or nothing when its row is
    // hidden; a range is selected whole when the view shows its rows together.
    if (!this.goToCell(target.address) || hyperlink.target.kind !== "internal") return true;
    const { start, end } = hyperlink.target.range;
    const first = this.to_view_row(start.row);
    const last = this.to_view_row(end.row);
    if (
      (end.row !== start.row || end.col !== start.col) &&
      first !== null &&
      last !== null &&
      last - first === end.row - start.row
    ) {
      const sheet = target.address.sheet;
      this.setSelection({
        kind: "range",
        range: { sheet, start: { row: first, col: start.col }, end: { row: last, col: end.col } },
      });
    }
    return true;
  }

  setValidationRule(rule: DataValidationRule): ApplyTransactionResult {
    return this.document.commit(
      [{ op: "setValidationRule", sheet: this.active_sheet, rule: structuredClone(rule) }],
      "api",
    );
  }

  removeValidationRule(id: string): ApplyTransactionResult {
    return this.document.commit(
      [{ op: "removeValidationRule", sheet: this.active_sheet, id }],
      "api",
    );
  }

  setProtectedRange(protectedRange: ProtectedRange): ApplyTransactionResult {
    return this.document.commit(
      [
        {
          op: "setProtectedRange",
          sheet: this.active_sheet,
          protectedRange: structuredClone(protectedRange),
        },
      ],
      "api",
    );
  }

  removeProtectedRange(id: string): ApplyTransactionResult {
    return this.document.commit(
      [{ op: "removeProtectedRange", sheet: this.active_sheet, id }],
      "api",
    );
  }

  getPivots(sheet?: SheetId): PivotDefinition[] {
    return clonePivots(this.store.getWorkbook().sheets, sheet);
  }

  setPivot(pivot: PivotDefinition, sheet?: SheetId): ApplyTransactionResult {
    const owner = sheet ?? pivotOwner(this.store.getWorkbook().sheets, pivot.id)?.id;
    // Saved values do not match a definition the caller changed.
    const changed = withoutSavedOutput(structuredClone(pivot));
    return this.document.commit(
      [{ op: "setPivot", sheet: owner ?? this.active_sheet, pivot: changed }],
      "api",
    );
  }

  removePivot(id: string, sheet?: SheetId): ApplyTransactionResult {
    const owner = sheet ?? pivotOwner(this.store.getWorkbook().sheets, id)?.id ?? this.active_sheet;
    return this.document.commit([{ op: "removePivot", sheet: owner, id }], "api");
  }

  getPivotFields(sheet: SheetId, id: string): PivotSourceField[] {
    return storeEngine(this.store)?.getPivotFields(sheet, id) ?? [];
  }

  getPivotResult(sheet: SheetId, id: string): PivotResultView | null {
    const engine = storeEngine(this.store);
    if (engine) return engine.getPivotResult(sheet, id);

    // A custom store has no pivot engine; its definitions still read normally.
    const pivot = this.store
      .getWorkbook()
      .sheets.find((candidate) => candidate.id === sheet)
      ?.pivots?.find((candidate) => candidate.id === id);
    return pivot ? uncomputedPivotResult(sheet, pivot) : null;
  }

  getCharts(sheet: SheetId = this.active_sheet): readonly ChartDefinition[] {
    return structuredClone(this.sheet_by_id(sheet)?.charts ?? []);
  }

  setChart(chart: ChartDefinition, sheet: SheetId = this.active_sheet): ApplyTransactionResult {
    return this.document.commit([{ op: "setChart", sheet, chart: structuredClone(chart) }], "api");
  }

  removeChart(id: string, sheet?: SheetId): ApplyTransactionResult {
    const owner =
      sheet ??
      this.store
        .getWorkbook()
        .sheets.find((candidate) => candidate.charts?.some((chart) => chart.id === id))?.id ??
      this.active_sheet;
    return this.document.commit([{ op: "removeChart", sheet: owner, id }], "api");
  }

  getSlicers(sheet: SheetId = this.active_sheet): readonly SheetSlicer[] {
    return structuredClone(this.sheet_by_id(sheet)?.slicers ?? []);
  }

  setSlicer(slicer: SheetSlicer, sheet: SheetId = this.active_sheet): ApplyTransactionResult {
    return this.document.commit(
      [{ op: "setSlicer", sheet, slicer: structuredClone(slicer) }],
      "api",
    );
  }

  removeSlicer(id: string): ApplyTransactionResult {
    const owner =
      workbookSlicers(this.store.getWorkbook().sheets).find(({ slicer }) => slicer.id === id)
        ?.sheet ?? this.active_sheet;
    return this.document.commit([{ op: "removeSlicer", sheet: owner, id }], "api");
  }

  setSlicerSelection(id: string, selection: SlicerChoice | null): ApplyTransactionResult {
    const sheets = this.store.getWorkbook().sheets;
    const slicer = workbookSlicers(sheets).find((entry) => entry.slicer.id === id)?.slicer;
    if (!slicer) return this.document.commit([], "api");
    const problem = selection === null ? undefined : selectionProblem(slicer.kind, selection);
    if (problem) return this.refuse(problem);
    return this.document.commit(slicerSelectionOps(sheets, slicer, selection ?? undefined), "api");
  }

  selectChart(id: string | null, sheet: SheetId = this.active_sheet): void {
    if (id !== null && sheet !== this.active_sheet) this.setActiveSheet(sheet);
    // Charts on other sheets are never selected, so there is nothing to deselect there.
    if (sheet !== this.active_sheet) return;
    if (this.object_layer) this.object_layer.select(id);
    else this.pending_chart = id;
  }

  getSelectedChart(): ChartRef | null {
    if (this.object_layer) return this.object_layer.selected;
    return this.pending_chart === null
      ? null
      : { sheet: this.active_sheet, id: this.pending_chart };
  }

  getPictures(sheet: SheetId = this.active_sheet): readonly SheetPicture[] {
    return structuredClone(this.sheet_by_id(sheet)?.pictures ?? []);
  }

  setPicture(picture: SheetPicture, sheet: SheetId = this.active_sheet): ApplyTransactionResult {
    return this.document.commit(
      [{ op: "setPicture", sheet, picture: structuredClone(picture) }],
      "api",
    );
  }

  removePicture(id: string, sheet: SheetId = this.active_sheet): ApplyTransactionResult {
    return this.document.commit([{ op: "removePicture", sheet, id }], "api");
  }

  arrangePicture(
    id: string,
    to: "front" | "back",
    sheet: SheetId = this.active_sheet,
  ): ApplyTransactionResult {
    const pictures = this.sheet_by_id(sheet)?.pictures ?? [];
    const picture = pictures.find((entry) => entry.id === id);
    const index = to === "front" ? pictures.length - 1 : 0;
    // A picture already there, or none, is a change of nothing.
    const operations: DocumentOp[] =
      picture && pictures[index] !== picture ? [{ op: "setPicture", sheet, picture, index }] : [];
    return this.document.commit(operations, "api");
  }

  editPictureAltText(id?: string): void {
    if (this.read_only) return;
    const sheet = this.active_sheet;
    const target = id ?? this.getSelectedPicture()?.id;
    const picture = this.sheet_by_id(sheet)?.pictures?.find((entry) => entry.id === target);
    if (!picture) return;
    void this.open_dialog(import("./picture-alt-text.js"), async (module, host) => {
      const chosen = await module.altTextDialog(host, picture);
      // The picture may have changed or gone while the dialog was open.
      const current = this.sheet_by_id(sheet)?.pictures?.find((entry) => entry.id === picture.id);
      if (!chosen || !current || this.read_only) return null;
      const { altText: _alt_text, decorative: _decorative, ...rest } = current;
      const next: SheetPicture = {
        ...rest,
        ...(chosen.altText ? { altText: chosen.altText } : {}),
        ...(chosen.decorative ? { decorative: true } : {}),
      };
      return this.setPicture(next, sheet);
    });
  }

  async insertPicture(
    source: Blob | ArrayBuffer | Uint8Array,
    options: InsertPictureOptions = {},
  ): Promise<InsertPictureResult> {
    // A chunk of its own: a grid that never inserts a picture never downloads the checks.
    const pictures = await import("./picture-import.js");
    const focus = this.selection.focusCell;
    const at = options.at ??
      (focus && { sheet: this.active_sheet, row: this.to_data_row(focus.row), col: focus.col }) ??
      this.hidden_active ?? { sheet: this.active_sheet, row: 0, col: 0 };
    // `theme` is scaled by the zoom, as the scroller's box is.
    const visible = {
      width: (this.scroller.clientWidth - this.theme.rowHeaderWidth) / this.zoom,
      height: (this.scroller.clientHeight - this.theme.headerHeight) / this.zoom,
    };
    const { media, picture } = await pictures.planPictureInsert(source, {
      ...options,
      at,
      pictures: this.sheet_by_id(at.sheet)?.pictures,
      visible,
    });
    const result = this.document.commit(
      [
        { op: "addMedia", media },
        { op: "setPicture", sheet: at.sheet, picture },
      ],
      "api",
    );
    if (result.status === "applied" && at.sheet === this.active_sheet) {
      this.selectPicture(picture.id);
    }
    return { ...result, picture: { sheet: at.sheet, id: picture.id } };
  }

  selectPicture(id: string | null, sheet: SheetId = this.active_sheet): void {
    if (id !== null && sheet !== this.active_sheet) this.setActiveSheet(sheet);
    // Pictures on other sheets are never selected, so there is nothing to deselect there.
    if (sheet !== this.active_sheet) return;
    if (this.object_layer) this.object_layer.selectPicture(id);
    else {
      this.pending_picture = id;
      if (id !== null) this.load_lazy_ui(objectLayerModule);
    }
  }

  getSelectedPicture(): PictureRef | null {
    if (this.object_layer) return this.object_layer.selectedPicture;
    return this.pending_picture === null
      ? null
      : { sheet: this.active_sheet, id: this.pending_picture };
  }

  openPanel(panel: GridPanel | null): void {
    if (this.lifetime.closed) return;
    const was_open = this.side_panels.active;
    const had_focus = this.panel_host.contains(document.activeElement);
    this.side_panels.close();
    this.open_side_panel = panel;

    const is_open = panel !== null;
    // The panel focuses its first control while it mounts; a hidden host
    // refuses focus. The host takes its width first: a focus in a host still
    // shrunk to its content would scroll the body and leave it scrolled.
    this.panel_host.hidden = !is_open;
    // A panel that replaces another opens at its own remembered width.
    let width_changed = false;
    if (panel) {
      const old_width = was_open ? this.panel_width.value : 0;
      this.panel_width.select(panel.title);
      width_changed = was_open && this.panel_width.value !== old_width;
    }
    if (is_open !== was_open || width_changed) {
      this.place_panel();
      this.sync_sizer();
      this.render();
    }
    if (panel) {
      const scope = this.side_panels.next();
      scope.add(
        mountSidePanel(
          this.panel_host,
          panel,
          this.panel_width,
          () => this.openPanel(null),
          this.config?.icons,
        ),
      );
    }
    // Escape and the close button leave focus in a removed panel; give it back to the grid.
    if (!is_open && had_focus) this.host.focus();
    // Toggles that show a panel (PivotTable Analyze › Field List) read the
    // open panel, so the ribbon refreshes them as it does after a selection.
    this.queue_command_state_change();
  }

  /** The built-in key that also works while a cell is edited: Insert Function. */
  private run_edit_key(event: KeyboardEvent): boolean {
    if (this.keymap.action(event) !== "insertFunction") return false;

    event.preventDefault();
    this.actions.insertFunction();
    return true;
  }

  /**
   * Dock the open panel at its width and give the cells the rest. On a grid
   * too narrow to share, the panel covers it and the cells keep their width.
   */
  private place_panel(): void {
    const covers = !this.panel_host.hidden && this.panel_width.covers;
    const width = this.panel_host.hidden || covers ? 0 : this.panel_width.value;
    this.panel_host.style.width = covers ? "100%" : `${width}px`;
    this.viewport_el.style.right = `${width}px`;
  }

  setProtectionResolver(resolver: ProtectionResolver | undefined, mode?: MutationPolicyMode): void {
    this.store.setProtectionResolver?.(resolver, mode);
    this.has_protection_resolver = resolver !== undefined;
  }

  setNote(addr: CellAddress, text: string | null): ApplyTransactionResult {
    return this.document.commit([{ op: "setNote", addr: { ...addr }, text: text || null }], "api");
  }

  getNote(addr: CellAddress): string | null {
    return this.note_at(addr)?.text ?? null;
  }

  private note_at(addr: CellAddress): CellNote | null {
    return shownObject(this.sheet_by_id(addr.sheet), "note", cellA1(addr.row, addr.col)) ?? null;
  }

  private materialize_virtual_columns(patches: DocumentOp[]): DocumentOp[] {
    // A write is measured against the width its sheet has when it runs, so
    // column inserts and deletes earlier in the batch count. Undoing a
    // trailing column delete restores cells right after re-adding the columns.
    const width_by_sheet = new Map<SheetId, number>();
    const missing_by_sheet = new Map<SheetId, number>();
    const width_of = (sheet_id: SheetId): number | null => {
      const width = width_by_sheet.get(sheet_id);
      if (width !== undefined) return width;

      const stored = this.store.getWorkbook().sheets.find((sheet) => sheet.id === sheet_id);
      if (!stored) return null;
      width_by_sheet.set(sheet_id, stored.columns.length);
      return stored.columns.length;
    };

    for (const patch of patches) {
      if (patch.op === "addColumns" || patch.op === "removeColumns") {
        const width = width_of(patch.sheet);
        if (width !== null) {
          const delta = patch.op === "addColumns" ? patch.columns.length : -patch.count;
          width_by_sheet.set(patch.sheet, width + delta);
        }
        continue;
      }
      const reach = patchColumnReach(patch);
      if (reach === null) continue;

      const width = width_of(reach.sheet);
      if (width === null) continue;
      const missing = Math.max(missing_by_sheet.get(reach.sheet) ?? 0, reach.col + 1 - width);
      missing_by_sheet.set(reach.sheet, missing);
    }

    const additions: DocumentOp[] = [];
    for (const [sheet_id, missing] of missing_by_sheet) {
      const stored = this.store.getWorkbook().sheets.find((sheet) => sheet.id === sheet_id);
      if (!stored || missing <= 0) continue;
      additions.push(addBlankColumns(stored, stored.columns.length, missing));
    }
    return additions.length > 0 ? [...additions, ...patches] : patches;
  }

  /**
   * The rows and columns that let each pivot `applied` set place its whole
   * output, up to Excel's sheet limits. A data grid's size comes from its
   * data, and a dashboard has no cells, so neither grows.
   */
  private fit_pivot_outputs(applied: readonly DocumentOp[]): DocumentOp[] {
    if (this.presentation === "data-grid") return [];
    const engine = storeEngine(this.store);
    if (!engine) return [];
    const sheets = new Set<SheetId>();
    for (const patch of applied) if (patch.op === "setPivot") sheets.add(patch.sheet);

    const growth: DocumentOp[] = [];
    for (const sheet_id of sheets) {
      const stored = this.store.getWorkbook().sheets.find((sheet) => sheet.id === sheet_id);
      if (!stored || isDashboard(stored)) continue;
      const extent = engine.pivotExtent(sheet_id);
      const rows = Math.min(extent.rows, EXCEL_ROWS) - stored.rowCount;
      if (rows > 0) growth.push(addBlankRows(stored, stored.rowCount, rows));
      const cols = Math.min(extent.cols, EXCEL_COLUMNS) - stored.columns.length;
      if (cols > 0) growth.push(addBlankColumns(stored, stored.columns.length, cols));
    }
    return growth;
  }

  /**
   * The view rows of the selected rectangle that holds the active cell. A
   * whole-column selection gives only the active cell's row, so a row command
   * never runs over the entire sheet.
   */
  private selected_rows(): { first: number; count: number } | null {
    const rect = this.active_selection_rect();
    const focus = this.selection.focusCell;
    if (!rect || !focus) return null;
    const count = rect.r1 - rect.r0 + 1;
    if (count === this.sheet().rowCount && count > 1) return { first: focus.row, count: 1 };
    return { first: rect.r0, count };
  }

  /** The columns of the selected rectangle that holds the active cell; a whole row gives the active column. */
  private selected_columns(): { first: number; count: number } | null {
    const rect = this.active_selection_rect();
    const focus = this.selection.focusCell;
    if (!rect || !focus) return null;
    const count = rect.c1 - rect.c0 + 1;
    if (count === this.sheet().columns.length && count > 1) return { first: focus.col, count: 1 };
    return { first: rect.c0, count };
  }

  private active_selection_rect(): SelRect | null {
    const focus = this.selection.focusCell;
    if (!focus) return null;
    let found: SelRect | null = null;
    this.selection.forEachRect((rect) => {
      if (
        rect.r0 <= focus.row &&
        focus.row <= rect.r1 &&
        rect.c0 <= focus.col &&
        focus.col <= rect.c1
      )
        found = rect;
    });
    return found;
  }

  private build_actions(): GridActions {
    const default_font_size = (): number =>
      pixelsToPoints(fontShorthandParts(this.content_theme.font).px ?? DEFAULT_FONT_SIZE);
    const set_font_size = (size: number): void => this.style_actions.applyStyle({ font: { size } });

    return {
      toggleBold: () => this.style_actions.toggleStyle("bold"),
      toggleItalic: () => this.style_actions.toggleStyle("italic"),
      toggleUnderline: () => this.style_actions.toggleStyle("underline"),
      toggleStrikethrough: () => this.style_actions.toggleStyle("strikethrough"),
      setAlign: (align) => this.style_actions.applyStyle({ alignment: { horizontal: align } }),
      setTextColor: (color) =>
        this.style_actions.applyStyle({ font: { color: color ?? { automatic: true } } }),
      // Excel's Fill Color and No Fill replace a pattern or a gradient with the plain fill.
      setFillColor: (color) =>
        this.style_actions.applyStyle({ fill: color === null ? { none: true } : { solid: color } }),
      // A cell always has a font, so the default one is written by its name and size.
      setFontFamily: (family) => {
        const name = family ?? fontShorthandParts(this.content_theme.font).family;
        this.style_actions.applyStyle({ font: { name } });
      },
      setFontSize: (size) => set_font_size(size ?? default_font_size()),
      stepFontSize: (direction) => {
        const pixels = this.getFocusCellStyle().fontSize;
        const current = pixels === undefined ? default_font_size() : pixelsToPoints(pixels);
        set_font_size(steppedFontSize(current, direction));
      },
      setVerticalAlign: (align) =>
        this.style_actions.applyStyle({ alignment: { vertical: align } }),
      stepIndent: (direction) => {
        const { indent = 0, align } = this.getFocusCellStyle();
        const next = indent + direction;
        if (next < 0 || next > MAX_CELL_INDENT) return;

        // Excel's Increase Indent keeps Right and Distributed (Indent) and
        // makes every other alignment Left (Indent).
        const keeps_align = direction < 0 || align === "right" || align === "distributed";
        this.style_actions.applyStyle({
          alignment: keeps_align ? { indent: next } : { indent: next, horizontal: "left" },
        });
      },
      setTextRotation: (rotation) =>
        this.style_actions.applyStyle({ alignment: { rotation: rotation ?? { degrees: 0 } } }),
      toggleWrap: () =>
        this.style_actions.applyStyle({ alignment: { wrapText: !this.getFocusCellStyle().wrap } }),
      setNumberFormat: (code) =>
        code === null
          ? this.style_actions.restoreNumberFormats()
          : this.style_actions.applyStyle({ numberFormat: { code } }),
      stepDecimals: (direction) => {
        const focus = this.selection.focusCell;
        if (!focus) return;
        const column = this.sheet().columns[focus.col];
        const value = this.store.getCell({
          sheet: this.active_sheet,
          row: this.to_data_row(focus.row),
          col: focus.col,
        }).resolved;

        const number_format = stepNumberFormatDecimals(
          this.getFocusCellStyle().numberFormat,
          direction,
          typeof value === "number" ? value : undefined,
          column?.numberLocale,
        );
        if (number_format === undefined) return;

        this.style_actions.applyStyle({ numberFormat: { code: number_format } });
      },
      setBorders: (preset) => this.style_actions.setBorders(preset),
      mergeAndCenter: (options) => this.merge_cells(true, options),
      clearAll: () => this.style_actions.clearAll(),
      autoSum: () => this.auto_sum(),
      find: () => this.open_find_bar(),
      freezePanes: () => {
        // Over a split, Freeze Panes freezes at the split, as in Excel.
        const cell =
          this.geometry.split() && this.split_bars
            ? this.split_bars.freezeCell()
            : this.selection.focusCell;
        if (cell) this.setFrozen(cell.row, cell.col);
      },
      toggleSplit: () => this.toggle_split(),
      toggleBorder: () => this.style_actions.toggleBorder(),
      clearFormat: () => this.style_actions.applyStyle(null),
      merge: (options) => this.merge_cells(false, options),
      unmerge: () => this.style_actions.unmergeSelection(),
      sort: (ascending) => {
        const focus = this.selection.focusCell;
        if (!focus) return;
        // Excel tells why a sort it refuses, such as one over merged cells of different sizes, did nothing.
        const result = this.sortBy(focus.col, ascending);
        if (result.status === "rejected") this.alert("Sort", result.issues[0]?.message ?? "");
      },
      sortView: (ascending) => {
        const f = this.selection.focusCell;
        if (f) this.setViewSort([{ col: f.col, ascending }]);
      },
      customSort: () => this.custom_sort(),
      // As in Excel, row and column commands act on every row or column of the
      // selection, not only the active cell's.
      insertRowAbove: () => {
        const rows = this.selected_rows();
        if (rows) this.insertRows(this.to_data_row(rows.first), rows.count);
      },
      insertRowBelow: () => {
        const rows = this.selected_rows();
        if (rows) this.insertRows(this.to_data_row(rows.first + rows.count - 1) + 1, rows.count);
      },
      deleteRow: () => {
        const rows = this.selected_rows();
        if (!rows) return;
        const data_rows = Array.from({ length: rows.count }, (_, index) =>
          this.to_data_row(rows.first + index),
        );
        const first = data_rows[0] ?? 0;
        if (data_rows.every((row, index) => row === first + index)) {
          this.removeRows(first, rows.count);
        } else {
          // A sorted view can scatter the selected rows; remove the lowest first.
          for (const row of data_rows.sort((left, right) => right - left)) this.removeRows(row);
        }
      },
      insertColumnLeft: () => {
        const cols = this.selected_columns();
        if (cols) this.insertColumns(cols.first, cols.count);
      },
      insertColumnRight: () => {
        const cols = this.selected_columns();
        if (cols) this.insertColumns(cols.first + cols.count, cols.count);
      },
      deleteColumn: () => {
        const cols = this.selected_columns();
        if (cols) this.removeColumns(cols.first, cols.count);
      },
      moveRowUp: () => moveSelected(this.move_lines(), "rows", -1),
      moveRowDown: () => moveSelected(this.move_lines(), "rows", 1),
      moveColumnLeft: () => moveSelected(this.move_lines(), "columns", this.geometry.layoutDx(-1)),
      moveColumnRight: () => moveSelected(this.move_lines(), "columns", this.geometry.layoutDx(1)),
      insertCells: (options) => insertOrDelete(this.cell_commands(), true, options),
      deleteCells: (options) => insertOrDelete(this.cell_commands(), false, options),
      formatCells: (format) => formatCells(this.cell_commands(), format),
      dataValidation: () => this.data_validation(),
      createTable: (options) => this.create_table(options?.style),
      hideRows: (rows) => {
        const span = this.selected_rows();
        const targets =
          rows ??
          (span
            ? Array.from({ length: span.count }, (_, index) => this.to_data_row(span.first + index))
            : []);
        this.hideRows(targets);
      },
      showRows: (rows) => this.showRows(rows),
      autoFitRows: () => {
        const rows = this.selected_rows();
        if (!rows) return;
        // `autoFitRows` takes view rows, the same space as the selection.
        this.autoFitRows({
          sheet: this.active_sheet,
          start: { row: rows.first, col: 0 },
          end: {
            row: rows.first + rows.count - 1,
            col: Math.max(0, this.sheet().columns.length - 1),
          },
        });
      },
      hideColumns: (cols) => {
        const span = this.selected_columns();
        this.hideColumns(
          cols ??
            (span ? Array.from({ length: span.count }, (_, index) => span.first + index) : []),
        );
      },
      showColumns: (cols) => this.showColumns(cols),
      autoFitColumns: (cols) => this.autoFitColumns(cols),
      clearFilter: (col) => {
        const target = col ?? this.selection.focusCell?.col;
        if (target !== undefined) clearColumnFilter(this.auto_filter(), target);
      },
      toggleAutoFilter: () => toggleAutoFilter(this.auto_filter()),
      clearFilters: () => clearFilters(this.auto_filter()),
      reapplyFilter: () => reapplyFilter(this.auto_filter()),
      filterBySelection: () => filterBySelection(this.auto_filter()),
      copy: () => this.copy_selection(false),
      cut: () => this.copy_selection(true),
      paste: () => this.clipboard.paste(),
      insertPictures: () => this.pick_pictures(),
      pasteValues: () => this.clipboard.pasteValues(),
      pasteSpecial: (options) => this.clipboard.pasteSpecial(options),
      pasteVisibleRows: () => this.clipboard.pasteShownRows(),
      clearContents: () => this.clear_selection(),
      downloadCsv: (filename) => this.export_file("csv", filename ?? "sheetwrite.csv"),
      exportXlsx: (filename) => this.export_file("xlsx", filename ?? "sheetwrite.xlsx"),
      importXlsx: async () => {
        // File selection is optional chrome, not part of initial grid delivery.
        const { pickXlsxWorkbook: pick_xlsx_workbook } = await import("./workbook-io.js");
        await pick_xlsx_workbook(this, this.host, this.lifetime);
      },
      importCsv: async () => {
        const { pickCsvFile: pick_csv_file } = await import("./workbook-io.js");
        await pick_csv_file(this, this.host, this.lifetime);
      },
      versionHistory: () => this.historyCommand?.("open"),
      // The dashboard chunk names and adds the sheet; first paint carries only this call.
      newDashboard: () =>
        this.load_command(import("./dashboard/dashboard-layout.js"), (m) => {
          if (!this.lifetime.closed) m.newDashboard(this);
        }),
      saveVersion: () => {
        if (!this.read_only) this.historyCommand?.("save");
      },
      insertFunction: () => {
        // Noted at the press: the user can move on while the code loads.
        const cell = this.getActiveCellInput()?.address;
        if (this.read_only || cell === undefined) return;

        void import("./insert-function.js").then(({ insertFunction: run }) => {
          if (!this.lifetime.closed) return run(this, cell);
        });
      },
      editNote: () => {
        // Same gate as the cell editor: do not open an editor whose save must fail.
        const focus = this.selection.focusCell;
        if (this.read_only || !focus) return;

        const cell = this.note_cell(focus.row, focus.col);
        this.scrollToCell({ sheet: this.active_sheet, row: cell.row, col: cell.col });
        this.with_notes((notes) => notes.edit(cell));
      },
      deleteNote: () => {
        const focus = this.selection.focusCell;
        if (this.read_only || !focus) return;

        const { address } = this.note_cell(focus.row, focus.col);
        if (this.getNote(address) !== null) {
          this.refused_edit.explain(this.setNote(address, null));
        }
      },
      previousNote: () => this.step_note(-1),
      nextNote: () => this.step_note(1),
      showHideNote: () => {
        const focus = this.selection.focusCell;
        if (this.read_only || !focus) return;

        const { address } = this.note_cell(focus.row, focus.col);
        const note = this.note_at(address);
        if (note === null) return;
        // Saved in the workbook, as Excel saves a note's visibility.
        this.document.commit(
          [
            {
              op: "setNote",
              addr: { ...address },
              text: note.text,
              visible: note.visible !== true,
            },
          ],
          "api",
        );
      },
      showAllNotes: () => {
        this.with_notes((notes) => {
          notes.toggleAllShown();
          this.emit_command_state_change();
        });
      },
      sheetRightToLeft: () => this.set_right_to_left(!this.geometry.rightToLeft),
      pickFromList: () => {
        const focus = this.selection.focusCell;
        if (focus) this.interactions.pickFromList(focus.row, focus.col);
      },
      showPivotFields: () => {
        // The field list edits the pivot, so a read-only grid does not open it.
        if (this.read_only) return;

        pivotUiOf(this)?.showFields();
      },
      undo: () => this.undo(),
      redo: () => this.redo(),
    };
  }

  getFocusCellStyle(): PaintedStyle {
    const focus = this.selection.focusCell;
    if (!focus) return PLAIN_LOOK;
    const anchor = this.merges.anchorCell(focus.row, focus.col);
    return shownLook(this.store, {
      sheet: this.active_sheet,
      row: anchor.dataRow,
      col: anchor.col,
    });
  }

  async summarizeSelection(signal?: AbortSignal): Promise<SelectionSummary | null> {
    signal?.throwIfAborted();
    // A destroyed grid has freed its store: the call rejects with the grid's abort reason.
    this.lifetime.signal.throwIfAborted();
    if (this.selection.isEmpty) return null;

    // Summaries are independent, but none may read a replaced document.
    const run = (this.document_operations ??= new ScopeSlot(this.lifetime)).current().child();
    signal?.addEventListener("abort", () => run.close(signal.reason), {
      once: true,
      signal: run.signal,
    });
    const rects: SelRect[] = [];
    this.selection.forEachRect((rect) => rects.push({ ...rect }));
    const sheet = this.active_sheet;
    const column_count = this.sheet().columns.length;
    try {
      // Summary scans are cold work; do not add them to initial grid delivery.
      const { summarizeRects: summarize_rects } = await import("./selection-summary.js");
      return await summarize_rects(this.store, sheet, column_count, rects, run);
    } finally {
      run.close();
    }
  }

  private auto_sum(): void {
    const focus = this.selection.focusCell;
    if (this.read_only || !focus) return;

    const row = this.to_data_row(focus.row);
    const col = focus.col;
    const chunk_cells = 4_096;

    const numeric_start = (vertical: boolean): number => {
      let end = vertical ? row : col;
      const origin = end;
      while (end > 0) {
        const start = Math.max(0, end - chunk_cells);
        const columns = vertical
          ? [col]
          : Array.from({ length: end - start }, (_, index) => start + index);
        const window = this.store.getDataWindow?.(
          this.active_sheet,
          vertical ? { start, end } : { start: row, end: row + 1 },
          columns,
        );

        let values: ArrayLike<CellScalar>;
        if (window) values = window.values;
        else {
          const coordinates =
            columns.length === 1 && vertical
              ? Array.from({ length: end - start }, (_, index) => ({ row: start + index, col }))
              : columns.map((column) => ({ row, col: column }));

          const engine = storeEngine(this.store);
          // Custom stores without canonical windows retain their scalar data-address contract.
          const cells = engine
            ? engine.captureResolvedCells(this.active_sheet, coordinates)
            : coordinates.map((coordinate) =>
                this.store.getCell({ sheet: this.active_sheet, ...coordinate }),
              );
          values = cells.map((cell) => cell.resolved);
        }

        for (let index = values.length - 1; index >= 0; index--) {
          if (typeof values[index] !== "number") return start + index + 1;
        }

        end = start;
      }

      return origin === 0 ? origin : end;
    };

    const first_row = numeric_start(true);
    const vertical = first_row < row;
    const first_col = vertical ? col : numeric_start(false);
    if (!vertical && first_col === col) return;
    const start = `${colToA1(first_col)}${(vertical ? first_row : row) + 1}`;
    const end = `${colToA1(vertical ? col : col - 1)}${(vertical ? row - 1 : row) + 1}`;
    this.document.commit(
      [
        {
          op: "set",
          addr: { sheet: this.active_sheet, row, col },
          value: { kind: "formula", src: `=SUM(${start}:${end})` },
        },
      ],
      "edit-enter",
    );
  }

  getCommandState(command: GridCommandName): GridCommandState {
    const summary = COMMAND_STATE_ACTIVITY_COMMANDS.includes(command)
      ? this.formatting_summary()
      : undefined;
    return this.resolve_command_state(command, summary);
  }

  private resolve_command_state(
    command: GridCommandName,
    summary?: Readonly<Partial<Record<GridCommandName, number>>>,
  ): GridCommandState {
    if (command === "undo") {
      return {
        disabled: this.read_only || !this.document.canUndo,
        activity: "inactive",
      };
    }
    if (command === "redo") {
      return {
        disabled: this.read_only || !this.document.canRedo,
        activity: "inactive",
      };
    }
    if (command === "versionHistory" || command === "saveVersion") {
      return {
        disabled: !this.historyCommand || (command === "saveVersion" && this.read_only),
        activity: "inactive",
      };
    }
    if (command === "filter") {
      return {
        disabled:
          this.read_only ||
          isDashboard(this.sheet()) ||
          selectionStraddlesTable(this.sheet(), this.auto_filter().selectedRange()),
        activity: this.sheet().autoFilter ? "active" : "inactive",
      };
    }
    if (command === "showHideNote") {
      const focus = this.selection.focusCell;
      const note = focus ? this.note_at(this.note_cell(focus.row, focus.col).address) : null;
      // As in Excel, Show/Hide Note greys out on a cell without a note.
      return {
        disabled: this.read_only || note === null,
        activity: note?.visible === true ? "active" : "inactive",
      };
    }
    if (command === "showAllNotes") {
      return { disabled: false, activity: this.notes?.allShown ? "active" : "inactive" };
    }
    if (command === "sheetRightToLeft") {
      return {
        disabled: isDashboard(this.sheet()),
        activity: this.geometry.rightToLeft ? "active" : "inactive",
      };
    }
    // Split is view state, so a read-only grid splits too, as Excel does.
    if (command === "split") {
      return {
        disabled: isDashboard(this.sheet()),
        activity: this.geometry.split() ? "active" : "inactive",
      };
    }
    if (command === "importXlsx" || command === "importCsv") {
      return {
        disabled:
          this.read_only ||
          !this.owns_store ||
          this.has_datasource ||
          hasGridTransactionAdmission(this),
        activity: "inactive",
      };
    }

    const selection_required =
      is_formatting_command(command) ||
      command === "merge" ||
      command === "unmerge" ||
      command === "sortAsc" ||
      command === "sortDesc";
    const disabled =
      (selection_required && this.selection.isEmpty) ||
      (this.read_only && command !== "downloadCsv" && command !== "exportXlsx");
    const activity = summary?.[command] ?? 0;
    return {
      disabled,
      activity:
        activity === ACTIVITY_MIXED ? "mixed" : activity === ACTIVITY_ON ? "active" : "inactive",
    };
  }

  private formatting_summary(): Readonly<Partial<Record<GridCommandName, number>>> {
    const summary: Partial<Record<GridCommandName, number>> = {};
    for (const command of COMMAND_STATE_ACTIVITY_COMMANDS) summary[command] = 0;

    // A stopped engine cannot answer style reads; a read-only grid needs none.
    if (this.selection.isEmpty || this.engine_failure) return summary;

    const columns = this.sheet().columns;
    const rects: SelRect[] = [];
    let cell_count = 0;
    this.selection.forEachRect((rect) => {
      const last_col = Math.min(rect.c1, columns.length - 1);
      if (last_col < rect.c0) return;
      cell_count += (rect.r1 - rect.r0 + 1) * (last_col - rect.c0 + 1);
      rects.push(rect);
    });

    if (cell_count > COMMAND_STATE_CELL_LIMIT) {
      for (const command of COMMAND_STATE_ACTIVITY_COMMANDS) summary[command] = ACTIVITY_MIXED;
      return summary;
    }

    const add = (look: PaintedStyle): void => {
      for (const command of COMMAND_STATE_ACTIVITY_COMMANDS) {
        const bit = formatting_command_active(command, look) ? ACTIVITY_ON : ACTIVITY_OFF;
        summary[command] = (summary[command] ?? 0) | bit;
      }
    };
    const engine = storeEngine(this.store);
    const sheet = this.active_sheet;

    // Without a view, a selected row is its data row, and a sheet that is not
    // paged has every cell loaded: each rectangle reads only its distinct
    // styles, once per run of columns that share a column style.
    if (engine && !engine.hasView(sheet) && !engine.isPaged(sheet)) {
      for (const rect of rects) {
        const last_col = Math.min(rect.c1, columns.length - 1);
        for (let first = rect.c0; first <= last_col;) {
          const column = columns[first]!;
          let end = first;
          while (end < last_col && columnsLookAlike(columns[end + 1]!, column)) end++;
          engine.rangeLooks(sheet, rect.r0, first, rect.r1, end).forEach(add);
          first = end + 1;
        }
      }
      return summary;
    }

    for (const rect of rects) {
      const last_col = Math.min(rect.c1, columns.length - 1);
      const cols = Array.from({ length: last_col - rect.c0 + 1 }, (_, index) => rect.c0 + index);
      for (const { start, end } of dataRanges(this.style_deps, rect)) {
        const rows = { start: start.row, end: end.row + 1 };
        const { styles, styleIds: places } = readDataWindow(this.store, sheet, rows, cols);
        for (const place of new Set(places)) add(styles[place] ?? PLAIN_LOOK);
      }
    }

    return summary;
  }

  private command_state_snapshot(): Readonly<Record<GridCommandName, GridCommandState>> {
    const summary = this.formatting_summary();
    const states = {} as Record<GridCommandName, GridCommandState>;
    for (const command of GRID_COMMANDS) {
      states[command] = this.resolve_command_state(command, summary);
    }
    return states;
  }

  private emit_command_state_change(): void {
    this.command_state_queued = false;
    this.command_state_generation += 1;
    if (this.lifetime.closed || this.listeners["command-state-change"].size === 0) return;
    const event = { states: this.command_state_snapshot() };
    for (const listener of this.listeners["command-state-change"]) listener(event);
  }

  private queue_command_state_change(): void {
    if (this.command_state_queued || this.lifetime.closed) return;
    this.command_state_queued = true;
    const generation = ++this.command_state_generation;
    queueMicrotask(() => {
      if (!this.command_state_queued || generation !== this.command_state_generation) return;
      this.emit_command_state_change();
    });
  }

  on<E extends keyof GridEvents>(evt: E, fn: (e: GridEvents[E]) => void): () => void {
    this.listeners[evt].add(fn);
    return () => this.listeners[evt].delete(fn);
  }

  refresh(): void {
    this.datasource_controller.retryFailed();
    this.read_windows.invalidate();
    this.render();
  }

  aggregate(col: number, op: AggregateOp): number {
    return this.loadable ? this.loadable.aggregate(this.active_sheet, col, op) : 0;
  }

  sortBy(col: number, ascending = true): ApplyTransactionResult {
    return this.quick_sort(col, ascending);
  }

  filterBy(col: number, needle: string): void {
    this.setColumnFilter(col, { kind: "contains", text: needle });
  }

  clearView(): void {
    const patch = clearViewPatch(this.sheet());
    if (patch) this.document.commit([patch], "structure");
  }

  setViewSort(keys: readonly SortKey[]): ApplyTransactionResult {
    return this.document.commit([viewSortPatch(this.active_sheet, keys)], "structure");
  }

  sortRange(
    range: Range,
    keys: readonly SortKey[],
    options: { hasHeader?: boolean } = {},
  ): ApplyTransactionResult {
    const engine = storeEngine(this.store);
    const unloaded = engine?.loads.within(range);
    if (unloaded) return this.document.refuseUnloaded(unloadedCellsIssue(unloaded, 0), "sort");

    const plan: SortRangePlan = engine
      ? engine.sortRangePlan(range, keys, options.hasHeader ?? false)
      : { kind: "refused", message: "This grid's store can't sort a range." };
    if (plan.kind === "unchanged") {
      return { status: "noop", epoch: this.store_epoch, reason: "empty" };
    }
    if (plan.kind === "refused") return this.refuse(plan.message);

    return this.document.commit(plan.operations, "sort");
  }

  private refuse(message: string): ApplyTransactionResult {
    const issue: MutationIssue = {
      kind: "invalid-operation",
      severity: "error",
      operationIndex: 0,
      message,
    };
    for (const fn of this.listeners["mutation-rejected"]) fn({ issues: [issue] });
    return { status: "rejected", epoch: this.store_epoch, issues: [issue] };
  }

  /**
   * Excel's quick sort: sort the table body that holds the focus cell, or
   * else the selected range, or else the current region around the focus.
   */
  private quick_sort(col: number, ascending: boolean): ApplyTransactionResult {
    const focus = this.selection.focusCell;
    const addr = {
      sheet: this.active_sheet,
      row: focus ? this.to_data_row(focus.row) : 0,
      col,
    };
    const target = this.quick_sort_target(addr);
    if (!target) return { status: "noop", epoch: this.store_epoch, reason: "empty" };

    return this.sortRange(target.range, [{ col, ascending }], { hasHeader: target.hasHeader });
  }

  private quick_sort_target(addr: CellAddress): { range: Range; hasHeader: boolean } | null {
    const table = this.sheet().tables?.find((candidate) => range_holds(candidate.range, addr));
    if (table) {
      const { range } = table;
      const start = { row: range.start.row + (table.headerRow ? 1 : 0), col: range.start.col };
      const end = { row: range.end.row - (table.totalsRow ? 1 : 0), col: range.end.col };
      return { range: { sheet: range.sheet, start, end }, hasHeader: false };
    }

    const range = this.selected_sort_range() ?? currentRegion(this.store, addr);
    if (!range || !range_holds(range, addr)) return null;

    return { range, hasHeader: looksLikeHeader(this.store, range) };
  }

  /**
   * The selected rectangle in data rows, when one rectangle of more than one
   * cell is selected and the rows show in data order. A view sort or filter
   * scatters the data rows of a view rectangle, so it gives `null`.
   */
  private selected_sort_range(): Range | null {
    const rects: SelRect[] = [];
    this.selection.forEachRect((rect) => rects.push(rect));
    const [rect] = rects;
    if (rects.length !== 1 || !rect || this.loadable?.hasView(this.active_sheet)) return null;
    if (rect.r0 === rect.r1 && rect.c0 === rect.c1) return null;

    return {
      sheet: this.active_sheet,
      start: { row: rect.r0, col: rect.c0 },
      end: { row: rect.r1, col: rect.c1 },
    };
  }

  setColumnFilter(col: number, filter: ColumnFilter | null): void {
    const patch = columnFilterPatch(this.sheet(), col, filter);
    if (patch) this.document.commit([patch], "structure");
  }

  setAutoFilter(range: Range | null): ApplyTransactionResult {
    const patch = autoFilterPatch(this.sheet(), range);
    if (!patch) return { status: "noop", epoch: this.store_epoch, reason: "empty" };
    return this.document.commit([patch], "structure");
  }

  getAutoFilter(): AutoFilter | null {
    const auto_filter = this.sheet().autoFilter;
    return auto_filter ? structuredClone(auto_filter) : null;
  }

  reapplyFilter(): ApplyTransactionResult {
    const patch = reapplyFilterPatch(this.sheet());
    if (!patch) return { status: "noop", epoch: this.store_epoch, reason: "empty" };
    return this.document.commit([patch], "structure");
  }

  getColumnFilters(): ReadonlyMap<number, ColumnFilter> {
    return new Map(this.sheet().filters ?? this.loadable?.columnFilters(this.active_sheet) ?? []);
  }

  distinctValues(col: number, limit = DEFAULT_DISTINCT_VALUES_LIMIT): CellScalar[] {
    return this.loadable?.distinctValues(this.active_sheet, col, limit) ?? [];
  }

  hideRows(rows: readonly number[]): void {
    this.document.commit(rowVisibilityPatches(this.sheet(), rows, true), "structure");
  }

  showRows(rows?: readonly number[]): void {
    const sheet = this.sheet();
    const patches = rowVisibilityPatches(sheet, rows ?? [...(sheet.hiddenRows ?? [])], false);
    this.document.commit(patches, "structure");
  }

  hiddenRows(): readonly number[] {
    return [...(this.sheet().hiddenRows ?? [])].sort((a, b) => a - b);
  }

  getSelectedRows(sheet?: SheetId): number[] {
    return this.row_selection?.selectedRows(sheet) ?? [];
  }

  setSelectedRows(rows: readonly number[], sheet?: SheetId): void {
    this.row_selection?.setSelectedRows(rows, sheet);
  }

  selectAllRows(options?: { visibleOnly?: boolean }): void {
    this.row_selection?.selectAllRows(options);
  }

  clearRowSelection(): void {
    this.row_selection?.clear();
  }

  canPasteVisibleRows(): boolean {
    return this.clipboard.canPasteShownRows;
  }

  sheetRowOf(viewRow: number): number | null {
    if (!Number.isInteger(viewRow) || viewRow < 0 || viewRow >= this.geometry.rowCount) {
      return null;
    }
    return this.to_data_row(viewRow);
  }

  viewRowOf(sheetRow: number): number | null {
    if (!Number.isInteger(sheetRow) || sheetRow < 0 || sheetRow >= this.sheet().rowCount) {
      return null;
    }
    return this.to_view_row(sheetRow);
  }

  goToCell(addr: CellAddress): boolean {
    const target = this.store.getWorkbook().sheets.find((sheet) => sheet.id === addr.sheet);
    if (
      !target ||
      !Number.isInteger(addr.row) ||
      addr.row < 0 ||
      !Number.isInteger(addr.col) ||
      addr.col < 0
    ) {
      return false;
    }
    if (addr.sheet !== this.active_sheet) this.setActiveSheet(addr.sheet);
    if (
      addr.sheet !== this.active_sheet ||
      !this.reach_column(addr.col) ||
      !this.reach_row(addr.row)
    ) {
      return false;
    }

    const row = this.merges.viewRowOf(addr);
    if (row !== null) {
      const cell = { sheet: addr.sheet, row, col: addr.col };
      this.setSelection({ kind: "cell", addr: cell });
      this.scrollToCell(cell);
      return true;
    }
    // A hidden row: nothing shows as selected, as in Excel. The view scrolls
    // to where the row would be.
    this.selection.set(null);
    this.hidden_active = { sheet: addr.sheet, row: addr.row, col: addr.col };
    this.emit_selection();
    const near = this.nearest_shown_row(addr.row, 1) ?? this.nearest_shown_row(addr.row, -1);
    if (near !== null) this.scrollToCell({ sheet: addr.sheet, row: near, col: addr.col });
    this.schedule_render();
    return true;
  }

  /**
   * Whether column `col` of the active sheet exists. A spreadsheet widens to reach any up to Excel's XFD.
   */
  private reach_column(col: number): boolean {
    if (this.sheet().columns[col]) return true;
    if (this.presentation === "data-grid" || col >= EXCEL_COLUMNS) return false;
    this.reached_columns.set(this.active_sheet, col + 1);
    this.refill_columns();
    return true;
  }

  /**
   * Whether sheet row `row` of the active sheet exists, adding rows to a
   * spreadsheet to reach it, as Excel's sheet always has 1,048,576 rows. As
   * for a paste past the last row, the added rows are one undoable change,
   * and the store's row limit or a read-only grid can refuse them. A data
   * grid's rows come from its data.
   */
  private reach_row(row: number): boolean {
    const count = this.sheet().rowCount;
    if (row < count) return true;
    if (this.presentation === "data-grid" || row >= EXCEL_ROWS) return false;
    const outcome = this.document.commit(
      [addBlankRows(this.sheet(), count, row + 1 - count)],
      "structure",
    );
    return outcome.status === "applied";
  }

  getActiveSheetCell(): CellAddress | null {
    if (this.hidden_active) return { ...this.hidden_active };
    const focus = this.selection.focusCell;
    return focus
      ? { sheet: this.active_sheet, row: this.to_data_row(focus.row), col: focus.col }
      : null;
  }

  /**
   * The view row of the row that shows nearest to sheet row `row` in
   * `direction`, or null when none does. View rows show sheet rows in order
   * unless a view sort reorders them, so a binary search finds it; under a
   * view sort the closest sheet row wins.
   */
  private nearest_shown_row(row: number, direction: 1 | -1): number | null {
    const count = this.geometry.rowCount;
    if ((this.sheet().sortKeys?.length ?? 0) > 0) {
      let best: number | null = null;
      let best_row = 0;
      for (let view_row = 0; view_row < count; view_row++) {
        const sheet_row = this.to_data_row(view_row);
        if ((sheet_row - row) * direction <= 0) continue;
        if (best === null || (sheet_row - best_row) * direction < 0) {
          best = view_row;
          best_row = sheet_row;
        }
      }
      return best;
    }
    // The first view row past `row`.
    let low = 0;
    let high = count;
    while (low < high) {
      const middle = (low + high) >>> 1;
      if (this.to_data_row(middle) <= row) low = middle + 1;
      else high = middle;
    }
    if (direction > 0) return low < count ? low : null;
    return low > 0 ? low - 1 : null;
  }

  hideColumns(cols?: readonly number[]): void {
    const sheet = this.sheet();
    const targets = cols ?? (this.selection.focusCell ? [this.selection.focusCell.col] : []);
    const unique = [...new Set(targets)]
      .filter(
        (col) => col >= 0 && col < sheet.columns.length && sheet.columns[col]?.visible !== false,
      )
      .sort((left, right) => left - right);
    let visible_count = sheet.columns.reduce(
      (count, column) => count + (column.visible === false ? 0 : 1),
      0,
    );
    const patches: DocumentOp[] = [];
    for (const col of unique) {
      if (visible_count <= 1) break;
      patches.push({ op: "setColumn", sheet: this.active_sheet, col, patch: { visible: false } });
      visible_count--;
    }
    this.document.commit(patches, "structure");
  }

  showColumns(cols?: readonly number[]): void {
    const sheet = this.sheet();
    const targets =
      cols ?? sheet.columns.flatMap((column, col) => (column.visible === false ? [col] : []));
    const patches: DocumentOp[] = [];
    for (const col of new Set(targets)) {
      if (col < 0 || col >= sheet.columns.length || sheet.columns[col]?.visible !== false) continue;
      patches.push({ op: "setColumn", sheet: this.active_sheet, col, patch: { visible: true } });
    }
    this.document.commit(patches, "structure");
  }

  hiddenColumns(): readonly number[] {
    return this.sheet().columns.flatMap((column, col) => (column.visible === false ? [col] : []));
  }

  groupRows(start: number, end: number): void {
    const groups = addRowGroup(this.sheet().rowGroups, start, end);
    this.document.commit(
      [{ op: "setSheetMeta", sheet: this.active_sheet, patch: { rowGroups: groups } }],
      "structure",
    );
  }

  ungroupRows(start: number, end: number): void {
    const groups = removeRowGroup(this.sheet().rowGroups, start, end);
    this.document.commit(
      [{ op: "setSheetMeta", sheet: this.active_sheet, patch: { rowGroups: groups } }],
      "structure",
    );
  }

  setGroupCollapsed(start: number, collapsed: boolean): void {
    const groups = collapseRowGroup(this.sheet().rowGroups, start, collapsed);
    this.document.commit(
      [{ op: "setSheetMeta", sheet: this.active_sheet, patch: { rowGroups: groups } }],
      "structure",
    );
  }

  rowGroups(): readonly RowGroup[] {
    return this.sheet().rowGroups ?? [];
  }

  undo(): void {
    if (!this.read_only) this.document.undo();
    this.queue_command_state_change();
  }

  redo(): void {
    if (!this.read_only) this.document.redo();
    this.queue_command_state_change();
  }

  /**
   * The export commands. Resolves when the download is handed to the browser;
   * never rejects: a failure is reported once, through `export-error` and a
   * notice with Try again.
   */
  private async export_file(format: "csv" | "xlsx", filename: string): Promise<void> {
    try {
      if (format === "csv") {
        const { omittedByView: omitted_by_view } = await this.downloadCsv(filename);
        const notice = omittedByViewNotice(filename, omitted_by_view);
        if (notice) this.action_feedback.show(notice);
      } else await this.exportXlsx(filename);
    } catch (error) {
      if (this.lifetime.closed) return;
      const operation = format === "csv" ? "csv-export" : "xlsx-export";
      const failure = normalizeSheetwriteError(error, "export-failed", operation, { format });
      this.action_feedback.show(`Export failed: ${failure.message}`, "error", {
        label: "Try again",
        run: () => void this.export_file(format, filename),
      });
      for (const listener of this.listeners["export-error"]) listener({ format, error: failure });
    }
  }

  /** The XLSX export writes only the active sheet, so only its rows must be loaded. */
  private require_complete_sheet(): void {
    const capability = this.loadable?.queryCapability(this.active_sheet);
    if (capability?.status === "incomplete") {
      throw new IncompleteDataError(this.active_sheet, capability);
    }
  }

  async downloadCsv(filename: string, options: CsvExportOptions = {}): Promise<CsvExportReport> {
    const range = typeof options.scope === "object" ? options.scope.range : undefined;
    const sheet = range?.sheet ?? options.sheet ?? this.active_sheet;
    // A data grid shows its columns' names, a spreadsheet only their letters.
    let { headerRow: header_row } = options;
    if (this.presentation === "data-grid" && !range && sheet === this.active_sheet) {
      const { columns } = this.sheet();
      const written =
        options.scope === "allUsedCells" ? columns.keys() : visibleColumns(this.sheet());
      header_row ??= Array.from(written, (column) => this.column_header(column));
    }

    // Destroy aborts the export; its listeners on the signal go with this scope.
    const run = (this.document_operations ??= new ScopeSlot(this.lifetime)).current().child();
    try {
      // Export is optional document work, not initial grid code.
      const { downloadCsv: download_csv } = await import("./csv/download-csv.js");
      return await download_csv(
        this,
        filename,
        { ...options, headerRow: header_row, sheet },
        run,
        this.lifetime,
      );
    } finally {
      run.close();
    }
  }

  confirmXlsxExport(warnings: readonly XlsxWorkbookWarning[]): Promise<boolean> {
    const lost = [...new Set(warnings.flatMap((warning) => warning.lost ?? []))];
    if (lost.length === 0) return Promise.resolve(true);
    return this.open_dialog(
      import("./dialog.js"),
      (dialogs, host) =>
        dialogs.confirmDialog(host, {
          title: "Export XLSX",
          message: "These won't be saved in the file. Export anyway?",
          details: lost,
          ok: "Export",
        }).result,
    ).then((ok) => ok === true);
  }

  async exportXlsx(filename: string): Promise<void> {
    // Destroy aborts the export; its listeners on the signal go with this scope.
    const run = (this.document_operations ??= new ScopeSlot(this.lifetime)).current().child();
    try {
      this.require_complete_sheet();

      // XLSX conversion is optional document work, not initial grid code.
      const { exportWorkbookFile: export_workbook_file } = await import("./workbook-io.js");
      await export_workbook_file(this, filename, run, this.lifetime);
    } finally {
      run.close();
    }
  }

  /**
   * A resolution query stops being useful after it changes, so replace it with
   * one matching the current display. This catches DPR-only changes that do not
   * resize the host and therefore never reach ResizeObserver.
   */
  private arm_resolution_listener(): void {
    this.resolution_media_query?.removeEventListener("change", this.on_resolution_change);
    this.resolution_media_query = null;
    if (typeof globalThis.matchMedia !== "function") return;

    const device_pixel_ratio = globalThis.devicePixelRatio ?? 1;
    this.resolution_media_query = globalThis.matchMedia(`(resolution: ${device_pixel_ratio}dppx)`);
    this.resolution_media_query.addEventListener("change", this.on_resolution_change);
  }

  private on_resize(): void {
    // A narrower grid can lower the panel's widest width, or make it cover the grid.
    this.place_panel();
    this.panel_width.resized();
    this.host_width = this.host.clientWidth;
    this.keep_selected_column();
    this.refill_columns();
    this.read_windows.noteViewportMoved();
    this.sync_sizer();
    this.render();
  }

  /**
   * A clipboard shortcut, a drop or a picked file has no caller to await it.
   * Its outcomes need no message (the shortcut itself is the fallback the
   * menu messages suggest), but a failure is a bug: tell the user, and let
   * the error reach the host.
   */
  private run_keyboard_clipboard(action: Promise<unknown>): void {
    void action.then(undefined, (error: unknown) => {
      if (this.lifetime.closed) return;
      this.action_feedback.show(`The command did not finish: ${errorDetail(error)}`);
      throw error;
    });
  }

  /** The picture code, made on first use; Copy uses it at once once it is here. */
  private picture_inputs(): Promise<PictureInput> {
    this.picture_input_load ??= import("./picture-input.js").then(({ PictureInput }) => {
      this.picture_input = new PictureInput({
        readOnly: () => this.read_only,
        pictures: (sheet) => this.sheet_by_id(sheet)?.pictures,
        media: (id) => this.store.getWorkbook().media?.find((entry) => entry.id === id),
        insert: (source, options) => this.insertPicture(source, options),
        pictureSize: (picture) => this.object_layer?.pictureSize(picture) ?? null,
        anchorAt: (picture, at, size) =>
          this.object_layer?.pictureAnchorAt(picture, at, size) ?? null,
        commit: (operations) => this.document.commit(operations, "api"),
        select: (ref) => this.selectPicture(ref.id, ref.sheet),
        show: (message) => this.action_feedback.show(message),
      });
      return this.picture_input;
    });
    return this.picture_input_load;
  }

  /** Where a pasted or picked picture goes: the active cell. */
  private picture_cell(): CellAddress {
    return this.getActiveSheetCell() ?? { sheet: this.active_sheet, row: 0, col: 0 };
  }

  /** Copy or Cut: the selected picture when there is one, else the cells. */
  private copy_selection(cut: boolean): Promise<ClipboardOutcome> {
    const picture = this.getSelectedPicture();
    if (picture) return this.copy_picture(picture, cut);
    return cut ? this.clipboard.cut() : this.clipboard.copy();
  }

  private copy_picture(picture: PictureRef, cut: boolean): Promise<ClipboardOutcome> {
    // A copy of anything else ends a cut, as in Excel.
    this.clipboard.cancelCut();
    // Called at once when the code is here, the clipboard write keeps the gesture.
    if (this.picture_input) return this.picture_input.copy(picture, cut);
    return this.picture_inputs().then((input) => input.copy(picture, cut));
  }

  /** Insert › Pictures: the file picker, then each chosen image at the active cell. */
  private pick_pictures(): void {
    if (this.read_only) return;
    let picker = this.picture_picker;
    if (!picker) {
      const input = h("input", {
        type: "file",
        accept: "image/png,image/jpeg,image/gif,image/webp,image/bmp,image/svg+xml,.svg",
        multiple: true,
        hidden: true,
      });
      input.addEventListener("change", () => {
        const files = [...(input.files ?? [])];
        // Picking the same file again must fire `change` again.
        input.value = "";
        const at = this.picture_cell();
        this.run_keyboard_clipboard(
          this.picture_inputs().then((pictures) => pictures.insertFiles(files, at)),
        );
      });
      this.host.append(input);
      picker = this.picture_picker = input;
    }
    picker.click();
  }

  /** Whether a drag over the cells carries files a writable grid takes as pictures. */
  private takes_picture_drop(event: DragEvent): boolean {
    return (
      !this.read_only &&
      (event.dataTransfer?.types.includes("Files") ?? false) &&
      this.interactions.cellAtPointer(event.clientX, event.clientY) !== null
    );
  }

  /**
   * Insert the image files of a drop as pictures, the first with its corner
   * where it dropped. Other files are ignored, as Excel ignores them.
   */
  private drop_pictures(event: DragEvent): void {
    if (!this.takes_picture_drop(event)) return;
    event.preventDefault();
    const files = [...(event.dataTransfer?.files ?? [])].filter(
      (file) => file.type.startsWith("image/") || file.name.toLowerCase().endsWith(".svg"),
    );
    const cell = this.interactions.cellAtPointer(event.clientX, event.clientY);
    if (files.length === 0 || !cell) return;
    const viewport = this.viewport_el.getBoundingClientRect();
    const box = this.screen_rect(
      cell.row,
      cell.col,
      this.geometry.toContent(this.scroller.scrollTop),
      this.scroll_left(),
    );
    const at = { sheet: this.active_sheet, row: this.to_data_row(cell.row), col: cell.col };
    const offset = {
      x: Math.max(0, (this.geometry.viewportX(event.clientX, viewport) - box.x) / this.zoom),
      y: Math.max(0, (event.clientY - viewport.top - box.y) / this.zoom),
    };
    this.run_keyboard_clipboard(
      this.picture_inputs().then((pictures) => pictures.insertFiles(files, at, offset)),
    );
  }

  /** Opens the history panel or its Save Version form; the history add-on sets it. */
  declare historyCommand?: (action: "open" | "save") => void;

  /** Run `cleanup` when the grid is destroyed. */
  addCleanup(cleanup: () => void): void {
    this.lifetime.add(cleanup);
  }

  /**
   * Run UI whose code loads on first use, as the grid's own commands do: keys
   * pressed meanwhile wait for it. Nothing runs once the grid is destroyed.
   * The pivots add-on opens its dialogs this way.
   */
  loadCommand<T>(load: Promise<T>, run: (module: T) => void): void {
    this.load_command(load, (module) => {
      if (!this.lifetime.closed) run(module);
    });
  }

  /** Whether `destroy` has run. */
  isDestroyed(): boolean {
    return this.lifetime.closed;
  }

  /**
   * Shows each dashboard sheet's items over the cells while it is active. The
   * dashboards add-on calls this; without it a dashboard sheet shows nothing.
   */
  showDashboards(
    attach: (grid: Grid, viewport: HTMLElement, readOnly: () => boolean) => DashboardViewHook,
  ): void {
    if (this.presentation !== "spreadsheet" || this.dashboard_view !== null) return;

    const dashboard = attach(this, this.viewport_el, () => this.read_only);
    this.dashboard_view = dashboard;
    this.lifetime.add(() => dashboard.dispose());
  }

  [DISPOSE](): void {
    this.destroy();
  }

  /**
   * Closing the root scope first aborts every running operation and frees the
   * chrome, panels and timers it owns. The grid's own parts follow in a fixed
   * order, because later ones (the store, the renderer) are read by earlier ones.
   */
  destroy(): void {
    if (this.lifetime.closed) return;
    this.remove_engine_failure_listener();
    const failures = new FirstFailure();
    const cleanup = (operation: () => void): void => failures.run(operation);

    cleanup(() => this.lifetime.close());
    cleanup(() => this.datasource_controller.destroy());
    cleanup(() => this.mutation_revisions.clear());
    cleanup(() => this.read_windows.destroy());
    cleanup(() => this.interactions.destroy());
    cleanup(() => this.search_controller.destroy());
    cleanup(() => this.notes?.destroy());
    cleanup(() => this.object_layer?.destroy());
    cleanup(() =>
      this.resolution_media_query?.removeEventListener("change", this.on_resolution_change),
    );
    this.resolution_media_query = null;
    cleanup(() => this.document.destroy());
    cleanup(() => this.dispose_store());
    // A caller-provided store remains owned by its caller.
    if (this.owns_store) cleanup(() => this.loadable?.dispose());
    cleanup(() => this.renderer.destroy());
    cleanup(() => this.dom_overlay.destroy());
    cleanup(() => this.scroller.remove());
    cleanup(() => this.overlay_painter.destroy());
    cleanup(() => this.sheet_tabs?.destroy());
    cleanup(() => this.tab_bar?.remove());
    cleanup(() => this.panel_host.remove());
    cleanup(() => this.viewport_el.remove());
    cleanup(() => this.aria_mirror.destroy());
    cleanup(() => this.host.classList.remove("sheetwrite"));
    cleanup(() => {
      for (const listeners of Object.values(this.listeners)) listeners.clear();
    });

    failures.rethrow();
  }

  trimMemory(): void {
    if (this.lifetime.closed) return;
    this.open_side_panel?.trimMemory?.();

    // A worker drops its strings only when the host reader drops its own, so
    // the next frame resends them. A store without an engine sends no pool ids.
    const engine = storeEngine(this.store);
    if (engine) {
      engine.trimMemory();
      this.renderer.trimMemory?.();
    }
    trimNumberTexts();
    this.measure_context = null;
    this.overlay_painter.trimMemory();

    // The next frame reads its window again, so a worker renderer gets every
    // string it paints, and the same cells paint the same output.
    this.read_windows.invalidateData();
    this.schedule_render();
  }
}

/** The cells whose contents or style `patch` writes; null for row, column, sheet and object edits. */
function changed_cells(patch: DocumentOp): Range | null {
  return patch.op === "moveCells" ? movedBlock(patch) : editedCells(patch);
}

function append_pad_columns(columns: Column[], target: number): void {
  for (let c = columns.length; c < target; c++) {
    columns.push({ key: `__pad_${c}`, header: "", width: DEFAULT_COL_WIDTH });
  }
}

/** Whether `range` holds `addr`; ranges here are normalized. */
function range_holds(range: Range, addr: CellAddress): boolean {
  return (
    range.sheet === addr.sheet &&
    addr.row >= range.start.row &&
    addr.row <= range.end.row &&
    addr.col >= range.start.col &&
    addr.col <= range.end.col
  );
}

// Bits of what one committed change requires of the active sheet's view.
const GEOMETRY_CHANGED = 1;
const REBUILD_ROWS = 2;
const RECONCILE_VIEW = 4;
const REBUILD_COLUMNS = 8;
const APPLY_LAYOUT = 16;
const SHEETS_CHANGED = 32;
const RESET_DATASOURCE = 64;
/** Row heights changed without moving, hiding or showing rows. */
const RESIZE_ROWS = 128;
/** A page still on its way has the cells another client moved at their old places. */
const REFETCH_MOVED_CELLS = 256;

/** Effects that change which cells the view shows or where they sit. */
const VIEW_EFFECTS = REBUILD_ROWS | RESIZE_ROWS | RECONCILE_VIEW | REBUILD_COLUMNS | APPLY_LAYOUT;

/** Validation, hyperlinks, protection and charts sit on a sheet without moving its cells. */
function annotates_sheet(patch: DocumentOp): boolean {
  switch (patch.op) {
    case "setValidationRule":
    case "removeValidationRule":
    case "setHyperlink":
    case "removeHyperlink":
    case "setProtectedRange":
    case "removeProtectedRange":
    case "setChart":
    case "removeChart":
    case "setSlicer":
    case "removeSlicer":
    case "addMedia":
    case "setPicture":
    case "removePicture":
      return true;
    default:
      return false;
  }
}

/**
 * The non-empty cell an auto-fit measures at `row` of a window; null for an empty cell.
 */
function auto_fit_cell(
  sheet: Sheet,
  view: VisibleWindowView,
  row: number,
  column_index: number,
  col: number,
): { value: CellScalar; style: PaintedStyle; column: Column } | null {
  const value_index = (row - view.rows.start) * view.cols.length + column_index;
  const value = view.values[value_index];
  if (value === null || value === undefined || value === "") return null;

  const column = sheet.columns[col];
  if (!column) return null;

  return { value, style: view.styles[view.styleIds[value_index] ?? 0] ?? PLAIN_LOOK, column };
}
