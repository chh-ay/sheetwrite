// The pivots add-on's part of a grid: the pivot UI the grid asks for
// (pivot-ui.ts), the field list that follows the selection into a pivot, and
// the pivot dialogs. The field list, the PivotTable menu and Show Details are
// in the panel chunk (panel-controller.ts), which loads on first use; the
// dialogs are a chunk of their own (pivot-dialogs.ts).

import { dialogCodeOf } from "../grid-dialogs.js";
import type { GridImpl } from "../grid.js";
import { pivotFieldFiltered } from "../pivot-buttons.js";
import { registerPivotDialogs } from "../pivot-dialog-host.js";
import { type PivotGridUi, pivotAt, placedPivotAt } from "../pivot-ui.js";
import { selectionCell } from "../selection.js";
import { storeEngine } from "../store/engine-registry.js";
import type { CellAddress, SheetId } from "../types/coordinates.js";
import type { ContextMenuItem, Grid } from "../types/grid.js";
import { loadedPanels, loadPanels, requestPanel } from "./panel-loader.js";

/** A pivot whose output holds the focus cell. */
interface PivotHit {
  readonly sheet: SheetId;
  readonly id: string;
}

/** Output cells of one pivot; an empty or failed pivot covers its anchor. */
interface OutputRect {
  readonly id: string;
  readonly top: number;
  readonly left: number;
  readonly bottom: number;
  readonly right: number;
}

function pivot_outputs(grid: Grid, sheet: SheetId): OutputRect[] {
  return grid.getPivots(sheet).map((pivot) => {
    const result = grid.getPivotResult(sheet, pivot.id);
    const top = result?.anchor.row ?? pivot.anchor.row;
    const left = result?.anchor.col ?? pivot.anchor.col;
    const rows = Math.max(1, result?.rows ?? 0);
    const cols = Math.max(1, result?.cols ?? 0);
    return { id: pivot.id, top, left, bottom: top + rows - 1, right: left + cols - 1 };
  });
}

/** The pivot whose output rectangle holds `row, col`, among `rects` of one sheet. */
function hit_in(rects: readonly OutputRect[], row: number, col: number): OutputRect | undefined {
  return rects.find(
    (rect) => row >= rect.top && row <= rect.bottom && col >= rect.left && col <= rect.right,
  );
}

/**
 * Phone widths (grid.css's phone breakpoint) on a touch screen, where a side
 * panel covers the cells. There the field list opens only on request.
 */
const FIELD_LIST_ON_REQUEST_QUERY = "(max-width: 37.5em) and (pointer: coarse)";

function field_list_on_request(): boolean {
  return typeof matchMedia === "function" && matchMedia(FIELD_LIST_ON_REQUEST_QUERY).matches;
}

/** The pivot UI of one grid, as pivot-ui.ts asks for it. */
export function pivotUiFor(grid: Grid): PivotGridUi {
  const in_output = (cell: CellAddress): boolean => placedPivotAt(grid, cell) !== null;
  return {
    doubleClick(cell) {
      requestPanel(grid, (controller) => controller.pivotCellDoubleClick(grid, cell));
    },
    toggleItem(cell) {
      requestPanel(grid, (controller) => controller.togglePivotItemAt(grid, cell));
    },
    entry(cell, text) {
      if (!in_output(cell)) return false;
      requestPanel(grid, (controller) => controller.editPivotCell(grid, cell, text));
      return true;
    },
    reference(cell, from) {
      if (!in_output(cell)) return null;
      const controller = loadedPanels(grid);
      if (controller !== null) return controller.pivotDataFormula(grid, cell, from);
      // A pointed pivot cell loads the panel chunk for the next point.
      void loadPanels(grid);
      return null;
    },
    showFields() {
      const cell = selectionCell(grid.getSelection());
      const id = cell === null ? undefined : pivotAt(grid, cell);
      if (cell === null || id === undefined) return;
      requestPanel(grid, (controller) => controller.openPivotPanel(grid, cell.sheet, id));
    },
    menuAt(cell): ContextMenuItem[] | null {
      return loadedPanels(grid)?.pivotMenu(grid, cell) ?? null;
    },
    menuLoad(cell) {
      if (loadedPanels(grid) !== null || !in_output(cell)) return null;
      return loadPanels(grid);
    },
    chartFields(chart) {
      // Read in place: a copy of the pivot would clone its saved output.
      const sheet = grid.getActiveSheet();
      const pivot = grid.store
        .getWorkbook()
        .sheets.find((candidate) => candidate.id === sheet)
        ?.pivots?.find((candidate) => candidate.id === chart.pivot);
      if (pivot === undefined) return [];
      const names = storeEngine(grid.store)?.pivotSourceFieldNames(pivot) ?? [];
      const button = (axis: "rows" | "columns") => (field: number) => ({
        axis,
        field,
        label: names[field] ?? `Column${field + 1}`,
        filtered: pivotFieldFiltered(pivot, field),
      });
      return [...pivot.rows.map(button("rows")), ...pivot.columns.map(button("columns"))];
    },
  };
}

