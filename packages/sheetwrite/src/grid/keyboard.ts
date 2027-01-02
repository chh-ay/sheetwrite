import { commandOfKey, keyName } from "#grid/commands";
import type { Editor } from "#grid/editor";
import {
  arrow,
  dataEdge,
  enter,
  extendBy,
  extendToTarget,
  goTo,
  lastFilled,
  page,
  rowStart,
  sheetStart,
  type Step,
  tab,
  type Target,
} from "#grid/selection";
import type { Viewport } from "#grid/viewport";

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

/** With Shift, they extend the selection that far. */
const TARGETS: Readonly<Record<string, Target>> = {
  "Mod+ArrowDown": dataEdge(1, 0),
  "Mod+ArrowUp": dataEdge(-1, 0),
  "Mod+ArrowRight": dataEdge(0, 1),
  "Mod+ArrowLeft": dataEdge(0, -1),
  Home: rowStart,
  "Mod+Home": sheetStart,
  "Mod+End": lastFilled,
  PageDown: page(1),
  PageUp: page(-1),
};

const PAGES: Readonly<Record<string, number>> = { PageDown: 1, PageUp: -1 };

/** What a key does after the End key. */
const AFTER_END: Readonly<Record<string, string>> = {
  ArrowDown: "Mod+ArrowDown",
  ArrowUp: "Mod+ArrowUp",
  ArrowRight: "Mod+ArrowRight",
  ArrowLeft: "Mod+ArrowLeft",
  Home: "Mod+End",
};

/** They leave on what the End key has begun, as Ctrl with an arrow does (recorded). */
const KEEPS_END: Readonly<Record<string, true>> = {
  Shift: true,
  Control: true,
  Meta: true,
  Alt: true,
  Escape: true,
  PageDown: true,
  PageUp: true,
};

/** Gives keys to the editor or to the grid. What is only typed stays the browser's. */
export class Keyboard {
  readonly #editor: Editor;
  readonly #viewport: Viewport;
  readonly #run: (commandId: string) => void;
  readonly #endPress: () => void;
  /** An Escape that had nothing to end lets the next Tab leave the grid. */
  #mayLeave = false;
  /** End makes the next arrow go to the edge of the data. */
  #isAfterEnd = false;

  constructor(
    editor: Editor,
    viewport: Viewport,
    run: (commandId: string) => void,
    endPress: () => void,
  ) {
    this.#editor = editor;
    this.#viewport = viewport;
    this.#run = run;
    this.#endPress = endPress;
  }

  /** A press on the cells ends what a key has begun. */
  forgetEnd(): void {
    this.#isAfterEnd = false;
  }

  press(event: KeyboardEvent): void {
    // The input method has the key, such as the Enter that takes its suggestion.
    if (event.isComposing || event.keyCode === KEY_OF_INPUT_METHOD) return;
    if (this.#editor.isOpening && event.key !== "Escape") return event.preventDefault();

    const mayLeave = this.#mayLeave;
    const isAfterEnd = this.#isAfterEnd;
    if (event.key !== "Shift") this.#mayLeave = false;
    const isFarArrow = event.key.startsWith("Arrow") && (event.ctrlKey || event.metaKey);
    this.#isAfterEnd &&= isFarArrow || KEEPS_END[event.key] === true;
    if (event.key === "Tab" && mayLeave) return;

    if (this.#isTaken(event, isAfterEnd)) event.preventDefault();
  }

  #isTaken(event: KeyboardEvent, isAfterEnd: boolean): boolean {
    const editor = this.#editor;
    const isTyping = editor.openDraft !== null;
    const name = keyName(event);

    const farName = name.replace("Shift+", "");
    const target = TARGETS[isAfterEnd ? (AFTER_END[farName] ?? farName) : farName];
    if (target && !event.shiftKey && !editor.keepsArrows) {
      void editor.enter(goTo(target));
      this.#viewport.askForPages(PAGES[farName] ?? 0);
      return true;
    }
    const move = MOVES[name] ?? (editor.keepsArrows ? undefined : ARROWS[name]);
    if (move) {
      void editor.enter(move);
      return true;
    }
    if (name === "F2") {
      editor.editCell();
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

    if (name === "End") {
      this.#isAfterEnd = !isAfterEnd;
      return true;
    }
    const extension = target ? extendToTarget(target) : EXTENSIONS[name];
    const command = commandOfKey(event);
    if (extension) {
      editor.extend(extension);
      if (target) this.#viewport.askForPages(PAGES[farName] ?? 0);
    } else if (command) this.#run(command);
    else if (name === "Backspace") editor.openEmpty();
    return extension !== undefined || command !== undefined || event.key === "Enter";
  }
}
