/**
 * What a person does before the grid can change its sheet: while it starts, or
 * while a command's code loads. During the start, the cell editor and the
 * pointer work, and what was entered waits here as it was typed: any text may
 * need code that isn't there yet. Keys that change or read the sheet wait
 * themselves.
 */

import type { OpenedCell } from "./cell-entry.js";
import type { EditNavigate } from "./editor.js";
import type { GridImpl } from "./grid.js";
import type { CellValue } from "./types/cell.js";
import type { CellAddress, Selection, SheetId } from "./types/coordinates.js";
import type { NoticeOptions, ProgressTask } from "./types/notice.js";

/** What ended an edit: the text or value for the cell at `address`. */
export interface EnteredCell {
  readonly address: Readonly<CellAddress>;
  readonly input: string | CellValue;
  readonly navigate: EditNavigate;
  readonly opened: OpenedCell | undefined;
}

/** A change by a sheet tab, for the grid that is there then; false if that grid refuses it. */
type HeldChange = (grid: GridImpl) => boolean;

/** What a person sees when they press a key: the sheet and what is selected on it. */
export interface HeldPlace {
  /** Undefined after "add a sheet": the new sheet, whose id only the ready grid knows. */
  readonly sheet: SheetId | undefined;
  readonly selection: Selection | null;
}

interface HeldInputHost {
  readonly grid: GridImpl;
  readonly element: HTMLElement;
  /** What the grid does for a key pressed on it. */
  actOnKey(key: KeyboardEvent): void;
  /** False if the cell isn't there any more. */
  enter(cell: EnteredCell): boolean;
  place(): HeldPlace;
  /** What a click on the sheet and its cells does; false if the formula in the cell editor can't take it. */
  goTo(place: HeldPlace): boolean;
  /** Ends an open edit, as a click elsewhere does; false if its formula isn't finished. */
  leaveEdit(): boolean;
  /** The sheet can change from now on, or no longer. */
  changesAllowed(): void;
  showWait(): ProgressTask;
}

/** What waits, and where it belongs: clicks also act at once while something waits. */
interface Step {
  readonly act: KeyboardEvent | EnteredCell | HeldChange;
  readonly moves: number;
  readonly place: HeldPlace;
}

