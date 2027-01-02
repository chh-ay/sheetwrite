import type { TextBlock } from "#grid/clipboard";
import type { Selection } from "#grid/selection";
import type { Problem } from "#workbook/types";
import type { Moment } from "#workbook/workbook";

/** Counted from 0. */
export interface Cell {
  readonly row: number;
  readonly column: number;
}

/** A cell that somebody chose. Cells may have moved since then, so it's checked before use. */
export interface Place {
  readonly sheetId: string;
  readonly cell: Cell;
  readonly chosenAt: Moment;
}

/** A text that isn't in the workbook yet. Whoever waits keeps its `id`, never its cell. */
export interface Draft extends Place {
  readonly id: number;
  readonly text: string;
  /** Arrows move the caret and don't enter the text. */
  readonly keepsArrows?: boolean;
  /** The cell's own text. Unchanged it isn't entered, because a number has more digits than that. */
  readonly openedWith?: string;
}

export interface Notice {
  readonly id: number;
  readonly message: string;
  /** What the engine said, for the app. */
  readonly problems: readonly Problem[];
  /** A refused text, until the person has done something with it. */
  readonly draft?: Draft;
  /** It tells how the workbook is after a stop, so a later one takes its place. */
  readonly isAboutStop?: boolean;
  /** A paste that could fill the cells that aren't locked. */
  readonly paste?: Place & { readonly block: TextBlock };
}

/** Where somebody is, and what he types there. */
export interface Typing {
  readonly selection: Selection;
  readonly draft: Draft | null;
}

export interface GridState extends Typing {
  readonly sheetId: string;
  /** What is being typed, or a formula that waits for its answer. */
  readonly draft: Draft | null;
  /** Why the draft can't be entered as it is. */
  readonly draftProblems: readonly Problem[];
  /** Where one goes on while the draft is a formula that waits. */
  readonly next: Typing | null;
  /** Entered, not answered yet. */
  readonly sending: readonly Draft[];
  readonly notices: readonly Notice[];
}

/** Where somebody is now, also while a formula waits. */
export function typingIn(state: GridState): Typing {
  return state.next ?? state;
}

/** What is entered in the shown sheet and has no answer yet. */
export function waitingIn({ sheetId, draft, next, sending }: GridState): Draft[] {
  const waiting = draft && next ? [...sending, draft] : sending;
  return waiting.filter((entry) => entry.sheetId === sheetId);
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
