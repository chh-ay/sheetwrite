import { cellName, cellOnSheet } from "#grid/address";
import { type CommandResult, type Edits, problemsOf } from "#grid/edits";
import type { NoticeContent, Notices } from "#grid/notices";
import {
  type Cell,
  type Draft,
  type GridState,
  type Place,
  typingCell,
  type WatchedState,
} from "#grid/state";
import { fillText, TEXTS } from "#grid/texts";
import type { Problem } from "#workbook/types";
import type { Workbook } from "#workbook/workbook";

/** Where the selection goes after an entry. */
export type Move =
  | { readonly by: "enter" | "tab" | "arrow"; readonly down: number; readonly right: number }
  | { readonly by: "pointer"; readonly to: Cell }
  | { readonly by: "nothing" };

const STAY: Move = { by: "nothing" };

interface Entry {
  readonly draft: Draft;
  /** The column for Enter before this entry, for when it comes back refused. */
  readonly enterColumn: number | null;
}

/** What a key has asked for that isn't a text, such as a paste or an undo. */
interface Request {
  readonly run: () => void;
  readonly giveUp: () => void;
}

/** One text field for the whole grid, which has the focus also while nobody types. */
export class Editor {
  readonly #field: HTMLTextAreaElement;
  readonly #state: WatchedState<GridState>;
  readonly #workbook: Workbook;
  readonly #edits: Edits;
  readonly #notices: Notices;
  /** A formula that waits for its answer. */
  #waiting: Promise<boolean> | null = null;
  /** Everything that came after that formula, in its order. */
  #later: (Entry | Request)[] = [];
  /** An input method has the field until its word is taken. */
  #word: PromiseWithResolvers<void> | null = null;
  /** The reference that the pointer put into the field last; the next one takes its place. */
  #reference: { readonly start: number; readonly end: number } | null = null;
  #lastId = 0;

  constructor(
    field: HTMLTextAreaElement,
    state: WatchedState<GridState>,
    workbook: Workbook,
    edits: Edits,
    notices: Notices,
  ) {
    this.#field = field;
    this.#state = state;
    this.#workbook = workbook;
    this.#edits = edits;
    this.#notices = notices;
    this.#fill("");
  }

  /** What the field holds, if somebody is typing. */
  get openDraft(): Draft | null {
    const { draft, nextCell, nextDraft } = this.#state.current;
    return nextCell ? nextDraft : draft;
  }

  /** Whether arrows belong to the text, and don't enter it. */
  get keepsArrows(): boolean {
    const draft = this.openDraft;
    return draft !== null && (draft.isReopened === true || isFormula(draft));
  }

  /** Whether a press on a cell puts its name into the formula. */
  get waitsForReference(): boolean {
    if (!this.openDraft) return false;
    const textBeforeCaret = this.#field.value.slice(0, this.#field.selectionStart);
    return this.#reference !== null || WAITS_FOR_REFERENCE.test(textBeforeCaret);
  }

  get hasReference(): boolean {
    return this.#reference !== null;
  }

