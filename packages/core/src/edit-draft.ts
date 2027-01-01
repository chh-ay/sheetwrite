import type { EditNavigate } from "./editor.js";
import type { Grid } from "./types/grid.js";

/**
 * The cell edit's draft, shared by the cell editor and the shell's formula
 * bar. Internal: the package entries do not export it.
 */
export interface EditDraftSink {
  /** The cell editor's text, when it opens and on every change the user makes in it. */
  text(value: string): void;
  /** The cell edit closed, committed or cancelled. */
  end(): void;
  /**
   * Edit the active cell of a row the view hides (see `Grid.goToCell`), which
   * has no cell editor: take the focus and start from `initial` typed, or
   * from the cell's text with `null` (F2). False when the sink cannot.
   */
  edit?(initial: string | null): boolean;
  /** Rows arrived from the data source, perhaps the active cell's. */
  rowsLoaded?(): void;
}

/** What the shell's formula bar uses to type the cell's draft. */
export interface EditDraftChannel {
  /** Hear the cell editor's draft; returns the unsubscribe. */
  subscribe(listener: EditDraftSink): () => void;
  /**
   * Show `text`, typed in the bar, in the cell editor with the bar's caret,
   * opening it without focus when no edit is open. `beforeReference` goes in
   * front of a cell reference picked next, and nowhere else. False when the
   * cell cannot be edited as text.
   */
  setText(
    text: string,
    selectionStart: number,
    selectionEnd: number,
    beforeReference?: string,
  ): boolean;
  /**
   * The open cell editor's text and caret, and whether its last change was a
   * picked cell; null when no text is edited in the cell.
   */
  read(): { readonly text: string; readonly caret: number; readonly isPointing: boolean } | null;
  /** Run a shortcut that also works during an edit; false when `event` is none. */
  key(event: KeyboardEvent): boolean;
  /** Give the open cell editor the keys. */
  focus(): void;
  /**
   * Commit the open cell edit and move as the key does; without `navigate`, as
   * Excel's Enter button does. False when the edit stays open because its
   * formula does not parse; the user is told why.
   */
  commit(navigate?: EditNavigate): boolean;
  cancel(): void;
}

/** Channels by grid, so the shell built outside the grid finds its grid's draft. */
const channels = new WeakMap<Grid, EditDraftChannel>();

export function registerEditDraft(grid: Grid, channel: EditDraftChannel): void {
  channels.set(grid, channel);
}

/** The draft channel of a built-in grid; undefined for another `Grid` implementation. */
export function editDraftFor(grid: Grid): EditDraftChannel | undefined {
  return channels.get(grid);
}
