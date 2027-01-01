import type { Editor, Move } from "#grid/editor";

/** Safari ends the word before it sends the Enter that took it, and only this number tells. */
const KEY_OF_INPUT_METHOD = 229;

const MOVES: Readonly<Record<string, Move>> = {
  Enter: { by: "enter", down: 1, right: 0 },
  "Shift+Enter": { by: "enter", down: -1, right: 0 },
  Tab: { by: "tab", down: 0, right: 1 },
  "Shift+Tab": { by: "tab", down: 0, right: -1 },
  ArrowDown: { by: "arrow", down: 1, right: 0 },
  ArrowUp: { by: "arrow", down: -1, right: 0 },
  ArrowRight: { by: "arrow", down: 0, right: 1 },
  ArrowLeft: { by: "arrow", down: 0, right: -1 },
};

/** Gives keys to the editor or to the grid. What is only typed stays the browser's. */
export class Keyboard {
  readonly #editor: Editor;
  readonly #undo: () => void;
  /** An Escape that had nothing to end lets the next Tab leave the grid. */
  #mayLeave = false;

  constructor(editor: Editor, undo: () => void) {
    this.#editor = editor;
    this.#undo = undo;
  }

  press(event: KeyboardEvent): void {
    // The input method has the key, such as the Enter that takes its suggestion.
    if (event.isComposing || event.keyCode === KEY_OF_INPUT_METHOD) return;

    const mayLeave = this.#mayLeave;
    if (event.key !== "Shift") this.#mayLeave = false;
    if (event.key === "Tab" && mayLeave) return;

    const hasModifier = event.ctrlKey || event.altKey || event.metaKey;
    const move = MOVES[(event.shiftKey ? "Shift+" : "") + event.key];
    if (hasModifier) {
      // Alt+Enter and Ctrl+Enter have meanings of their own, which aren't built yet.
      if (event.key === "Enter") event.preventDefault();
      const isUndo = event.key.toLowerCase() === "z" && !event.altKey && !event.shiftKey;
      if (isUndo && !this.#editor.openDraft) {
        event.preventDefault();
        // A refused formula has changed nothing that could be taken back.
        this.#editor.inOrder(this.#undo, () => {});
      }
    } else if (move && !(move.by === "arrow" && this.#editor.keepsArrows)) {
      event.preventDefault();
      void this.#editor.enter(move);
    } else if (event.key === "Escape") {
      this.#mayLeave = !this.#editor.openDraft;
      this.#editor.cancel();
    }
  }
}
