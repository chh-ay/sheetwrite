// What every pivot dialog shares: the pivot it edits and the grid's dialog
// host, its OK and Cancel buttons, its alert line and titled groups, and the
// one commit that applies its change as an undo step. Part of the pivot
// dialogs' chunk (pivot-dialogs.ts and pivot-group-dialogs.ts).

import { alertDialog, type DialogHost } from "../dialog.js";
import { dialogHostOf } from "../grid-dialogs.js";
import type { SheetId } from "../types/coordinates.js";
import type { Grid } from "../types/grid.js";
import type { PivotDefinition } from "../types/pivot.js";
import type { ApplyTransactionResult } from "../types/transaction.js";
import { updatePivot } from "./pivot-update.js";

export const OK_CANCEL = [
  { label: "OK", value: "ok", default: true },
  { label: "Cancel", value: "cancel" },
] as const;

/** One pivot and what its dialogs read about it. */
export interface PivotContext {
  readonly grid: Grid;
  readonly host: DialogHost;
  readonly sheet: SheetId;
  readonly pivot: PivotDefinition;
  /** The source field names, by field index. */
  readonly headers: readonly string[];
}

/** Pivot `id` on `sheet` and its source field names; null without it or a dialog host. */
export function pivotContextOf(grid: Grid, sheet: SheetId, id: string): PivotContext | null {
  const host = dialogHostOf(grid);
  const pivot = grid.getPivots(sheet).find((candidate) => candidate.id === id);
  if (host === undefined || pivot === undefined) return null;
  const headers = grid.getPivotFields(sheet, id).map((field) => field.header);
  return { grid, host, sheet, pivot, headers };
}

/** A Data Model measure's name, by its ID. */
export function measureNames(grid: Grid): (id: string) => string {
  const measures = grid.store.getWorkbook().dataModel?.measures ?? [];
  return (id) => measures.find((measure) => measure.id === id)?.name ?? id;
}

/** An alert line under a dialog's fields, empty until a check fails. */
export function statusLine(): HTMLParagraphElement {
  const status = document.createElement("p");
  status.className = "sheetwrite-dialog-error";
  status.setAttribute("role", "alert");
  return status;
}

/** A read-only line such as Excel's "Source Name: Revenue". */
export function sourceLine(label: string, value: string): HTMLElement {
  const line = document.createElement("p");
  line.className = "sheetwrite-dialog-message";
  const name = document.createElement("span");
  name.className = "sheetwrite-dialog-label";
  name.textContent = `${label}: `;
  line.append(name, value);
  return line;
}

/** A titled group of controls, as Excel's Format and Grand Totals. */
export function dialogGroup(title: string, rows: readonly HTMLElement[]): HTMLFieldSetElement {
  const set = document.createElement("fieldset");
  set.className = "sheetwrite-dialog-group";
  const legend = document.createElement("legend");
  legend.className = "sheetwrite-dialog-heading";
  legend.textContent = title;
  set.append(legend, ...rows);
  return set;
}

const NOT_APPLIED = "The grid did not accept this change.";

/**
 * The reason the grid gave for not applying `result`, or null once it
 * applied. The dialogs open only on an editable grid, so a refusal is a
 * protection, a limit or an invalid definition. Kept here, so the panels'
 * DOM helpers stay in the panel chunk instead of a chunk shared with it.
 */
export function refusalOf(result: ApplyTransactionResult): string | null {
  if (result.status === "applied") return null;
  return result.status === "rejected" ? (result.issues[0]?.message ?? NOT_APPLIED) : NOT_APPLIED;
}

/** Commit `next` and report a refusal; returns whether it applied. */
export async function commitPivot(
  context: PivotContext,
  next: PivotDefinition,
  title: string,
): Promise<boolean> {
  const message = refusalOf(updatePivot(context.grid, context.sheet, next));
  if (message !== null) await alertDialog(context.host, { title, message });
  return message === null;
}
