import { commandOfKey, keyName } from "#grid/commands";
import type { Editor } from "#grid/editor";
import { arrow, enter, extendBy, type Step, tab } from "#grid/selection";

/** Safari ends the word before it sends the Enter that took it, and only this number tells. */
const KEY_OF_INPUT_METHOD = 229;

/** They enter what is typed, and then go on. */
const MOVES: Readonly<Record<string, Step>> = {
  Enter: enter(1),
  "Shift+Enter": enter(-1),
  Tab: tab(1),
  "Shift+Tab": tab(-1),
};

/** In a formula and in a text that was opened again, these move the caret. */
const ARROWS: Readonly<Record<string, Step>> = {
  ArrowDown: arrow(1, 0),
  ArrowUp: arrow(-1, 0),
  ArrowRight: arrow(0, 1),
  ArrowLeft: arrow(0, -1),
};

/** In any open text, these mark letters. */
const EXTENSIONS: Readonly<Record<string, Step>> = {
  "Shift+ArrowDown": extendBy(1, 0),
  "Shift+ArrowUp": extendBy(-1, 0),
  "Shift+ArrowRight": extendBy(0, 1),
  "Shift+ArrowLeft": extendBy(0, -1),
};

/** Gives keys to the editor or to the grid. What is only typed stays the browser's. */
export class Keyboard {
  readonly #editor: Editor;
  readonly #run: (commandId: string) => void;
  readonly #endPress: () => void;
  /** An Escape that had nothing to end lets the next Tab leave the grid. */
  #mayLeave = false;

  constructor(editor: Editor, run: (commandId: string) => void, endPress: () => void) {
    this.#editor = editor;
    this.#run = run;
    this.#endPress = endPress;
  }

  press(event: KeyboardEvent): void {
    // The input method has the key, such as the Enter that takes its suggestion.
    if (event.isComposing || event.keyCode === KEY_OF_INPUT_METHOD) return;

    const mayLeave = this.#mayLeave;
    if (event.key !== "Shift") this.#mayLeave = false;
    if (event.key === "Tab" && mayLeave) return;

    if (this.#isTaken(event)) event.preventDefault();
  }

  #isTaken(event: KeyboardEvent): boolean {
    const editor = this.#editor;
    const isTyping = editor.openDraft !== null;
    const name = keyName(event);

    const move = MOVES[name] ?? (editor.keepsArrows ? undefined : ARROWS[name]);
    if (move) {
      void editor.enter(move);
      return true;
    }
    if (name === "Mod+Enter") {
      void editor.enter(undefined, true);
      return true;
    }
    if (name === "Escape") {
      this.#mayLeave = !isTyping;
      this.#endPress();
      editor.cancel();
      return false;
    }
    if (isTyping) {
      if (name === "Alt+Enter") editor.insertLineBreak();
      const command = commandOfKey(event);
      const isHistory = command === "undo" || command === "redo";
      return event.key === "Enter" || (isHistory && !editor.mayGoBack(command));
    }

    const extension = EXTENSIONS[name];
    const command = commandOfKey(event);
    if (extension) editor.extend(extension);
    else if (command) this.#run(command);
    else if (name === "Backspace") editor.openEmpty();
    return extension !== undefined || command !== undefined || event.key === "Enter";
  }
}
