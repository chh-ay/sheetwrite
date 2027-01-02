import { areasName, areaWithName, cellName, onSheet } from "#grid/address";
import { type CommandResult, type Edits, problemsOf } from "#grid/edits";
import type { NoticeContent, Notices } from "#grid/notices";
import {
  type Area,
  areaBetween,
  cellArea,
  cutsMerges,
  enter,
  isOneCell,
  oneCell,
  type Selection,
  type SheetWithMerges,
  stay,
  type Step,
  withoutOverlaps,
} from "#grid/selection";
import { type Draft, type GridState, type Place, typingIn, type WatchedState } from "#grid/state";
import { fillText, TEXTS } from "#grid/texts";
import type { Problem } from "#workbook/types";
import type { ChosenCells, Moment, Workbook } from "#workbook/workbook";

interface Entry {
  readonly draft: Draft;
  /** What was selected when it was typed, for when it comes back refused. */
  readonly selection: Selection;
  /** Ctrl+Enter writes it into all of these. That ends with its answer, so it isn't in the draft. */
  readonly fills: boolean;
}

/** What a key has asked for that isn't a text, such as a paste or an undo. */
interface Request {
  readonly run: () => void;
  /** With the problems of the formula that was refused before it. */
  readonly giveUp: (problems: readonly Problem[]) => void;
}

/** What one sees, and so what a press or a key chooses from. The workbook may be newer. */
export interface Picture extends Pick<SheetWithMerges, "merges" | "firstScrolling" | "pageRows"> {
  readonly moment: Moment;
}

/** One text field for the whole grid, which has the focus also while nobody types. */
export class Editor {
  readonly #field: HTMLTextAreaElement;
  readonly #state: WatchedState<GridState>;
  readonly #workbook: Workbook;
  readonly #edits: Edits;
  readonly #notices: Notices;
  readonly #picture: () => Picture;
  readonly #endPress: () => void;
  /** A formula that waits for its answer. */
  #waiting: Promise<boolean> | null = null;
  /** Everything that came after that formula, in its order. */
  #later: (Entry | Request)[] = [];
  /** An input method has the field until its word is taken. */
  #word: PromiseWithResolvers<void> | null = null;
  /** What the field began with. */
  #filledWith = "";
  #canUndoTyping = false;
  /** Since the field was filled, also if it's undone by now. */
  #wasTyped = false;
  /** The reference that the pointer put into the field last; the next one takes its place. */
  #reference: { readonly start: number; readonly end: number } | null = null;
  #lastId = 0;
  /** A cell whose own text is on its way into the field. */
  #opening: object | null = null;
  #merges: { names: readonly string[]; areas: readonly Area[] } = { names: [], areas: [] };

  constructor(
    field: HTMLTextAreaElement,
    state: WatchedState<GridState>,
    workbook: Workbook,
    edits: Edits,
    notices: Notices,
    picture: () => Picture,
    endPress: () => void,
  ) {
    this.#field = field;
    this.#state = state;
    this.#workbook = workbook;
    this.#edits = edits;
    this.#notices = notices;
    this.#picture = picture;
    this.#endPress = endPress;
    this.#fill("");
  }

