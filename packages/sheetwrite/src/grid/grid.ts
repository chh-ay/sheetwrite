import type { CommandResult } from "#grid/edits";
import { cancelFrame, type FramePart, orderFrame } from "#grid/frame";
import { Painter } from "#grid/paint";
import { lastArea, type Selection } from "#grid/selection";
import { type GridParts, ShownWorkbook } from "#grid/shown-workbook";
import { type GridState, typingIn } from "#grid/state";
import { TEXTS } from "#grid/texts";
import { type Frozen, Viewport } from "#grid/viewport";
import type { Workbook } from "#workbook/workbook";

const NOTHING_FROZEN: Frozen = { rows: 0, columns: 0 };
const UNCHANGED: CommandResult = { status: "unchanged", problems: [] };

/** Shows a workbook in `host`, in the size that `host` has now. */
export class Grid implements FramePart {
  readonly #parts: GridParts;
  readonly #viewport: Viewport;
  readonly #painter: Painter;
  #shown: ShownWorkbook;
  /** Counts the calls of `show` and `close`: only the newest may change what the grid shows. */
  #newestCall = 0;
  #lastSelection: Selection | null = null;

  constructor(host: HTMLElement, workbook: Workbook, frozen: Frozen = NOTHING_FROZEN) {
    const element = document.createElement("div");
    element.className = "sheetwrite-grid";
    element.role = "group";
    element.ariaLabel = TEXTS.grid.label;
    host.append(element);
    const { clientWidth, clientHeight } = element;
    this.#viewport = new Viewport(clientWidth, clientHeight, devicePixelRatio, frozen);
    this.#painter = new Painter(element, this.#viewport);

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
    this.#parts.element.remove();
  }

  read(): void {
    this.#shown.pointer.scrollAtEdge();
    const { selection } = typingIn(this.state);
    this.#reveal(selection);
    this.#painter.read((parts) => this.#shown.view(parts));
    this.#lastSelection = selection;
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
      orderFrame(this);
    });
    this.#painter.clear();
    this.#viewport.showSheet(workbook.sheetWithId(shown.state.current.sheetId));
    shown.state.subscribe(() => {
      if (!shown.hasEnded) orderFrame(this);
    });
    this.#lastSelection = null;
    orderFrame(this);
    return shown;
  }

  /** The corner that has moved, or else the active cell. Whole lines are in sight already. */
  #reveal(selection: Selection): void {
    const last = this.#lastSelection;
    if (selection === last || lastArea(selection).whole) return;

    const isExtended = last !== null && last.activeCell === selection.activeCell;
    this.#viewport.reveal(isExtended ? selection.corner : selection.activeCell);
  }

  #scroll(event: WheelEvent): void {
    event.preventDefault();
    this.#viewport.scrollBy(event.deltaX, event.deltaY);
    orderFrame(this);
  }

  /** It lies over the active cell also while nobody types, so that an input method begins there. */
  #placeField(): void {
    const { activeCell } = typingIn(this.state).selection;
    const { editor } = this.#shown;
    const { field } = this.#parts;
    const { x, y, width, height } = this.#viewport.boxOf(activeCell);
    field.style.translate = `${x}px ${y}px`;
    field.style.width = `${width}px`;
    field.style.height = `${height}px`;
    field.classList.toggle("sheetwrite-is-typing", editor.openDraft !== null);
    field.ariaLabel = editor.label;
  }
}
