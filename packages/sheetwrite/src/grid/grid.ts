import type { CommandResult } from "#grid/edits";
import { cancelFrame, type FramePart, orderFrame } from "#grid/frame";
import { Painter } from "#grid/paint";
import { type GridParts, ShownWorkbook } from "#grid/shown-workbook";
import { type Cell, type GridState, typingCell } from "#grid/state";
import { TEXTS } from "#grid/texts";
import { type Frozen, Viewport } from "#grid/viewport";
import type { Workbook } from "#workbook/workbook";

const NOTHING_FROZEN: Frozen = { rows: 0, columns: 0 };

/** Shows a workbook in `host`, in the size that `host` has now. */
export class Grid implements FramePart {
  readonly #parts: GridParts;
  readonly #viewport: Viewport;
  readonly #painter: Painter;
  #shown: ShownWorkbook;
  #lastActiveCell: Cell | null = null;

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

  /** Shows another workbook, but only when no typed text would get lost by it. */
  async show(workbook: Workbook): Promise<CommandResult> {
    if (workbook === this.workbook) return { status: "unchanged", problems: [] };
    if (!(await this.#shown.editor.settle())) {
      const { draftProblems, notices } = this.state;
      const problems = [...draftProblems, ...notices.flatMap((notice) => notice.problems)];
      return { status: "refused", problems };
    }

    this.#shown.end();
    this.#painter.forgetCells();
    this.#shown = this.#open(workbook);
    return { status: "changed", problems: [] };
  }

  /**
   * Takes the grid off the page at once. A text that is still open is entered, but nobody is left
   * to tell if it's refused: an app that has to know calls `show` with another workbook first.
   */
  close(): void {
    this.#shown.editor.takeWord();
    void this.#shown.editor.enter();
    this.#shown.end();
    cancelFrame(this);
    this.#parts.element.remove();
  }

  read(): void {
    const cell = typingCell(this.state);
    if (cell !== this.#lastActiveCell) this.#viewport.reveal(cell);
    this.#lastActiveCell = cell;

    const parts = this.#painter.partsToRead();
    if (parts) this.#painter.take(this.#shown.view(parts));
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
    this.#viewport.showSheet(workbook.sheetWithId(shown.state.current.sheetId));
    shown.state.subscribe(() => {
      if (!shown.hasEnded) orderFrame(this);
    });
    this.#lastActiveCell = null;
    orderFrame(this);
    return shown;
  }

  #scroll(event: WheelEvent): void {
    event.preventDefault();
    this.#viewport.scrollBy(event.deltaX, event.deltaY);
    orderFrame(this);
  }

  /** It lies over the active cell also while nobody types, so that an input method begins there. */
  #placeField(): void {
    const { editor } = this.#shown;
    const { field } = this.#parts;
    const { x, y, width, height } = this.#viewport.boxOf(typingCell(this.state));
    field.style.translate = `${x}px ${y}px`;
    field.style.width = `${width}px`;
    field.style.height = `${height}px`;
    field.classList.toggle("sheetwrite-is-typing", editor.openDraft !== null);
    field.ariaLabel = editor.label;
  }
}