/**
 * Give `grid` the field list that follows its selection and the pivot
 * dialogs. Returns the function that takes them back.
 */
export function attachPivotUi(grid: GridImpl): () => void {
  // Output rectangles, cached until the next change: selection moves on every arrow key.
  const outputs = new Map<SheetId, OutputRect[]>();
  const pivot_hit = (): PivotHit | null => {
    const cell = selectionCell(grid.getSelection());
    if (cell === null) return null;
    let rects = outputs.get(cell.sheet);
    if (rects === undefined) {
      rects = pivot_outputs(grid, cell.sheet);
      outputs.set(cell.sheet, rects);
    }
    const hit = hit_in(rects, cell.row, cell.col);
    return hit === undefined ? null : { sheet: cell.sheet, id: hit.id };
  };
  const stop_change = grid.on("change", () => outputs.clear());
  const stop_selection = grid.on("selection", () => {
    const hit = pivot_hit();
    // On a phone the field list opens only on request (the PivotTable
    // menu's Show Field List), as in Excel's mobile app: it would cover
    // the cells just tapped. An open list still follows the selection.
    const on_request = field_list_on_request();
    const controller = loadedPanels(grid);
    if (controller !== null) controller.syncPivotPanel(grid, hit, !on_request);
    else if (hit !== null && !on_request) {
      requestPanel(grid, (loaded) => loaded.syncPivotPanel(grid, pivot_hit(), true));
    }
  });

  // The dialogs are a chunk of their own, fetched the first time one opens,
  // with the grid's dialog shell beside it, so neither waits for the other.
  const dialogs = () =>
    Promise.all([import("./pivot-dialogs.js"), dialogCodeOf(grid)?.dialogs()]).then(
      ([module]) => module,
    );
  registerPivotDialogs(grid, {
    valueFieldSettings: (sheet, id, index) =>
      grid.loadCommand(dialogs(), ({ openValueFieldSettings: open }) => {
        void open(grid, sheet, id, index);
      }),
    fieldSettings: (sheet, id, field) =>
      grid.loadCommand(dialogs(), ({ openFieldSettings: open }) => {
        void open(grid, sheet, id, field);
      }),
    options: (sheet, id) =>
      grid.loadCommand(dialogs(), ({ openPivotOptions: open }) => {
        void open(grid, sheet, id);
      }),
    changeDataSource: (sheet, id) =>
      grid.loadCommand(dialogs(), ({ openChangeDataSource: open }) => {
        void open(grid, sheet, id);
      }),
    move: (sheet, id) =>
      grid.loadCommand(dialogs(), ({ openMovePivot: open }) => {
        void open(grid, sheet, id);
      }),
    clearFilters: (sheet, id) =>
      grid.loadCommand(dialogs(), ({ clearPivotFilters: clear }) => {
        void clear(grid, sheet, id);
      }),
    recommended: (of, insert) =>
      grid.loadCommand(dialogs(), ({ openRecommendedPivots: open }) => {
        void open(grid, of, insert);
      }),
    showDetail: async (fields) => {
      const { chooseShowDetailField: choose } = await import("./pivot-show-detail.js");
      return grid.isDestroyed() ? null : choose(grid, fields);
    },
    grouping: (sheet, id, field) =>
      grid.loadCommand(dialogs(), ({ openGrouping: open }) => {
        void open(grid, sheet, id, field);
      }),
    calculatedField: (sheet, id) =>
      grid.loadCommand(dialogs(), ({ openCalculatedField: open }) => {
        void open(grid, sheet, id);
      }),
    fieldSort: (sheet, id, axis, field, column) =>
      grid.loadCommand(dialogs(), ({ openFieldSort: open }) => {
        void open(grid, sheet, id, axis, field, column);
      }),
  });

  return () => {
    stop_change();
    stop_selection();
  };
}
