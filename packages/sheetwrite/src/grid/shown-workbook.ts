import { areasName, areaWithName, onSheet } from "#grid/address";
import { choose } from "#grid/choose";
import { Clipboard } from "#grid/clipboard";
import { type Command, commandWithId } from "#grid/commands";
import { Editor, type Picture } from "#grid/editor";
import { CHANGED, type CommandResult, Edits, problemsOfSelection, UNCHANGED } from "#grid/edits";
import { Keyboard } from "#grid/keyboard";
import { Notices } from "#grid/notices";
import { ShownCells } from "#grid/paint/shown-cells";
import type { PaintedStyle } from "#grid/paint/theme";
import { Pointer } from "#grid/pointer";
import { type Area, oneCell, type Selection, type Whole, withoutOverlaps } from "#grid/selection";
import { type Cell, type GridState, typingIn, WatchedState } from "#grid/state";
import { fillText, TEXTS } from "#grid/texts";
import type { Viewport } from "#grid/viewport";
import type { NumbersToShorten } from "#workbook/engine";
import type { EditResult } from "#workbook/types";
import type { Reopened, Workbook, WorkbookReader } from "#workbook/workbook";

export interface GridParts {
  /** Takes the pointer and the wheel. */
  readonly element: HTMLElement;
  readonly field: HTMLTextAreaElement;
  readonly notices: HTMLElement;
}

/**
 * Everything that belongs to one workbook in a grid. Another workbook gets a new one, so an
 * answer that comes late finds the old record and can't touch the new one.
 */
export class ShownWorkbook {
  readonly state: WatchedState<GridState>;
  readonly editor: Editor;
  readonly notices: Notices;
  readonly pointer: Pointer;
  readonly #parts: GridParts;
  readonly #viewport: Viewport;
  #picture: Picture;
  readonly #edits: Edits;
  readonly #reader: WorkbookReader;
  readonly #end = new AbortController();
  readonly #stopListening: () => void;

  constructor(
    readonly workbook: Workbook,
    parts: GridParts,
    viewport: Viewport,
    cellsChanged: () => void,
  ) {
    const [sheet] = workbook.sheets;
    if (!sheet) throw new Error("A workbook has at least one sheet.");
    // A closed workbook throws here, before anything of the grid has changed.
    this.#reader = workbook.openReader();
    this.#parts = parts;
    this.#viewport = viewport;
    const { element, field, notices } = parts;

    this.#picture = this.#pictureWith(workbook.mergesOf(sheet.id).map(areaWithName));
    this.state = new WatchedState<GridState>({
      sheetId: sheet.id,
      selection: oneCell({ row: 0, column: 0 }, this.#picture.merges, this.#picture.moment),
      draft: null,
      draftProblems: [],
      next: null,
      sending: [],
      notices: [],
    });
    this.notices = new Notices(notices, this.state, {
      isSameCell: (place) => this.editor.isSameCell(place),
      editAgain: (id) => void this.editor.editAgain(id),
      pasteOthers: (id) => void clipboard.pasteOthers(id),
    });
    this.#edits = new Edits(this.notices);
    this.editor = new Editor(
      field,
      this.state,
      workbook,
      this.#edits,
      this.notices,
      () => this.#picture,
      () => this.pointer.release(),
    );
    const clipboard = new Clipboard(this.state, workbook, this.#edits, this.notices, this.editor);
    this.pointer = new Pointer(element, viewport, this.editor);
    const keyboard = new Keyboard(
      this.editor,
      viewport,
      (commandId) => void this.run(commandId),
      () => this.pointer.release(),
    );
    this.#stopListening = workbook.subscribe((reopened) => {
      cellsChanged();
      const message = reopened && messageOf(reopened);
      if (message) this.notices.add({ message, problems: [], isAboutStop: true });
    });
    if (workbook.hasGivenUp) {
      this.notices.add({ message: TEXTS.notices.cantReopen, problems: [], isAboutStop: true });
    }

    const { signal } = this.#end;
    field.addEventListener("keydown", (event) => keyboard.press(event), { signal });
    const takeTyped = (event: Event): void =>
      this.editor.takeTyped((event as InputEvent).inputType === "historyUndo");
    field.addEventListener("input", takeTyped, { signal });
    field.addEventListener("compositionstart", () => this.editor.startWord(), { signal });
    field.addEventListener("compositionend", () => this.editor.endWord(), { signal });
    field.addEventListener("paste", (event) => clipboard.paste(event), { signal });
    // Its button is gone after the press, and the keys have to go on in the cells.
    notices.addEventListener("click", () => field.focus({ preventScroll: true }), { signal });
    element.addEventListener("pointerdown", () => keyboard.forgetEnd(), { signal });
    element.addEventListener("pointerdown", (event) => this.pointer.press(event), { signal });
    element.addEventListener("pointermove", (event) => this.pointer.move(event), { signal });
    element.addEventListener(
      "dblclick",
      (event) => {
        if (!notices.contains(event.target as Node)) this.pointer.pressTwice(event);
      },
      { signal },
    );
    // Comes after every end of a press, also when another element takes the pointer.
    element.addEventListener("lostpointercapture", (event) => this.pointer.lose(event), { signal });
  }