  /** What the field holds, if somebody is typing. */
  get openDraft(): Draft | null {
    return typingIn(this.#state.current).draft;
  }

  /** Whether arrows belong to the text, and don't enter it. */
  get keepsArrows(): boolean {
    const draft = this.openDraft;
    return draft !== null && (draft.keepsArrows === true || isFormula(draft));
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

  /**
   * Whether the browser may undo or redo in the field. Chromium and WebKit go on with the last
   * change in any other field of the page when this one has none.
   */
  mayGoBack(direction: "undo" | "redo"): boolean {
    return direction === "undo" ? this.#canUndoTyping : this.#wasTyped;
  }

  /** What a screen reader says about the field. */
  get label(): string {
    const { selection } = typingIn(this.#state.current);
    const cell = cellName(selection.activeCell);
    return isOneCell(selection)
      ? fillText(TEXTS.editor.label, { cell })
      : fillText(TEXTS.editor.labelInSelection, { cell, cells: areasName(selection.areas) });
  }

  /** The field's text has changed, by a key, an input method, a dictation or a command. */
  takeTyped(isUndo: boolean): void {
    this.#reference = null;
    const text = this.#field.value;
    this.#canUndoTyping = !isUndo || text !== this.#filledWith;
    // An undo in another field of the page can reach this one, too.
    this.#wasTyped ||= !isUndo;
    if (text === "" && !this.openDraft) return;
    this.#state.update((state) => {
      const typing = typingIn(state);
      const draft = typing.draft ? { ...typing.draft, text } : this.#newDraft(state, text);
      return state.next ? { next: { ...typing, draft } } : { draft, draftProblems: [] };
    });
  }

  /** Begins with an empty text in the active cell, as Backspace does. */
  openEmpty(): void {
    this.#open("");
  }

  /** Opens the active cell with its own text. In an open text, arrows change sides. */
  editCell(): void {
    const { draft, selection } = typingIn(this.#state.current);
    if (draft) {
      const changed = { ...draft, keepsArrows: !this.keepsArrows };
      this.#state.update(({ next }) =>
        next ? { next: { ...next, draft: changed } } : { draft: changed },
      );
      return;
    }
    const { sheetId } = this.#state.current;
    const opening = {};
    this.#opening = opening;
    // An input method or a dictation types without a key that the keyboard could stop.
    this.#field.readOnly = true;
    const open = async (): Promise<void> => {
      try {
        const text = await this.#workbook.inputText(sheetId, selection.activeCell);
        if (this.#opening !== opening || text === null) return;
        this.#fill(text);
        this.#open(text, { keepsArrows: true, openedWith: text });
      } finally {
        if (this.#opening === opening) this.stopOpening();
      }
    };
    this.inOrder(
      () => void open(),
      () => this.stopOpening(),
    );
  }

  /** Until the text is there, whatever is typed would replace it, so only Escape is taken. */
  get isOpening(): boolean {
    return this.#opening !== null;
  }

  stopOpening(): void {
    this.#opening = null;
    this.#field.readOnly = false;
  }

  #open(text: string, how: Pick<Draft, "keepsArrows" | "openedWith"> = {}): void {
    this.#state.update((state) => {
      const draft = { ...this.#newDraft(state, text), ...how };
      return state.next ? { next: { ...state.next, draft } } : { draft, draftProblems: [] };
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
    this.#field.setSelectionRange(start, end);
    this.#type(name);
    this.#reference = { start, end: start + name.length };
  }

  insertLineBreak(): void {
    this.#type("\n");
  }

  /** As if somebody typed it, so that the browser can undo it and tells `takeTyped`. */
  #type(text: string): void {
    this.#field.focus({ preventScroll: true });
    document.execCommand("insertText", false, text);
  }

  cancel(): void {
    this.stopOpening();
    this.#fill("");
    this.#state.update(({ next }) =>
      next ? { next: { ...next, draft: null } } : { draft: null, draftProblems: [] },
    );
  }

  /** Selects something else, but never while a text is open: it belongs to its cell. */
  extend(step: Step): void {
    if (this.openDraft) return;

    this.#state.update((state) => {
      const { moment } = this.#picture();
      const selection = step(typingIn(state).selection, this.#sheet, moment);
      return state.next ? { next: { selection, draft: null } } : { selection };
    });
  }

  /** Runs at once, or in its order after a formula that waits. */
  inOrder(run: Request["run"], giveUp: Request["giveUp"]): void {
    if (this.#waiting) this.#later.push({ run, giveUp });
    else run();
  }

  /**
   * Tells whether the text is in the workbook. A formula stays open until it's answered, and
   * what is typed meanwhile is entered after it. With `fills`, the text goes into all selected
   * cells.
   */
  enter(step: Step = stay, fills = false): Promise<boolean> {
    this.stopOpening();
    const { selection, draft } = typingIn(this.#state.current);
    const after = step(selection, this.#sheet, this.#picture().moment);
    const fillsMore = fills && !isOneCell(selection);
    const isUnchanged = draft?.openedWith === draft?.text && !fillsMore;
    const entry = draft && !isUnchanged ? { draft, selection, fills: fillsMore } : null;
    if (this.#waiting) {
      this.#enterLater(entry, after);
      return this.#waiting;
    }

    if (draft) this.#fill("");
    if (!entry) {
      this.#state.update(() => ({ selection: after, draft: null, draftProblems: [] }));
      return Promise.resolve(true);
    }
    if (isFormula(entry.draft)) {
      this.#later = [entry];
      this.#state.update(() => ({ next: { selection: after, draft: null } }));
      this.#waiting = this.#enterInOrder();
      return this.#waiting;
    }
    this.#state.update(({ sending }) => ({
      selection: after,
      draft: null,
      draftProblems: [],
      sending: [...sending, entry.draft],
    }));
    return this.#enterText(entry);
  }