  /** What a screen reader says about the field. */
  get label(): string {
    return fillText(TEXTS.editor.label, { cell: cellName(typingCell(this.#state.current)) });
  }

  /** The field's text has changed, by a key, an input method, a dictation or a command. */
  takeTyped(): void {
    this.#reference = null;
    const text = this.#field.value;
    if (text === "" && !this.openDraft) return;
    this.#state.update((state) => {
      const typed = this.openDraft;
      const draft = typed
        ? { ...typed, text }
        : this.#newDraft(state.sheetId, typingCell(state), text);
      return state.nextCell ? { nextDraft: draft } : { draft, draftProblems: [] };
    });
  }

  startWord(): void {
    this.#word = Promise.withResolvers();
  }

  endWord(): void {
    const word = this.#word;
    // Firefox sends the word's last input only after this event.
    setTimeout(() => {
      if (this.#word === word) this.#word = null;
      word?.resolve();
    });
  }

  /** Takes the word as it stands. An input method ends its work when the field loses the focus. */
  takeWord(): void {
    if (!this.#word) return;
    this.#field.blur();
    this.#field.focus({ preventScroll: true });
  }

  /** Puts a reference at the caret, or in place of the last one. */
  insertReference(name: string): void {
    const { selectionStart, selectionEnd } = this.#field;
    const { start, end } = this.#reference ?? { start: selectionStart, end: selectionEnd };
    this.#field.setRangeText(name, start, end, "end");
    this.takeTyped();
    this.#reference = { start, end: start + name.length };
  }

  cancel(): void {
    this.#fill("");
    this.#state.update(({ nextCell }) =>
      nextCell ? { nextDraft: null } : { draft: null, draftProblems: [] },
    );
  }

  /** Runs at once, or in its order after a formula that waits. */
  inOrder(run: () => void, giveUp: () => void): void {
    if (this.#waiting) this.#later.push({ run, giveUp });
    else run();
  }

  /**
   * Tells whether the text is in the workbook. A formula stays open until it's answered, and
   * what is typed meanwhile is entered after it.
   */
  enter(move: Move = STAY): Promise<boolean> {
    const { draft, activeCell, enterColumn } = this.#state.current;
    if (this.#waiting) {
      this.#enterLater(move);
      return this.#waiting;
    }

    const after = this.#after(activeCell, move, enterColumn);
    if (!draft) {
      this.#state.update(() => after);
      return Promise.resolve(true);
    }

    this.#fill("");
    if (isFormula(draft)) {
      this.#later = [{ draft, enterColumn }];
      this.#state.update(() => ({ nextCell: after.activeCell, enterColumn: after.enterColumn }));
      this.#waiting = this.#enterInOrder();
      return this.#waiting;
    }
    this.#state.update(({ sending }) => ({
      ...after,
      draft: null,
      draftProblems: [],
      sending: [...sending, draft],
    }));
    return this.#enterText(draft);
  }

  /**
   * Enters what is open and waits for every answer, also that of a paste or an undo. Tells
   * whether nothing was refused meanwhile and no text is left over.
   */
  async settle(): Promise<boolean> {
    const { refusedCount } = this.#edits;
    while (this.#state.current.draft || this.#edits.areWaiting || this.#word) {
      await this.#word?.promise;
      await this.enter();
      await this.#edits.settle();
      if (this.#edits.refusedCount > refusedCount) return false;
    }
    return !this.#state.current.notices.some(({ draft }) => draft);
  }

  /** Whether a cell that was chosen earlier surely is the same cell now. */
  isSameCell({ revision }: Place): boolean {
    return this.#workbook.keepsPlacesSince(revision);
  }

  /** Opens a refused text again: in its own cell, or in the selected one if the cells have moved. */
  async editAgain(noticeId: number): Promise<void> {
    while (this.#state.current.draft || this.#word) {
      await this.#word?.promise;
      if (!(await this.enter()) && this.#state.current.draft) return;
    }

    const { notices, sheetId, activeCell } = this.#state.current;
    const draft = notices.find(({ id }) => id === noticeId)?.draft;
    if (!draft) return;

    const place = this.isSameCell(draft) ? draft : { sheetId, cell: activeCell };
    this.#fill(draft.text);
    this.#field.focus({ preventScroll: true });
    this.#state.update(() => ({
      sheetId: place.sheetId,
      activeCell: place.cell,
      enterColumn: null,
      draft: { ...this.#newDraft(place.sheetId, place.cell, draft.text), isReopened: true },
      draftProblems: [],
      notices: notices.filter(({ id }) => id !== noticeId),
    }));
  }

  #fill(text: string): void {
    this.#field.value = text;
    this.#reference = null;
  }

  #enterLater(move: Move): void {
    const { nextDraft, enterColumn, sending } = this.#state.current;
    if (nextDraft) this.#later.push({ draft: nextDraft, enterColumn });
    this.#fill("");

