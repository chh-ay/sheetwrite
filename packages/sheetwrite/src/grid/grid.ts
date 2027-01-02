import { type CommandResult, UNCHANGED } from "#grid/edits";
import { cancelFrame, type FramePart, orderFrame } from "#grid/frame";
import { Painter } from "#grid/paint";
import { activeAreaOf, type Selection } from "#grid/selection";
import { type GridParts, ShownWorkbook } from "#grid/shown-workbook";
import { type GridState, type Typing, typingIn } from "#grid/state";
import { TEXTS } from "#grid/texts";
import { type Box, type Frozen, type Size, Viewport } from "#grid/viewport";
import type { Workbook } from "#workbook/workbook";

const NOTHING_FROZEN: Frozen = { rows: 0, columns: 0 };

/** Shows a workbook in `host`, in the size that `host` has now. */
export class Grid implements FramePart {
  readonly #parts: GridParts;
  readonly #viewport: Viewport;
  readonly #painter: Painter;
  #shown: ShownWorkbook;
  /** Counts the calls of `show` and `close`: only the newest may change what the grid shows. */
  #newestCall = 0;
  #lastSelection: Selection | null = null;
  #lastDraftId: number | null = null;
  /** What the wheel has asked for since the last frame. Until then, presses go by what one sees. */
  #wheel = { right: 0, down: 0 };
  readonly #sizeObserver = new ResizeObserver(() => orderFrame(this));
  readonly #end = new AbortController();

  constructor(host: HTMLElement, workbook: Workbook, frozen: Frozen = NOTHING_FROZEN) {
    const element = document.createElement("div");
    element.className = "sheetwrite-grid";
    element.role = "group";
    element.ariaLabel = TEXTS.grid.label;
    host.append(element);
    this.#viewport = new Viewport(sizeOf(element), frozen);
    this.#painter = new Painter(element, this.#viewport);
    this.#sizeObserver.observe(element);
    this.#watchScreen();

    const field = document.createElement("textarea");
    field.rows = 1;
    field.spellcheck = false;
    const notices = document.createElement("div");
    notices.className = "sheetwrite-notices";
    notices.role = "status";
    notices.ariaLabel = TEXTS.notices.label;
    element.append(field, notices);
    this.#parts = { element, field, notices };

    element.addEventListener("wheel", (event) => this.#scroll(event), { passive: false });
    // The field keeps the focus while somebody selects cells or points at them.
    element.addEventListener("mousedown", (event) => {
      if (event.target === field || notices.contains(event.target as Node)) return;
      event.preventDefault();
      field.focus({ preventScroll: true });
    });
    this.#shown = this.#open(workbook);
  }

  get workbook(): Workbook {
    return this.#shown.workbook;
  }

  get state(): GridState {
    return this.#shown.state.current;
  }

  /**
   * Shows another workbook, but only when no typed text would get lost by it. While it waits for
   * that, a newer call of `show` or `close` takes its place, and nothing is changed by this one.
   */
  async show(workbook: Workbook): Promise<CommandResult> {
    const shown = this.#shown;
    if (shown.hasEnded) return UNCHANGED;

    const call = ++this.#newestCall;
    if (workbook === shown.workbook) return UNCHANGED;

    const hasSettled = await shown.editor.settle();
    if (call !== this.#newestCall) return UNCHANGED;
    if (!hasSettled) {
      const { draftProblems, notices } = this.state;
      const problems = [...draftProblems, ...notices.flatMap((notice) => notice.problems)];
      return { status: "refused", problems };
    }

    // A workbook that can't be opened throws here, and the old one is still shown.
    this.#shown = this.#open(workbook);
    shown.end();
    return { status: "changed", problems: [] };
  }

  /** One of the commands of `grid/commands.ts`, such as `bold`. */
  run(commandId: string, value?: unknown): Promise<CommandResult> {
    return this.#shown.run(commandId, value);
  }

  /**
   * Takes the grid off the page at once. A text that is still open is entered, but nobody is left
   * to tell if it's refused: an app that has to know calls `show` with another workbook first.
   */
  close(): void {
    this.#newestCall++;
    this.#shown.editor.takeWord();
    void this.#shown.editor.enter();
    this.#shown.end();
    cancelFrame(this);
    this.#sizeObserver.disconnect();
    this.#end.abort();
    this.#parts.element.remove();
  }

  /** Another screen or another zoom has other pixels, also when the grid's size stays the same. */
  #watchScreen(): void {
    const sameScreen = matchMedia(`(resolution: ${this.#viewport.pixelRatio}dppx)`);
    sameScreen.addEventListener("change", () => orderFrame(this), {
      once: true,
      signal: this.#end.signal,
    });
  }

  read(): void {
    const { pixelRatio } = this.#viewport;
    this.#viewport.resize(sizeOf(this.#parts.element));
    if (this.#viewport.pixelRatio !== pixelRatio) this.#watchScreen();
    this.#viewport.scrollBy(this.#wheel.right, this.#wheel.down);
    this.#wheel = { right: 0, down: 0 };
    this.#shown.pointer.scrollAtEdge();
    const typing = typingIn(this.state);
    this.#reveal(typing);
    if (this.#painter.read(this.#shown, this.state)) this.#shown.notePicture();
    this.#lastSelection = typing.selection;
    this.#lastDraftId = typing.draft?.id ?? null;
  }

  draw(): void {
    const { state, notices } = this.#shown;
    this.#painter.draw(state.current);
    notices.draw();
    this.#placeField();
  }

  #open(workbook: Workbook): ShownWorkbook {
    const shown = new ShownWorkbook(workbook, this.#parts, this.#viewport, () => {
      this.#painter.forgetCells();
      this.#viewport.updateSheet(workbook.sheetWithId(shown.state.current.sheetId));
      orderFrame(this);
    });
    this.#painter.clear();
    this.#viewport.showSheet(workbook.sheetWithId(shown.state.current.sheetId));
    shown.state.subscribe(() => {
      if (!shown.hasEnded) orderFrame(this);
    });
    this.#lastSelection = null;
    this.#lastDraftId = null;
    this.#wheel = { right: 0, down: 0 };
    orderFrame(this);
    return shown;
  }

  /** Whoever moves, extends or begins to type sees where. */
  #reveal({ selection, draft }: Typing): void {
    const last = this.#lastSelection;
    const isBegun = draft !== null && draft.id !== this.#lastDraftId;
    if (isBegun) return this.#viewport.reveal(selection.activeCell);
    if (selection === last) return;
    // Newly selected whole lines are in sight already, but Enter and Tab walk through them.
    if (activeAreaOf(selection).whole && selection.areas !== last?.areas) return;

    this.#viewport.reveal(selection.corner);
  }

