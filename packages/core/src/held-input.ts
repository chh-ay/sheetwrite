/** Input that a grid can't act on yet, because it still starts or a command's code loads. */

import type { ProgressTask } from "./types/notice.js";

/** A key, or a function for anything else. */
type InputStep = KeyboardEvent | (() => void);

interface HeldInputHost {
  readonly element: HTMLElement;
  /** What the grid does for a key pressed on it. */
  actOnKey(key: KeyboardEvent): void;
  showWait(): ProgressTask;
}

const CHARACTER = /^.$/u;

/** The keys that act on the grid beside the keymap's, always or only without Ctrl, Alt and Cmd. */
const GRID_KEYS: Readonly<Record<string, "always" | "plain">> = {
  ArrowDown: "always",
  ArrowUp: "always",
  ArrowLeft: "always",
  ArrowRight: "always",
  PageDown: "always",
  PageUp: "always",
  Home: "always",
  End: "always",
  F2: "always",
  Escape: "always",
  Enter: "plain",
  Tab: "plain",
  Backspace: "plain",
};
/** The keys that only the cell editor or its text field acts on, beside characters. */
const EDITOR_KEYS: Readonly<Record<string, true>> = {
  Backspace: true,
  Delete: true,
  Enter: true,
  F4: true,
  Dead: true,
  Process: true,
};

/** Whether a text field takes the key as text, also one that AltGr or a Mac's Option makes, such as @. */
function types_character({ key, ctrlKey, metaKey, altKey }: KeyboardEvent): boolean {
  if (!CHARACTER.test(key) || metaKey) return false;
  return altKey ? !/[a-z0-9]/i.test(key) : !ctrlKey;
}

/** Does what the browser does in a field for a real key press only; false for a key it can't do. */
function edit_field(field: HTMLInputElement | HTMLTextAreaElement, key: KeyboardEvent): boolean {
  const { value } = field;
  let end = field.selectionEnd ?? value.length;
  let start = field.selectionStart ?? end;
  const left = start - (Array.from(value.slice(0, start)).at(-1)?.length ?? 0);
  const right = end + (Array.from(value.slice(end))[0]?.length ?? 0);
  const data = types_character(key) ? key.key : null;
  let inputType = "insertText";

  if (data === null) {
    const has_command = key.ctrlKey || key.metaKey;
    if (has_command && key.key.toLowerCase() === "a" && !key.altKey && !key.shiftKey) {
      field.select();
      return true;
    }
    if (has_command || key.altKey) return false;
    if (key.key === "Backspace") {
      inputType = "deleteContentBackward";
      if (start === end) start = left;
    } else if (key.key === "Delete") {
      inputType = "deleteContentForward";
      if (start === end) end = right;
    } else {
      return move_caret(field, key, { start, end, left, right });
    }
  }
  field.setRangeText(data ?? "", start, end, "end");
  field.dispatchEvent(new InputEvent("input", { bubbles: true, inputType, data }));
  return true;
}

/** Left and Right, also with Shift. `left` and `right`: one character outside the selection. */
function move_caret(
  field: HTMLInputElement | HTMLTextAreaElement,
  { key, shiftKey }: KeyboardEvent,
  { start, end, left, right }: Record<"start" | "end" | "left" | "right", number>,
): boolean {
  const is_left = key === "ArrowLeft";
  if (!is_left && key !== "ArrowRight") return false;
  // Where text runs from right to left, the browser alone knows which character is next.
  if (getComputedStyle(field).direction === "rtl") return false;
  if (!shiftKey) {
    const caret = start === end ? (is_left ? left : right) : is_left ? start : end;
    field.setSelectionRange(caret, caret);
    return true;
  }
  const is_backward = start === end ? is_left : field.selectionDirection === "backward";
  if (is_backward) {
    const inside = start + (Array.from(field.value.slice(start))[0]?.length ?? 0);
    field.setSelectionRange(is_left ? left : inside, end, "backward");
  } else {
    const inside = end - (Array.from(field.value.slice(0, end)).at(-1)?.length ?? 0);
    field.setSelectionRange(start, is_left ? inside : right, "forward");
  }
  return true;
}

