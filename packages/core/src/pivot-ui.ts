// The seam between a grid and the pivots add-on (`@sheetwrite/core/pivots`).
// Pivots compute, display and round-trip in every grid; their UI (the field
// list, the PivotTable menu, the field and +/- buttons, Show Details, typed
// item names, GETPIVOTDATA pointing and the pivot dialogs) comes with the
// add-on. It installs page-wide, as add-ons do, so the grid's first frame
// already paints the field buttons. A page without it carries none of that
// code.

import type { PivotChartFieldButton } from "./object-layer.js";
import { storeEngine } from "./store/engine-registry.js";
import type { ChartDefinition } from "./types/chart.js";
import type { CellAddress, Range, SheetId } from "./types/coordinates.js";
import type { ContextMenuItem, Grid } from "./types/grid.js";

/** What the grid asks the pivots add-on, for one grid. */
export interface PivotGridUi {
  /** A double-click on a cell of a pivot's output: Show Details, or expand or collapse. */
  doubleClick(cell: CellAddress): void;
  /** A press on the +/- button of the item label at `cell`. */
  toggleItem(cell: CellAddress): void;
  /** An entry typed over `cell`: true when a pivot's output holds it, which takes the entry. */
  entry(cell: CellAddress, text: string): boolean;
  /** The `GETPIVOTDATA(...)` a formula on sheet `from` gets for pointing at `cell`, or null. */
  reference(cell: CellAddress, from: SheetId): string | null;
  /** The field list of the pivot under the focus cell. */
  showFields(): void;
  /** The PivotTable menu of `cell`, or null when its code has not loaded or no pivot holds it. */
  menuAt(cell: CellAddress): ContextMenuItem[] | null;
  /** The load the PivotTable menu of `cell` waits for, or null when it can be built now. */
  menuLoad(cell: CellAddress): Promise<unknown> | null;
  /** The field buttons of a PivotChart over a pivot of the active sheet. */
  chartFields(chart: ChartDefinition): readonly PivotChartFieldButton[];
}

let ui_of: ((grid: Grid) => PivotGridUi) | null = null;
const UIS = new WeakMap<Grid, PivotGridUi>();

/** Install the pivot UI for every grid; `make` builds one grid's on its first use. */
export function setPivotUi(make: (grid: Grid) => PivotGridUi): void {
  ui_of = make;
}

/** Whether the pivots add-on is installed: pivot commands and buttons show only then. */
export function pivotsInstalled(): boolean {
  return ui_of !== null;
}

/** `grid`'s pivot UI; undefined without the pivots add-on. */
export function pivotUiOf(grid: Grid): PivotGridUi | undefined {
  if (ui_of === null) return undefined;

  let ui = UIS.get(grid);
  if (ui === undefined) {
    ui = ui_of(grid);
    UIS.set(grid, ui);
  }
  return ui;
}

/** A worksheet pivot and the cells its output covers. */
export interface PlacedPivot {
  readonly id: string;
  readonly range: Range;
}

/**
 * The pivot whose placed output holds `cell`, or null, from the engine's
 * output rectangles alone: a right-click, a double-click and every selection
 * change ask, so it reads no cells.
 */
export function placedPivotAt(grid: Grid, cell: CellAddress): PlacedPivot | null {
  return (
    storeEngine(grid.store)
      ?.pivotOutputs(cell.sheet)
      .find(
        ({ range }) =>
          cell.row >= range.start.row &&
          cell.row <= range.end.row &&
          cell.col >= range.start.col &&
          cell.col <= range.end.col,
      ) ?? null
  );
}

/**
 * The ID of the pivot that holds `cell`: a placed output, or the anchor of a
 * pivot that places none (an empty or failed pivot). Its cell menu is a
 * PivotTable menu.
 */
export function pivotAt(grid: Grid, cell: CellAddress): string | undefined {
  return (
    placedPivotAt(grid, cell)?.id ??
    grid
      .getPivots(cell.sheet)
      .find((pivot) => pivot.anchor.row === cell.row && pivot.anchor.col === cell.col)?.id
  );
}
