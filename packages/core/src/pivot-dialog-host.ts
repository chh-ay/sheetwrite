// Grid-internal: the pivot dialogs a grid opens for the PivotTable Analyze
// tab, Insert › Recommended PivotTables, the field list and the PivotTable
// menu. The grid loads panels/pivot-dialogs.ts, so the dialogs' chunk has
// the grid as its only parent, as Format Cells' does, and the ribbon and
// panel chunks carry none of it.

import type { RecommendedInsert } from "./panels/pivot-dialogs.js";
import type { ShowDetailField } from "./panels/pivot-show-detail.js";
import type { CellScalar } from "./types/cell.js";
import type { SheetId } from "./types/coordinates.js";
import type { Grid } from "./types/grid.js";
import type { PivotSource } from "./types/pivot.js";

export interface GridPivotDialogs {
  /** Value Field Settings for value field `index` of pivot `id`. */
  valueFieldSettings(sheet: SheetId, id: string, index: number): void;
  /** Field Settings for row or column field `field` of pivot `id`. */
  fieldSettings(sheet: SheetId, id: string, field: number): void;
  /** PivotTable Options. */
  options(sheet: SheetId, id: string): void;
  /** Change PivotTable Data Source. */
  changeDataSource(sheet: SheetId, id: string): void;
  /** Move PivotTable. */
  move(sheet: SheetId, id: string): void;
  /** Analyze › Clear › Clear Filters. */
  clearFilters(sheet: SheetId, id: string): void;
  /** Recommended PivotTables over `of`, or the data Insert › PivotTable would use; OK runs `insert`. */
  recommended(of: PivotSource | undefined, insert: RecommendedInsert): void;
  /** Show Detail: the field chosen among `fields`, or null for Cancel. */
  showDetail(fields: readonly ShowDetailField[]): Promise<number | null>;
  /** The Grouping dialog for row or column field `field`: dates or numbers. */
  grouping(sheet: SheetId, id: string, field: number): void;
  /** Analyze › Fields, Items, & Sets › Calculated Field…: Insert Calculated Field. */
  calculatedField(sheet: SheetId, id: string): void;
  /**
   * Sort › More Sort Options…: the Sort (field) dialog for field `field` on
   * `axis`; `column` names the other axis's items a value sort reads.
   */
  fieldSort(
    sheet: SheetId,
    id: string,
    axis: "rows" | "columns",
    field: number,
    column?: readonly CellScalar[],
  ): void;
}

const dialogs = new WeakMap<Grid, GridPivotDialogs>();

export function registerPivotDialogs(grid: Grid, commands: GridPivotDialogs): void {
  dialogs.set(grid, commands);
}

/** `grid`'s pivot dialogs; undefined for a grid that registered none. */
export function pivotDialogsOf(grid: Grid): GridPivotDialogs | undefined {
  return dialogs.get(grid);
}
