// Insert Function, for the formula bar's fx button and the ribbon: Excel's
// two steps. With the caret in a call it opens that call's arguments; else it
// asks for a function, writes its call at the caret and opens the arguments.
// It loads on first use.

import { type EditDraftChannel, editDraftFor } from "./edit-draft.js";
import { analyzeFormula } from "./formula-analysis.js";
import { storeFunctions } from "./functions/function-list.js";
import type { FormulaFunctionMetadata } from "./functions/types.js";
import { loadDialogHost } from "./grid-dialogs.js";
import { insertFunctionDialog } from "./insert-function-dialog.js";
import { loadPanels } from "./panels/panel-loader.js";
import { isAbortError } from "./scope.js";
import type { CellAddress } from "./types/coordinates.js";
import type { Grid } from "./types/grid.js";

type Panels = Awaited<ReturnType<typeof loadPanels>>;

/** The formula the command works on. */
interface Draft {
  readonly text: string;
  readonly caret: number;
  /** Whether the command opened the edit, so cancelling it ends the edit too. */
  readonly began: boolean;
}

/**
 * The open edit, or a new one on the active cell: its formula with the caret
 * in the last call, else a new `=` in the place of its value, as in Excel.
 * Null when there is nothing to do: typed text that is no formula, or a cell
 * that cannot be edited.
 */
function begin(channel: EditDraftChannel, stored: string): Draft | null {
  const open = channel.read();
  if (open !== null && open.text !== "") {
    return open.text.startsWith("=") ? { ...open, began: false } : null;
  }

  const text = stored.startsWith("=") && open === null ? stored : "=";
  const last_end = text.lastIndexOf(")");
  const caret = last_end < 0 ? text.length : last_end;
  return channel.setText(text, caret, caret) ? { text, caret, began: open === null } : null;
}

function open_arguments(
  panels: Panels,
  grid: Grid,
  channel: EditDraftChannel,
  cell: CellAddress,
  fn: FormulaFunctionMetadata,
  formula: { readonly text: string; readonly from: number },
  before: Draft,
): void {
  const cancel = (): void => {
    if (before.began) {
      channel.cancel();
      return;
    }
    // After the panel, which gives the focus to the grid as it closes.
    queueMicrotask(() => {
      channel.setText(before.text, before.caret, before.caret);
      channel.focus();
    });
  };

  panels.openFunctionArguments(grid, { draft: channel, cell, fn, ...formula, onCancel: cancel });
}

/** Run Insert Function on `grid`'s active cell or its open edit. */
export async function insertFunction(grid: Grid): Promise<void> {
  const channel = editDraftFor(grid);
  const active = grid.getActiveCellInput();
  const host = await loadDialogHost(grid);
  if (channel === undefined || active === null || host === undefined) return;

  // Both before the edit begins, so nothing waits between the two steps.
  const [functions, panels] = await Promise.all([
    storeFunctions(grid.store),
    loadPanels(grid).catch((error: unknown) => {
      if (isAbortError(error)) return null;
      throw error;
    }),
  ]);
  // The grid was destroyed while they loaded.
  if (panels === null) return;

  const draft = begin(channel, active.text);
  if (draft === null) return;

  const { text, caret } = draft;
  const analysis = analyzeFormula(text, caret, functions);
  if (analysis.call?.function !== undefined) {
    const { from, function: fn } = analysis.call;
    open_arguments(panels, grid, channel, active.address, fn, { text, from }, draft);
    return;
  }

  const fn = await insertFunctionDialog(host, functions);
  if (fn === null) {
    if (draft.began) channel.cancel();
    else channel.focus();
    return;
  }

  // The start of a name typed before the caret gives way to the chosen one.
  const from = analysis.completion?.from ?? caret;
  const to = analysis.completion?.to ?? caret;
  const next = `${text.slice(0, from)}${fn.name}()${text.slice(to)}`;
  open_arguments(panels, grid, channel, active.address, fn, { text: next, from }, draft);
}
