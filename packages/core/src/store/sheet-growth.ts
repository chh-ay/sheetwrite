import { rowsThatFit, type SnapshotResourceLimits } from "../document-protocol.js";
import type { SheetId } from "../types/coordinates.js";
import type { MutationIssue } from "../types/document.js";

/** One sheet's dimensions as a transaction's row and column inserts grow it. */
export interface SheetDimensions {
  readonly name: string;
  rows: number;
  columns: number;
}

type SheetLimitIssue = Extract<MutationIssue, { kind: "resource-limit" }>;

/**
 * Holds row and column inserts to the document limits a snapshot must meet,
 * so a store never commits a sheet that its own snapshot would refuse to load.
 */
export class SheetGrowth {
  constructor(
    private readonly sheets: Map<SheetId, SheetDimensions>,
    private readonly limits: Readonly<SnapshotResourceLimits>,
  ) {}

  /**
   * Grow `sheet` by `rows` rows and `columns` columns, or return the limit
   * that refuses it and leave the dimensions as they were. A sheet this
   * transaction adds is not tracked; sheet admission bounds it.
   */
  grow(sheet: SheetId, rows: number, columns: number): SheetLimitIssue | undefined {
    const current = this.sheets.get(sheet);
    if (current === undefined) return undefined;
    const next_rows = current.rows + rows;
    const next_columns = current.columns + columns;
    const issue = (
      resource: SheetLimitIssue["resource"],
      max: number,
      actual: number,
      what: string,
    ): SheetLimitIssue => ({
      kind: "resource-limit",
      severity: "error",
      resource,
      actual,
      max,
      message: `${current.name} cannot grow to ${actual.toLocaleString("en-US")} ${what}: the limit is ${max.toLocaleString("en-US")}.`,
    });

    if (next_columns > this.limits.maxColumnsPerSheet) {
      return issue("sheet-columns", this.limits.maxColumnsPerSheet, next_columns, "columns");
    }

    const rows_max = rowsThatFit(next_columns, this.limits);
    if (next_rows > rows_max) return issue("sheet-rows", rows_max, next_rows, "rows");

    current.rows = next_rows;
    current.columns = next_columns;
    return undefined;
  }
}
