/**
 * What a person does before the grid can change its sheet: while it starts, or
 * while a command's code loads. During the start, the cell editor and the
 * pointer work, and what was entered waits here as it was typed: any text may
 * need code that isn't there yet. Keys that change or read the sheet wait
 * themselves.
 */

import type { OpenedCell } from "./cell-entry.js";
import type { EditNavigate } from "./editor.js";
import type { CellValue } from "./types/cell.js";
import type { CellAddress, Selection } from "./types/coordinates.js";
import type { NoticeOptions, ProgressTask } from "./types/notice.js";

/** What ended an edit: the text or value for the cell at `address`. */
export interface EnteredCell {
  readonly address: Readonly<CellAddress>;
  readonly input: string | CellValue;
  readonly navigate: EditNavigate;
  readonly opened: OpenedCell | undefined;
}

interface HeldInputHost {
  readonly element: HTMLElement;
  /** What the grid does for a key pressed on it. */
  actOnKey(key: KeyboardEvent): void;
  enter(cell: EnteredCell): void;
  selection(): Selection | null;
  /** What a click on `selection` does; false if the formula in the cell editor isn't finished. */
  select(selection: Selection | null): boolean;
  showWait(): ProgressTask;
}

/** A key or an entry, and what was selected then: a click acts at once also while keys wait. */
interface Step {
  readonly act: KeyboardEvent | EnteredCell;
  readonly moves: number;
  readonly selection: Selection | null;
}

const DROPPED: NoticeOptions = {
  kind: "warning",
  message:
    "Not all keys could be done after loading. Check your last cell and type the rest again.",
};
const CHARACTER = /^.$/u;
/** The keys that only the cell editor acts on, beside characters. */
const EDITOR_KEY = /^(Backspace|Delete|Enter|F4|Dead|Process)$/;
/** The keys that open the cell editor, beside characters, or only move the active cell. */
const WORKING_KEY =
  /^(F2|Backspace|Arrow(Up|Down|Left|Right)|Page(Up|Down)|Home|Enter|Tab|Escape)$/;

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

/** Whether a text field takes the key as text, also one that AltGr or a Mac's Option makes, such as @. */
function types_character({ key, ctrlKey: ctrl, metaKey: meta, altKey: alt }: KeyboardEvent) {
  if (!CHARACTER.test(key) || meta) return false;
  return alt ? !/[a-z0-9]/i.test(key) : !ctrl;
}

/** Types in a field, which the browser does for a real key press only; false for a key that does something else. */
function type_in_field(field: HTMLInputElement | HTMLTextAreaElement, key: KeyboardEvent): boolean {
  const end = field.selectionEnd ?? field.value.length;
  let start = field.selectionStart ?? end;
  const data = types_character(key) ? key.key : null;
  if (data === null) {
    if (key.key !== "Backspace" || key.ctrlKey || key.metaKey || key.altKey) return false;
    if (start === end) start -= Array.from(field.value.slice(0, start)).at(-1)?.length ?? 0;
  }
  field.setRangeText(data ?? "", start, end, "end");
  const input_type = data === null ? "deleteContentBackward" : "insertText";
  field.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: input_type, data }));
  return true;
}

export class HeldInput {
  private readonly steps: Step[] = [];
  private state: "ready" | "starting" | "replaying" = "ready";
  private loads = 0;
  private loaded: PromiseWithResolvers<void> | undefined;
  private clipboard: Promise<boolean> | undefined;
  private wait: ProgressTask | undefined;
  private is_closed = false;
  private last_selection: Selection | null = null;
  /** How often a click or a key has moved the selection at once. */
  moves = 0;

  constructor(private readonly host: HeldInputHost) {}

  get isWaiting(): boolean {
    return this.state !== "ready" || this.loads > 0;
  }

  private get has_keys(): boolean {
    return this.steps.some(({ act }) => act instanceof KeyboardEvent);
  }

  get isStarting(): boolean {
    return this.state === "starting";
  }