const DROPPED: NoticeOptions = {
  kind: "warning",
  message:
    "Not all keys could be done after loading. Check your last cell and type the rest again.",
};
const CHARACTER = /^.$/u;
const SHEET_KEY = /^(next|previous)Sheet$/;
/** The keys that only the cell editor acts on, beside characters. */
const EDITOR_KEY = /^(Backspace|Delete|Enter|F4|Dead|Process)$/;
/** The keys that open the cell editor, beside characters, or only move the active cell. */
const WORKING_KEY =
  /^(F2|Backspace|Arrow(Up|Down|Left|Right)|Page(Up|Down)|Home|Enter|Tab|Escape)$/;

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
  private last_place: HeldPlace | undefined;
  private started: PromiseWithResolvers<void> | undefined;
  private is_on_new_sheet = false;
  private is_sending = false;
  /** Where the person's focus was when the grid had started; what waits isn't meant for it. */
  private own_focus: Element | null = null;
  /** How often a click, a key or a sheet tab has moved the selection at once. */
  moves = 0;

  constructor(private readonly host: HeldInputHost) {}

  get isWaiting(): boolean {
    return !this.is_sending && (this.state !== "ready" || this.loads > 0);
  }

  /** Whether something waits that later keys must not overtake; an entry has its cell already. */
  private get has_order(): boolean {
    return this.steps.some(({ act }) => !("address" in act));
  }

  get isStarting(): boolean {
    return this.state === "starting";
  }

  /** Whether a key comes from here, and not from the person now. */
  get isReplaying(): boolean {
    return this.state === "replaying";
  }

  /** Resolves when the grid has started and has done what waited; undefined when it has. */
  get whenStarted(): Promise<void> | undefined {
    return this.started?.promise;
  }

  /**
   * Whether a key pressed on the grid works now. Otherwise it waits, or it
   * stays the browser's, such as those that reload the page.
   */
  receive(event: KeyboardEvent, shortcut: string | null, is_grid_key: boolean): boolean {
    // A key that waits already may open the cell editor, which takes more keys than the grid.
    const is_text = this.has_order && (types_character(event) || EDITOR_KEY.test(event.key));
    if (shortcut === null && !is_grid_key && !is_text) return false;
    // Another sheet shows at once, as by a click on its tab.
    if (this.isStarting && SHEET_KEY.test(shortcut ?? "") && !this.is_on_new_sheet) return true;
    if (shortcut === null && this.works_now(event)) {
      this.moves++;
      return true;
    }
    event.preventDefault();
    this.hold(event, shortcut === "insertSheet");
    return false;
  }

  /**
   * Whether a key works during the start: it opens the cell editor or moves,
   * and no key waits before it. A formula waits, because its help may need
   * more of the engine.
   */
  private works_now({ key, ctrlKey: ctrl, metaKey: meta, altKey: alt }: KeyboardEvent): boolean {
    if (!this.isStarting || ctrl || meta || alt || this.has_order) return false;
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

  /** With `adds_sheet`, what follows belongs to the sheet that `act` adds. */
  hold(act: Step["act"], adds_sheet = false): void {
    this.add({ act, ...this.now() });
    this.is_on_new_sheet ||= adds_sheet;
  }

  sheetShown(): void {
    this.is_on_new_sheet = false;
    this.moves++;
  }

  private now(): Omit<Step, "act"> {
    const { sheet, selection } = this.host.place();
    return {
      moves: this.moves,
      place: { sheet: this.is_on_new_sheet ? undefined : sheet, selection },
    };
  }

  private add(...steps: Step[]): void {
    this.steps.push(...steps);
    if (this.isStarting && steps.length > 0) this.wait ??= this.host.showWait();
  }

  /** Entries and keys wait until {@link release}, behind those of the grid `before` this one. */
  start(before: HeldInput | undefined): void {
    this.state = "starting";
    this.started = Promise.withResolvers();
    this.host.changesAllowed();
    if (!before) return;
    this.moves = before.moves;
    this.add(...before.steps.splice(0));
    if (before.last_place) this.host.goTo(before.last_place);
    this.is_on_new_sheet = before.is_on_new_sheet;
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
    this.last_place = this.host.place();
    this.wait?.done();
  }

  /**
   * Does what waited, each step after the one before has ended. If a key
   * can't be done as on a ready grid, all after it is dropped: after a refused
   * copy, a paste would bring what was copied before.
   */
  async release(): Promise<void> {
    const now = this.now();
    let at = now;
    const go_to = (next: Omit<Step, "act">): boolean => {
      if (next.moves === at.moves) return true;
      at = next;
      return this.host.goTo(next.place);
    };

    this.state = "replaying";
    if (this.started) {
      this.host.changesAllowed();
      this.own_focus = this.focused();
    }
    let is_done = true;
    try {
      await this.loaded?.promise;
      while (is_done && !this.is_closed) {
        const next = this.steps.shift();
        if (next === undefined) break;
        const { act } = next;
        if (act instanceof KeyboardEvent) is_done = go_to(next) && this.act(act);
        else if (typeof act === "function") {
          is_done = go_to(next) && this.host.leaveEdit() && act(this.host.grid);
        } else {
          // Only Ctrl+Enter, which stays, enters into all that was selected.
          const is_there = act.navigate !== "stay" && act.address.sheet === at.place.sheet;
          is_done = (is_there || go_to(next)) && this.host.enter(act);
        }
        await this.loaded?.promise;
        is_done &&= (await this.clipboard) !== false;
      }
      if (is_done && !this.is_closed) go_to(now);
      // What waited gave the grid the focus, but the person has gone on elsewhere.
      if (this.own_focus instanceof HTMLElement && this.focused() === this.host.element) {
        this.own_focus.focus({ preventScroll: true });
      }
    } finally {
      this.state = "ready";
      this.started?.resolve();
      this.started = undefined;
      this.own_focus = null;
      if (is_done) this.wait?.done();
      else {
        this.steps.length = 0;
        (this.wait ?? this.host.showWait()).done(DROPPED);
      }
    }
  }

  /** Null when nothing but the page has the focus. */
  private focused(): Element | null {
    const { ownerDocument: page } = this.host.element;
    const root = this.host.element.getRootNode();
    const { activeElement: focused } = root instanceof ShadowRoot ? root : page;
    return focused === page.body ? null : focused;
  }

  /** The key acts on the grid, or in what a step before it focused: the cell editor or a command's field. */
  private act(key: KeyboardEvent): boolean {
    this.clipboard = undefined;
    const target = this.focused();
    if (!target || target === this.host.element || target === this.own_focus) {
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
    this.is_sending = true;
    target.dispatchEvent(copy);
    this.is_sending = false;
    if (copy.defaultPrevented) return true;
    const is_field = target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement;
    return !is_field || type_in_field(target, key);
  }
}