  #scroll(event: WheelEvent): void {
    event.preventDefault();
    const { right, down } = this.#wheel;
    this.#wheel = { right: right + event.deltaX, down: down + event.deltaY };
    orderFrame(this);
  }

  /** It lies over the active cell also while nobody types, so that an input method begins there. */
  #placeField(): void {
    const { activeCell, activeBlock } = typingIn(this.state).selection;
    const { editor } = this.#shown;
    const { field } = this.#parts;
    const { x, y, width, height } = this.#viewport.boxOfBlock(activeBlock);
    const isTyping = editor.openDraft !== null;
    field.classList.toggle("sheetwrite-is-typing", isTyping);
    field.style.translate = `${x}px ${y}px`;
    field.style.width = `${width}px`;
    field.style.height = `${height}px`;
    field.style.whiteSpace = "";
    if (isTyping) this.#growField({ x, y, width, height });
    // Under a header or a frozen pane, it must not lie over their cells.
    const pane = this.#viewport.paneOf(activeCell);
    const left = pane ? Math.max(pane.x - x, 0) : 0;
    const top = pane ? Math.max(pane.y - y, 0) : 0;
    field.style.clipPath = left > 0 || top > 0 ? `inset(${top}px 0 0 ${left}px)` : "";
    field.ariaLabel = editor.label;
  }

  /**
   * A text that is wider than its cell lies over the next ones. At the grid's right edge it goes on
   * in the next line, as in Excel (recorded), and so down to the lower edge.
   */
  #growField({ x, y, width, height }: Box): void {
    const { field } = this.#parts;
    const wanted = width + field.scrollWidth - field.clientWidth;
    const room = Math.max(this.#viewport.width - x, width);
    if (wanted > width) field.style.width = `${Math.min(wanted, room)}px`;
    if (wanted > room) field.style.whiteSpace = "pre-wrap";

    const higher = height + field.scrollHeight - field.clientHeight;
    const roomBelow = Math.max(this.#viewport.height - y, height);
    if (higher > height) field.style.height = `${Math.min(higher, roomBelow)}px`;
  }
}

function sizeOf({ clientWidth, clientHeight }: HTMLElement): Size {
  return { width: clientWidth, height: clientHeight, pixelRatio: devicePixelRatio };
}
