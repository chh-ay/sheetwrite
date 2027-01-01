import type { TextBlock } from "#grid/clipboard";
import type { Problem } from "#workbook/types";

/** Counted from 0. */
export interface Cell {
  readonly row: number;
  readonly column: number;
}

/** A cell that somebody chose. Cells may have moved after `revision`, so it's checked before use. */
export interface Place {
  readonly sheetId: string;
  readonly cell: Cell;
  readonly revision: number;
}

/** A text that isn't in the workbook yet. Whoever waits keeps its `id`, never its cell. */
export interface Draft extends Place {
  readonly id: number;
  readonly text: string;
  /** It was opened with its text, so that arrows move the caret and don't enter it. */
  readonly isReopened?: boolean;
}

export interface Notice {
  readonly id: number;
  readonly message: string;
  /** What the engine said, for the app. */
  readonly problems: readonly Problem[];
  /** A refused text, until the person has done something with it. */
  readonly draft?: Draft;
  /** A paste that could fill the cells that aren't locked. */
  readonly paste?: Place & { readonly block: TextBlock };
}

export interface GridState {
  readonly sheetId: string;
  readonly activeCell: Cell;
  /** Where Tab began in this row; Enter goes back to this column. */
  readonly enterColumn: number | null;
  /** What is being typed. */
  readonly draft: Draft | null;
  /** Why the draft can't be entered as it is. */
  readonly draftProblems: readonly Problem[];
  /** Where the next text goes, while the draft is a formula that waits for its answer. */
  readonly nextCell: Cell | null;
  /** What is being typed there. */
  readonly nextDraft: Draft | null;
  /** Entered, not answered yet. */
  readonly sending: readonly Draft[];
  readonly notices: readonly Notice[];
}

/** The cell where somebody types now, also while a formula waits. Nobody reads the two apart. */
export function typingCell({ nextCell, activeCell }: GridState): Cell {
  return nextCell ?? activeCell;
}

/** A record that is replaced as a whole. */
export class WatchedState<Value extends object> {
  #current: Value;
  readonly #listeners = new Set<() => void>();

  constructor(first: Value) {
    this.#current = first;
  }

  get current(): Value {
    return this.#current;
  }

  /** Takes a function of the newest state, so that a late answer can't bring back an old one. */
  update(change: (current: Value) => Partial<Value>): void {
    this.#current = { ...this.#current, ...change(this.#current) };
    for (const listener of this.#listeners) listener();
  }

  subscribe(listener: () => void): () => void {
    this.#listeners.add(listener);
    return () => this.#listeners.delete(listener);
  }
}
