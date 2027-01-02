import { clonePivot, type PivotEditPlan, type PivotRewrite } from "./pivot.js";
import type { DocumentOp, Sheet } from "./types/document.js";

export function tableIds(sheets: readonly Sheet[]): ReadonlySet<string> {
  return new Set(sheets.flatMap((sheet) => sheet.tables?.map((table) => table.id) ?? []));
}

/** The engine alone decides which tables an edit of rows or columns takes away. */
export function withRemovedTables(
  plan: PivotEditPlan,
  before: ReadonlySet<string>,
  after: ReadonlySet<string>,
): PivotEditPlan {
  const removed = [...before].filter((id) => !after.has(id));
  return removed.length > 0 ? { ...plan, removedTables: new Set(removed) } : plan;
}

/** What undoes `rewrites`, once the tables are back. */
export function pivotRestores(rewrites: readonly PivotRewrite[]): DocumentOp[] {
  return rewrites.map(({ owner, before }) => ({
    op: "setPivot",
    sheet: owner,
    pivot: clonePivot(before),
  }));
}