  /**
   * Enters what is open and waits for every answer, also that of a paste or an undo. Tells
   * whether nothing was refused meanwhile and no text is left over.
   */
  async settle(): Promise<boolean> {
    const { refusedCount } = this.#edits;
    while (this.#state.current.draft || this.#edits.areWaiting || this.#word) {
      await this.#word?.promise;
      await this.#enterOpen();
      await this.#edits.settle();
      if (this.#edits.refusedCount > refusedCount) return false;
    }
    return !this.#state.current.notices.some(({ draft }) => draft);
  }

  /**
   * Cells that were chosen in a picture stay the same until one may have moved, or until merged
   * cells lie across them: nobody may write where one sees nothing of it.
   */
  chosen(sheetId: string, areas: readonly Area[], chosenAt: Moment): ChosenCells {
    const areSame = (): boolean =>
      this.#workbook.keepsPlacesSince(chosenAt) && !cutsMerges(areas, this.mergesOf(sheetId));
    return { chosenAt, areSame };
  }

  /** Whether a cell that was chosen earlier surely is the same cell now. */
  isSameCell({ sheetId, cell, chosenAt }: Place): boolean {
    return this.chosen(sheetId, [cellArea(cell)], chosenAt).areSame();
  }

  /** Opens a refused text again: in its own cell, or in the selected one if the cells have moved. */
  async editAgain(noticeId: number): Promise<void> {
    const { notices, sheetId } = this.#state.current;
    const draft = notices.find(({ id }) => id === noticeId)?.draft;
    if (!draft) return;

    // Noted now, because the selection goes on while the open text is entered.
    const { activeCell } = typingIn(this.#state.current).selection;
    const { moment, merges } = this.#picture();
    const place = this.isSameCell(draft)
      ? { sheetId: draft.sheetId, selection: oneCell(draft.cell, merges, draft.chosenAt) }
      : { sheetId, selection: oneCell(activeCell, merges, moment) };
    while (this.#state.current.draft || this.#word) {
      await this.#word?.promise;
      if (!(await this.#enterOpen()) && this.#state.current.draft) return;
    }

    this.#fill(draft.text);
    this.#field.focus({ preventScroll: true });
    this.#state.update((state) => {
      const shown = { ...state, ...place, next: null };
      return {
        ...shown,
        draft: { ...this.#newDraft(shown, draft.text), keepsArrows: true },
        draftProblems: [],
        notices: state.notices.filter(({ id }) => id !== noticeId),
      };
    });
  }

  /** As the Enter key does, so that what is typed meanwhile doesn't overwrite it. */
  #enterOpen(): Promise<boolean> {
    return this.enter(this.openDraft ? enter(1) : stay);
  }

  #fill(text: string): void {
    this.#field.value = text;
    this.#filledWith = text;
    this.#canUndoTyping = false;
    this.#wasTyped = false;
    this.#reference = null;
  }

  get #sheet(): SheetWithMerges {
    const { sheetId } = this.#state.current;
    const { merges, firstScrolling, pageRows } = this.#picture();
    return {
      ...this.#workbook.sheetWithId(sheetId),
      merges,
      firstScrolling,
      pageRows,
      lastFilledCell: () => this.#workbook.lastFilledCell(sheetId),
      dataEdge: (cell, down, right) => {
        const line = this.#workbook.dataEdge(sheetId, cell, { down, right });
        if (line === null) return cell;
        return down === 0 ? { ...cell, column: line } : { ...cell, row: line };
      },
      currentRegion: ({ row, column }) => {
        const region = this.#workbook.currentRegion(sheetId, row, column);
        if (!region) return null;
        const [top = row, left = column, bottom = row, right = column] = Array.from(region);
        return areaBetween({ row: top, column: left }, { row: bottom, column: right }, null);
      },
    };
  }