export class HeldInput {
  private readonly steps: InputStep[] = [];
  private state: "ready" | "starting" | "replaying" = "ready";
  private loads = 0;
  private loaded: PromiseWithResolvers<void> | undefined;
  private clipboard: Promise<boolean> | undefined;
  private wait: ProgressTask | undefined;
  private is_closed = false;
  /** The events of a step are being sent now. */
  isActing = false;

  constructor(private readonly host: HeldInputHost) {}

  get isWaiting(): boolean {
    return this.state !== "ready" || this.loads > 0;
  }

  /**
   * Whether the grid acts on a key that no shortcut has. Any other key stays
   * the browser's, such as those that reload the page.
   */
  takesKey(event: KeyboardEvent, has_grid_keys: boolean): boolean {
    const { key } = event;
    // What waits already may open the cell editor, which takes more keys than the grid.
    if (this.steps.length > 0 && (types_character(event) || Object.hasOwn(EDITOR_KEYS, key))) {
      return true;
    }
    const is_plain = !event.ctrlKey && !event.metaKey && !event.altKey;
    if (key === "F6") return is_plain;
    if (!has_grid_keys) return false;
    if (Object.hasOwn(GRID_KEYS, key)) return GRID_KEYS[key] === "always" || is_plain;
    return is_plain ? CHARACTER.test(key) : key === " " && !event.altKey;
  }

  hold(step: InputStep): void {
    this.steps.push(step);
    if (this.state === "starting") this.wait ??= this.host.showWait();
  }

  /** Everything waits until {@link release}, behind what waited in the grid `before` this one. */
  start(before: HeldInput | undefined): void {
    this.state = "starting";
    for (const step of before?.steps.splice(0) ?? []) this.hold(step);
  }

  loadStarted(): void {
    this.loads++;
    this.loaded ??= Promise.withResolvers();
  }

  loadEnded(): void {
    if (--this.loads > 0) return;
    this.loaded?.resolve();
    this.loaded = undefined;
    if (this.state === "ready" && !this.is_closed) void this.release();
  }

  /** The next step waits for `work`; false drops all that wait. */
  clipboardStarted(work: Promise<boolean>): void {
    this.clipboard = work;
  }

  /** The grid went away. What waits stays, for the next grid of the same start. */
  close(): void {
    this.is_closed = true;
    this.wait?.done();
  }

  /**
   * Does what waited, each step after the one before has ended. If one can't
   * be done as on a ready grid, the later ones are dropped: after a refused
   * copy, a paste would bring what was copied before.
   */
  async release(): Promise<void> {
    this.state = "replaying";
    try {
      await this.loaded?.promise;
      while (!this.is_closed) {
        const step = this.steps.shift();
        if (step === undefined) break;
        const is_done = this.act(step);
        await this.loaded?.promise;
        if (!is_done || (await this.clipboard) === false) this.steps.length = 0;
      }
    } finally {
      this.state = "ready";
      this.wait?.done();
    }
  }

  private act(step: InputStep): boolean {
    this.clipboard = undefined;
    this.isActing = true;
    try {
      if (step instanceof KeyboardEvent) return this.act_on_key(step);
      step();
      return true;
    } finally {
      this.isActing = false;
    }
  }

  /** The key acts where the focus is now: on the grid, in its cell editor, or in what a command focused. */
  private act_on_key(key: KeyboardEvent): boolean {
    const { element } = this.host;
    const root = element.getRootNode();
    const target = (root instanceof ShadowRoot ? root : element.ownerDocument).activeElement;
    // Nothing focused: the key was pressed on the grid.
    if (!target || target === element || target === element.ownerDocument.body) {
      this.host.actOnKey(key);
      return true;
    }

    // Only these fields: with a copy of its `keyIdentifier`, WebKit goes back a page for Backspace.
    const copy = new KeyboardEvent("keydown", {
      bubbles: true,
      cancelable: true,
      composed: true,
      key: key.key,
      code: key.code,
      ctrlKey: key.ctrlKey,
      metaKey: key.metaKey,
      shiftKey: key.shiftKey,
      altKey: key.altKey,
    });
    target.dispatchEvent(copy);
    if (copy.defaultPrevented) return true;
    const is_field = target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement;
    return !is_field || edit_field(target, key);
  }
}