  /**
   * Whether a key pressed on the grid works now. Otherwise it waits, or it
   * stays the browser's, such as those that reload the page.
   */
  receive(event: KeyboardEvent, is_shortcut: boolean, has_grid_keys: boolean): boolean {
    if (!is_shortcut && !this.is_taken(event, has_grid_keys)) return false;
    if (!is_shortcut && this.works_now(event)) {
      this.moves++;
      return true;
    }
    event.preventDefault();
    this.hold(event);
    return false;
  }

  private is_taken(event: KeyboardEvent, has_grid_keys: boolean): boolean {
    const { key } = event;
    // A key that waits already may open the cell editor, which takes more keys than the grid.
    if (this.has_keys && (types_character(event) || EDITOR_KEY.test(key))) return true;
    const is_plain = !event.ctrlKey && !event.metaKey && !event.altKey;
    if (key === "F6") return is_plain;
    if (!has_grid_keys) return false;
    if (Object.hasOwn(GRID_KEYS, key)) return GRID_KEYS[key] === "always" || is_plain;
    return is_plain ? CHARACTER.test(key) : key === " " && !event.altKey;
  }

  /**
   * Whether a key works during the start: it opens the cell editor or moves,
   * and no key waits before it. A formula waits, because its help may need
   * more of the engine.
   */
  private works_now({ key, ctrlKey: ctrl, metaKey: meta, altKey: alt }: KeyboardEvent): boolean {
    if (!this.isStarting || ctrl || meta || alt || this.has_keys) return false;
    return CHARACTER.test(key) ? key !== "=" : WORKING_KEY.test(key);
  }

  /** The text that waits for the cell at `address` and that the cell doesn't show yet. */
  textFor({ sheet, row, col }: Readonly<CellAddress>): string | undefined {
    const entered = this.steps.findLast(
      ({ act }) =>
        "address" in act &&
        act.address.sheet === sheet &&
        act.address.row === row &&
        act.address.col === col,
    )?.act;
    return entered && "input" in entered && typeof entered.input === "string"
      ? entered.input
      : undefined;
  }

  hold(act: KeyboardEvent | EnteredCell): void {
    this.add({ act, moves: this.moves, selection: this.host.selection() });
  }

  private add(...steps: Step[]): void {
    this.steps.push(...steps);
    if (this.isStarting && steps.length > 0) this.wait ??= this.host.showWait();
  }

  /** Entries and keys wait until {@link release}, behind those of the grid `before` this one. */
  start(before: HeldInput | undefined): void {
    this.state = "starting";
    if (!before) return;
    this.moves = before.moves;
    this.add(...before.steps.splice(0));
    this.host.select(before.last_selection);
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
    this.last_selection = this.host.selection();
    this.wait?.done();
  }

  /**
   * Does what waited, each step after the one before has ended. If a key
   * can't be done as on a ready grid, all after it is dropped: after a refused
   * copy, a paste would bring what was copied before.
   */
  async release(): Promise<void> {
    const now = { moves: this.moves, selection: this.host.selection() };
    let { moves } = now;
    const select = (at: Omit<Step, "act">): boolean => {
      if (at.moves === moves) return true;
      moves = at.moves;
      return this.host.select(at.selection);
    };

    this.state = "replaying";
    let is_done = true;
    try {
      await this.loaded?.promise;
      while (is_done && !this.is_closed) {
        const next = this.steps.shift();
        if (next === undefined) break;
        const { act } = next;
        if (act instanceof KeyboardEvent) is_done = select(next) && this.act(act);
        else {
          // Only Ctrl+Enter, which stays, enters into all that was selected.
          is_done = act.navigate !== "stay" || select(next);
          if (is_done) this.host.enter(act);
        }
        await this.loaded?.promise;
        is_done &&= (await this.clipboard) !== false;
      }
      if (is_done && !this.is_closed) select(now);
    } finally {
      this.state = "ready";
      if (is_done) this.wait?.done();
      else {
        this.steps.length = 0;
        (this.wait ?? this.host.showWait()).done(DROPPED);
      }
    }
  }

  /** The key acts where the focus is now: on the grid, in its cell editor, or in what a command focused. */
  private act(key: KeyboardEvent): boolean {
    this.clipboard = undefined;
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
    return !is_field || type_in_field(target, key);
  }
}