  /** The workbook has been read for a new picture. What is pressed from now on is chosen in it. */
  notePicture(): void {
    this.#picture = this.#pictureWith(this.editor.mergesOf(this.state.current.sheetId));
  }

  #pictureWith(merges: readonly Area[]): Picture {
    const { firstScrolling, pageRows } = this.#viewport;
    return { moment: this.workbook.moment, merges, firstScrolling, pageRows };
  }

  /** Keys, menus and the app all come through here. What is being typed is entered first. */
  async run(commandId: string, value?: unknown): Promise<CommandResult> {
    const command = commandWithId(commandId);
    if (this.hasEnded) return UNCHANGED;

    const { areas } = typingIn(this.state.current).selection;
    const question = "edits" in command ? command.question : undefined;
    if (question && value === undefined && !areas.every(({ whole }) => whole)) {
      const { element, field } = this.#parts;
      const chosen = await choose(question, element, this.#end.signal);
      if (this.hasEnded) return UNCHANGED;
      // The keys go on in the cells, whatever was chosen.
      field.focus({ preventScroll: true });
      return chosen === null ? UNCHANGED : this.run(commandId, chosen);
    }

    const entered = this.editor.enter();
    if ("select" in command) {
      this.editor.extend(command.select);
      // A refused formula opens again and brings its own selection back.
      return entered.then((isEntered) =>
        isEntered || !this.editor.openDraft ? CHANGED : UNCHANGED,
      );
    }
    const { promise, resolve } = Promise.withResolvers<CommandResult>();
    const perform = this.#prepared(command, value);
    this.editor.inOrder(
      () => resolve(perform()),
      (problems) => resolve({ status: "refused", problems }),
    );
    return promise;
  }

  /** The cells are those that are selected now, but how they look is asked when its turn comes. */
  #prepared(
    command: Exclude<Command, { select: unknown }>,
    value: unknown,
  ): () => Promise<CommandResult> {
    const { workbook } = this;
    if ("run" in command) return () => this.#edits.make(command.run(workbook));

    const { sheetId } = this.state.current;
    const { selection } = typingIn(this.state.current);
    const chosen = this.editor.chosen(sheetId, selection.areas, selection.chosenAt);
    const nameOf = (areas: readonly Area[]): string =>
      onSheet(workbook.sheetWithId(sheetId), areasName(withoutOverlaps(areas)));
    const cells = {
      target: nameOf(selection.areas),
      linesOf: (whole: Whole) => nameOf(selection.areas.map((area) => ({ ...area, whole }))),
      look: (): PaintedStyle => lookOf(workbook, sheetId, selection.activeCell),
      value,
    };
    return () => {
      const asked = workbook
        .editChosen(chosen, () => command.edits(cells))
        .then((result) => {
          this.#chooseAgain(selection, result);
          return result;
        });
      return this.#edits.make(asked, (result) => problemsOfSelection(result, !chosen.areSame()));
    };
  }

  /** What one's own command has moved is seen, so the same addresses are a new choice. */
  #chooseAgain(before: Selection, { status, version }: EditResult): void {
    const { moment } = this.workbook;
    if (status !== "changed" || moment.version !== version) return;

    this.state.update(({ selection }) =>
      selection === before ? { selection: { ...selection, chosenAt: moment } } : {},
    );
  }

  view(parts: Uint32Array): Uint8Array | null {
    return this.workbook.view(this.#reader, this.state.current.sheetId, parts);
  }

  readonly shortenNumbers = (asked: NumbersToShorten): string[] | null =>
    this.workbook.shortenNumbers(asked);

  /** Answers may still come, and nobody draws them any more. */
  get hasEnded(): boolean {
    return this.#end.signal.aborted;
  }

  end(): void {
    if (this.hasEnded) return;
    this.#end.abort();
    this.editor.stopOpening();
    this.#stopListening();
    this.workbook.closeReader(this.#reader);
  }
}

/** With a reader of its own, because a command may still wait when its grid is closed. */
function lookOf(workbook: Workbook, sheetId: string, { row, column }: Cell): PaintedStyle {
  const reader = workbook.openReader();
  try {
    const packed = workbook.view(reader, sheetId, Uint32Array.of(1, 1, row, column));
    return JSON.parse((packed && ShownCells.read(packed)[0]?.lookAt(0)) ?? "{}");
  } finally {
    workbook.closeReader(reader);
  }
}

/** Nothing has to be told when nothing is missing. */
function messageOf({ writtenAt, missingCount }: Reopened): string | null {
  const { cantReopen, reopened, reopenedWithoutOne } = TEXTS.notices;
  if (!writtenAt) return cantReopen;
  if (missingCount === 0) return null;
  return fillText(missingCount === 1 ? reopenedWithoutOne : reopened, {
    time: writtenAt.toLocaleString([], { dateStyle: "medium", timeStyle: "short" }),
    count: missingCount.toLocaleString(),
  });
}