  /** As they are now, also if one doesn't see it yet. */
  mergesOf(sheetId: string): readonly Area[] {
    const names = this.#workbook.mergesOf(sheetId);
    if (names !== this.#merges.names) this.#merges = { names, areas: names.map(areaWithName) };
    return this.#merges.areas;
  }

  #enterLater(entry: Entry | null, after: Selection): void {
    if (entry) this.#later.push(entry);
    this.#fill("");

    this.#state.update(({ sending }) => ({
      next: { selection: after, draft: null },
      sending: entry ? [...sending, entry.draft] : sending,
    }));
  }

  /** The workbook answers in the order of the calls, so only a formula has to be waited for. */
  async #enterInOrder(): Promise<boolean> {
    for (let next = this.#later.shift(); next; next = this.#later.shift()) {
      if ("run" in next) next.run();
      else if (!isFormula(next.draft)) void this.#enterText(next);
      else if (!(await this.#enterFormula(next))) return false;
    }

    this.#waiting = null;
    this.#state.update((state) => ({ ...typingIn(state), next: null }));
    return true;
  }

  async #enterFormula(entry: Entry): Promise<boolean> {
    const { draft, selection } = entry;
    this.#state.update(({ sending }) => ({
      draft,
      draftProblems: [],
      selection,
      sending: sending.filter(({ id }) => id !== draft.id),
    }));
    // A refused one gets the field back, with its reasons beside it.
    const { status, problems } = await this.#send(entry, (result) =>
      result.status === "refused" ? null : problemsOf(result),
    );
    if (status !== "refused") return true;

    await this.#word?.promise;
    this.#openRefused(entry, problems);
    return false;
  }

  /** The refused formula gets the field back, and every text that came after it gets a notice. */
  #openRefused(entry: Entry, problems: readonly Problem[]): void {
    const { draft } = entry;
    const later = this.#later;
    this.#later = [];
    this.#waiting = null;
    // A pointer that is still held began from a selection that is gone now.
    this.#endPress();
    const isSame = this.#cellsOf(entry).areSame();
    if (!isSame) this.#notices.add(this.#offerOf(entry, problems));

    const open = this.#state.current.next?.draft;
    const texts = later.flatMap((step) => ("draft" in step ? [step.draft] : []));
    for (const text of open?.text ? [...texts, open] : texts) {
      const message = fillText(TEXTS.notices.afterRefused, { text: text.text });
      this.#notices.add({ message, problems, draft: text });
    }
    for (const step of later) if ("giveUp" in step) step.giveUp(problems);

    this.#fill(isSame ? draft.text : "");
    this.#state.update(({ sending }) => ({
      draft: isSame ? draft : null,
      draftProblems: isSame ? problems : [],
      next: null,
      sending: sending.filter((sent) => !texts.includes(sent)),
    }));
  }

  async #enterText(entry: Entry): Promise<boolean> {
    const { draft } = entry;
    const { status } = await this.#send(entry, (result) =>
      result.status === "refused" ? this.#offerOf(entry, result.problems) : problemsOf(result),
    );
    this.#state.update(({ sending }) => ({ sending: sending.filter(({ id }) => id !== draft.id) }));
    return status !== "refused";
  }

  #cellsOf({ draft: { sheetId, cell, chosenAt }, selection, fills }: Entry): ChosenCells {
    return this.chosen(sheetId, fills ? selection.areas : [cellArea(cell)], chosenAt);
  }

  #send(
    entry: Entry,
    noticeOf: (result: CommandResult) => NoticeContent | null,
  ): Promise<CommandResult> {
    const { draft, selection, fills } = entry;
    const { sheetId, cell, text } = draft;
    // A formula is written for the first cell that is named, so that one is the active one.
    const areas = withoutOverlaps(fills ? selection.areas : [], cell);
    const target = onSheet(this.#workbook.sheetWithId(sheetId), areasName(areas));
    const asked = this.#workbook.editChosen(this.#cellsOf(entry), () => [
      { action: "enterText", target, text },
    ]);
    return this.#edits.make(asked, noticeOf);
  }

  /** A refused text, to be edited again. */
  #offerOf(entry: Entry, problems: readonly Problem[]): NoticeContent {
    const { draft } = entry;
    const { notEntered, cellsMoved } = TEXTS.notices;
    const isSame = this.#cellsOf(entry).areSame();
    const sentence = fillText(isSame ? notEntered : cellsMoved, { text: draft.text });
    const reasons = isSame ? problems.map(({ message }) => message) : [];
    return { message: [sentence, ...reasons].join(" "), problems, draft };
  }

  #newDraft(state: GridState, text: string): Draft {
    const { activeCell, chosenAt } = typingIn(state).selection;
    const { sheetId } = state;
    this.#lastId += 1;
    return { id: this.#lastId, sheetId, cell: activeCell, text, chosenAt };
  }
}

/** A formula that ends like this waits for a reference, a number or a name. */
const WAITS_FOR_REFERENCE = /^\s*=(.*[=(,+\-*/^&<>:;])?\s*$/s;

function isFormula({ text }: Draft): boolean {
  return text.trimStart().startsWith("=");
}
