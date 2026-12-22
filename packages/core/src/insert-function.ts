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

interface TextAndCaret {
  readonly text: string;
  readonly caret: number;
}

/** What Cancel puts back: the edit that was open, or null for one the command opened, which it ends. */
type Before = TextAndCaret | null;

/** The formula the command works on. */
interface Draft extends TextAndCaret {
  readonly before: Before;
}

/** The grids whose command is loading its code or asks for a function; a second run waits for none. */
const RUNNING = new WeakSet<Grid>();

/** An open Function Arguments, and the call it shows: its cell, and where its name starts in the formula. */
interface Session {
  readonly before: Before;
  readonly cell: CellAddress;
  readonly from: number;
  readonly name: string;
}

/** The Function Arguments open on each grid. */
const OPEN = new WeakMap<Grid, Session>();

/**
 * The open edit, or a new one on the active cell: its formula with the caret
 * in the last call, else a new `=` in the place of its value, as in Excel.
 * Null when there is nothing to do: typed text that is no formula, or a cell
 * that cannot be edited.
 */
function begin(channel: EditDraftChannel, stored: string): Draft | null {
  const open = channel.read();
  if (open !== null && open.text !== "") {
    return open.text.startsWith("=") ? { ...open, before: open } : null;
  }

  const text = stored.startsWith("=") && open === null ? stored : "=";
  const last_end = text.lastIndexOf(")");
  const caret = last_end < 0 ? text.length : last_end;
  return channel.setText(text, caret, caret) ? { text, caret, before: open } : null;
}

function take_back(channel: EditDraftChannel, before: Before): void {
  if (before === null) {
    channel.cancel();
    return;
  }

  channel.setText(before.text, before.caret, before.caret);
  channel.focus();
}

function open_arguments(
  panels: Panels,
  grid: Grid,
  channel: EditDraftChannel,
  cell: CellAddress,
  fn: FormulaFunctionMetadata,
  formula: { readonly text: string; readonly from: number },
  draft: Draft,
): void {
  // In place of an open panel, this one goes on with its edit, and Cancel
  // takes back what both did.
  const replaced = OPEN.get(grid);
  const session: Session = {
    before: replaced === undefined ? draft.before : replaced.before,
    cell,
    from: formula.from,
    name: fn.name,
  };
  OPEN.set(grid, session);

  const on_close = (cancelled: boolean): void => {
    if (OPEN.get(grid) !== session) return;

    OPEN.delete(grid);
    if (!cancelled) return;

    // The user's own edit comes back after the panel, which gives the focus to the grid as it closes.
    if (session.before === null) take_back(channel, null);
    else queueMicrotask(() => take_back(channel, session.before));
  };

  panels.openFunctionArguments(grid, { draft: channel, cell, fn, ...formula, onClose: on_close });
}

function is_same_cell(left: CellAddress, right: CellAddress): boolean {
  return left.sheet === right.sheet && left.row === right.row && left.col === right.col;
}

/** Run Insert Function on `cell`, or on its open edit, while it is `grid`'s active cell. */
export async function insertFunction(grid: Grid, cell: CellAddress): Promise<void> {
  if (RUNNING.has(grid)) return;

  RUNNING.add(grid);
  try {
    await run(grid, cell);
  } finally {
    RUNNING.delete(grid);
  }
}

async function run(grid: Grid, cell: CellAddress): Promise<void> {
  const channel = editDraftFor(grid);
  const host = await loadDialogHost(grid);
  if (channel === undefined || host === undefined) return;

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

  // Meanwhile the user may have moved on, and the cell's text may have changed.
  const active = grid.getActiveCellInput();
  if (active === null || !is_same_cell(active.address, cell)) return;

  const draft = begin(channel, active.text);
  if (draft === null) return;

  const { text, caret } = draft;
  const analysis = analyzeFormula(text, caret, functions);
  if (analysis.call?.function !== undefined) {
    const { from, function: fn } = analysis.call;
    // The open panel knows which commas it added itself; a new one would take them for the user's.
    const open = OPEN.get(grid);
    if (open?.from === from && open.name === fn.name && is_same_cell(open.cell, cell)) return;

    open_arguments(panels, grid, channel, cell, fn, { text, from }, draft);
    return;
  }

  const fn = await insertFunctionDialog(host, functions);
  // The edit ended or changed behind the dialog, by the host's code or another user's.
  if (channel.read()?.text !== text) return;

  if (fn === null) {
    take_back(channel, draft.before);
    return;
  }

  // The start of a name typed before the caret gives way to the chosen one.
  const from = analysis.completion?.from ?? caret;
  const to = analysis.completion?.to ?? caret;
  const next = `${text.slice(0, from)}${fn.name}()${text.slice(to)}`;
  open_arguments(panels, grid, channel, cell, fn, { text: next, from }, draft);
}
