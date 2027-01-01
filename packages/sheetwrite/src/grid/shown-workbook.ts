import { Clipboard } from "#grid/clipboard";
import { runCommand } from "#grid/commands";
import { Editor } from "#grid/editor";
import { type CommandResult, Edits } from "#grid/edits";
import { Keyboard } from "#grid/keyboard";
import { Notices } from "#grid/notices";
import { Pointer } from "#grid/pointer";
import { type GridState, WatchedState } from "#grid/state";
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
      activeCell: { row: 0, column: 0 },
      draft: null,
      enterColumn: null,
      draftProblems: [],
      nextCell: null,
      nextDraft: null,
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
    const pointer = new Pointer(element, viewport, this.editor);
    const keyboard = new Keyboard(this.editor, () => void this.undo());
    this.#stopListening = workbook.subscribe(cellsChanged);

    const { signal } = this.#end;
    field.addEventListener("keydown", (event) => keyboard.press(event), { signal });
    field.addEventListener("input", () => this.editor.takeTyped(), { signal });
    field.addEventListener("compositionstart", () => this.editor.startWord(), { signal });
    field.addEventListener("compositionend", () => this.editor.endWord(), { signal });
    field.addEventListener("paste", (event) => clipboard.paste(event), { signal });
    // Its button is gone after the press, and the keys have to go on in the cells.
    notices.addEventListener("click", () => field.focus({ preventScroll: true }), { signal });
    element.addEventListener("pointerdown", (event) => pointer.press(event), { signal });
    element.addEventListener("pointermove", (event) => pointer.move(event), { signal });
    element.addEventListener("pointerup", () => pointer.release(), { signal });
    element.addEventListener("pointercancel", () => pointer.release(), { signal });
  }

  undo(): Promise<CommandResult> {
    return runCommand("undo", { workbook: this.workbook, edits: this.#edits });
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
