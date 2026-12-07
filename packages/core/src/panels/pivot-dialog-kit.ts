// What every pivot dialog shares: the pivot it edits and the grid's dialog
// host with the dialog shell, its OK and Cancel buttons, its alert line and
// titled groups, and the one commit that applies its change as an undo
// step. Part of the pivot dialogs' chunk (pivot-dialogs.ts and
// pivot-group-dialogs.ts).

import type { DialogHost } from "../dialog-host.js";
import { h } from "../dom.js";
import { loadDialogHost } from "../grid-dialogs.js";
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

/**
 * Pivot `id` on `sheet`, its source field names and the grid's dialog host
 * with the shell loaded; null without the pivot or a dialog host.
 */
export async function loadPivotContext(
  grid: Grid,
  sheet: SheetId,
  id: string,
): Promise<PivotContext | null> {
  const host = await loadDialogHost(grid);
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
  return h("p", { className: "sheetwrite-dialog-error", role: "alert" });
}

/** A read-only line such as Excel's "Source Name: Revenue". */
export function sourceLine(label: string, value: string): HTMLElement {
  return h(
    "p",
    "sheetwrite-dialog-message",
    h("span", "sheetwrite-dialog-label", `${label}: `),
    value,
  );
}

/** A titled group of controls, as Excel's Format and Grand Totals. */
export function dialogGroup(title: string, rows: readonly HTMLElement[]): HTMLFieldSetElement {
  return h(
    "fieldset",
    "sheetwrite-dialog-group",
    h("legend", "sheetwrite-dialog-heading", title),
    ...rows,
  );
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
  if (message !== null) await context.host.code.alertDialog(context.host, { title, message });
  return message === null;
}