    const after = this.#after(typingCell(this.#state.current), move, enterColumn);
    this.#state.update(() => ({
      nextCell: after.activeCell,
      enterColumn: after.enterColumn,
      nextDraft: null,
      sending: nextDraft ? [...sending, nextDraft] : sending,
    }));
  }

  /** The workbook answers in the order of the calls, so only a formula has to be waited for. */
  async #enterInOrder(): Promise<boolean> {
    for (let next = this.#later.shift(); next; next = this.#later.shift()) {
      if ("run" in next) next.run();
      else if (!isFormula(next.draft)) void this.#enterText(next.draft);
      else if (!(await this.#enterFormula(next))) return false;
    }

    this.#waiting = null;
    this.#state.update((state) => ({
      activeCell: typingCell(state),
      draft: state.nextDraft,
      nextCell: null,
      nextDraft: null,
    }));
    return true;
  }

  async #enterFormula({ draft, enterColumn }: Entry): Promise<boolean> {
    this.#state.update(({ sending }) => ({
      draft,
      draftProblems: [],
      activeCell: draft.cell,
      sending: sending.filter(({ id }) => id !== draft.id),
    }));
    // A refused one gets the field back, with its reasons beside it.
    const { status, problems } = await this.#send(draft, (result) =>
      result.status === "refused" ? null : problemsOf(result),
    );
    if (status !== "refused") return true;

    await this.#word?.promise;
    this.#openRefused(draft, problems);
    this.#state.update(() => ({ enterColumn }));
    return false;
  }

  /** The refused formula gets the field back, and every text that came after it gets a notice. */
  #openRefused(draft: Draft, problems: readonly Problem[]): void {
    const later = this.#later;
    this.#later = [];
    this.#waiting = null;
    const isSame = this.isSameCell(draft);
    if (!isSame) this.#notices.add(this.#offerOf(draft, problems));

    const { nextDraft } = this.#state.current;
    const texts = later.flatMap((step) => ("draft" in step ? [step.draft] : []));
    for (const text of nextDraft?.text ? [...texts, nextDraft] : texts) {
      const message = fillText(TEXTS.notices.afterRefused, { text: text.text });
      this.#notices.add({ message, problems, draft: text });
    }
    for (const step of later) if ("giveUp" in step) step.giveUp();

    this.#fill(isSame ? draft.text : "");
    this.#state.update(({ sending }) => ({
      draft: isSame ? draft : null,
      draftProblems: isSame ? problems : [],
      nextCell: null,
      nextDraft: null,
      sending: sending.filter((sent) => !texts.includes(sent)),
    }));
  }

  async #enterText(draft: Draft): Promise<boolean> {
    const { status } = await this.#send(draft, (result) =>
      result.status === "refused" ? this.#offerOf(draft, result.problems) : problemsOf(result),
    );
    this.#state.update(({ sending }) => ({ sending: sending.filter(({ id }) => id !== draft.id) }));
    return status !== "refused";
  }

  #send(
    { sheetId, cell, text, revision }: Draft,
    noticeOf: (result: CommandResult) => NoticeContent | null,
  ): Promise<CommandResult> {
    const target = cellOnSheet(this.#workbook.sheetWithId(sheetId), cell);
    const asked = this.#workbook.editPlaces(revision, { action: "enterText", target, text });
    return this.#edits.make(asked, noticeOf);
  }

  /** A refused text, to be edited again. */
  #offerOf(draft: Draft, problems: readonly Problem[]): NoticeContent {
    const { notEntered, cellsMoved } = TEXTS.notices;
    const isSame = this.isSameCell(draft);
    const sentence = fillText(isSame ? notEntered : cellsMoved, { text: draft.text });
    const reasons = isSame ? problems.map(({ message }) => message) : [];
    return { message: [sentence, ...reasons].join(" "), problems, draft };
  }

  #newDraft(sheetId: string, cell: Cell, text: string): Draft {
    this.#lastId += 1;
    return { id: this.#lastId, sheetId, cell, text, revision: this.#workbook.revision };
  }

  #after(
    cell: Cell,
    move: Move,
    enterColumn: number | null,
  ): Pick<GridState, "activeCell" | "enterColumn"> {
    if (move.by === "nothing") return { activeCell: cell, enterColumn };
    if (move.by === "pointer") return { activeCell: move.to, enterColumn: null };

    const { rowCount, columnCount } = this.#workbook.sheetWithId(this.#state.current.sheetId);
    const column = move.by === "enter" ? (enterColumn ?? cell.column) : cell.column;
    return {
      activeCell: {
        row: Math.min(Math.max(cell.row + move.down, 0), rowCount - 1),
        column: Math.min(Math.max(column + move.right, 0), columnCount - 1),
      },
      enterColumn: move.by === "tab" ? (enterColumn ?? cell.column) : null,
    };
  }
}

/** A formula that ends like this waits for a reference, a number or a name. */
const WAITS_FOR_REFERENCE = /^\s*=(.*[=(,+\-*/^&<>:;])?\s*$/s;

function isFormula({ text }: Draft): boolean {
  return text.trimStart().startsWith("=");
}
