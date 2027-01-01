import { onSheet, selectionName } from "#grid/address";
import { Clipboard } from "#grid/clipboard";
import { type Command, commandWithId } from "#grid/commands";
import { Editor } from "#grid/editor";
import { type CommandResult, Edits } from "#grid/edits";
import { Keyboard } from "#grid/keyboard";
import { Notices } from "#grid/notices";
import { ShownCells } from "#grid/paint/shown-cells";
import type { PaintedStyle } from "#grid/paint/theme";
import { Pointer } from "#grid/pointer";
import { oneCell } from "#grid/selection";
import { type Cell, type GridState, typingIn, WatchedState } from "#grid/state";
import type { Viewport } from "#grid/viewport";
import type { GridReader } from "#workbook/engine";
import type { Workbook } from "#workbook/workbook";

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
  readonly #edits: Edits;
  readonly #reader: GridReader;
  readonly #end = new AbortController();
  readonly #stopListening: () => void;

  constructor(
    readonly workbook: Workbook,
    { element, field, notices }: GridParts,
    viewport: Viewport,
    cellsChanged: () => void,
  ) {
    const [sheet] = workbook.sheets;
    if (!sheet) throw new Error("A workbook has at least one sheet.");
    // A closed workbook throws here, before anything of the grid has changed.
    this.#reader = workbook.openReader();

    this.state = new WatchedState<GridState>({
      sheetId: sheet.id,
      selection: oneCell({ row: 0, column: 0 }),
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
    this.editor = new Editor(field, this.state, workbook, this.#edits, this.notices);
    const clipboard = new Clipboard(this.state, workbook, this.#edits, this.notices, this.editor);
    this.pointer = new Pointer(element, viewport, this.editor);
    const keyboard = new Keyboard(this.editor, (commandId) => void this.run(commandId));
    this.#stopListening = workbook.subscribe(cellsChanged);

    const { signal } = this.#end;
    field.addEventListener("keydown", (event) => keyboard.press(event), { signal });
    field.addEventListener("input", () => this.editor.takeTyped(), { signal });
    field.addEventListener("compositionstart", () => this.editor.startWord(), { signal });
    field.addEventListener("compositionend", () => this.editor.endWord(), { signal });
    field.addEventListener("paste", (event) => clipboard.paste(event), { signal });
    // Its button is gone after the press, and the keys have to go on in the cells.
    notices.addEventListener("click", () => field.focus({ preventScroll: true }), { signal });
    element.addEventListener("pointerdown", (event) => this.pointer.press(event), { signal });
    element.addEventListener("pointermove", (event) => this.pointer.move(event), { signal });
    element.addEventListener("pointerup", () => this.pointer.release(), { signal });
    element.addEventListener("pointercancel", () => this.pointer.release(), { signal });
  }

  /** Keys, menus and the app all come through here. What is being typed is entered first. */
  run(commandId: string, value?: unknown): Promise<CommandResult> {
    const command = commandWithId(commandId);
    void this.editor.enter();
    const { promise, resolve } = Promise.withResolvers<CommandResult>();
    const perform = this.#prepared(command, value);
    this.editor.inOrder(
      () => resolve(this.#edits.make(perform())),
      (problems) => resolve({ status: "refused", problems }),
    );
    return promise;
  }

  /** The cells are those that are selected now, but how they look is asked when its turn comes. */
  #prepared(command: Command, value: unknown): () => Promise<CommandResult> {
    const { workbook, editor } = this;
    if ("run" in command) {
      return async () => command.run({ workbook, select: (step) => editor.extend(step) });
    }

    const { sheetId } = this.state.current;
    const { selection } = typingIn(this.state.current);
    const target = onSheet(workbook.sheetWithId(sheetId), selectionName(selection));
    const { revision } = workbook;
    return () =>
      workbook.editPlaces(revision, () =>
        command.edits({ target, look: this.#lookOf(selection.activeCell), value }),
      );
  }

  #lookOf({ row, column }: Cell): PaintedStyle {
    const [cell] = ShownCells.read(this.view(Uint32Array.of(1, 1, row, column)));
    return JSON.parse(cell?.lookAt(0) ?? "{}");
  }

  view(parts: Uint32Array): Uint8Array {
    return this.workbook.view(this.#reader, this.state.current.sheetId, parts);
  }

  /** Answers may still come, and nobody draws them any more. */
  get hasEnded(): boolean {
    return this.#end.signal.aborted;
  }

  end(): void {
    if (this.hasEnded) return;
    this.#end.abort();
    this.#stopListening();
    this.workbook.closeReader(this.#reader);
  }
}
