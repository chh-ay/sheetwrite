import { cellName } from "#grid/address";
import type { Editor } from "#grid/editor";
import type { Cell } from "#grid/state";
import type { Viewport } from "#grid/viewport";

/** What a press does is decided once, when the button goes down. */
export class Pointer {
  readonly #element: HTMLElement;
  readonly #viewport: Viewport;
  readonly #editor: Editor;
  /** Where the press began that points at cells for a formula. */
  #pointsFrom: Cell | null = null;

  constructor(element: HTMLElement, viewport: Viewport, editor: Editor) {
    this.#element = element;
    this.#viewport = viewport;
    this.#editor = editor;
  }

  press(event: PointerEvent): void {
    // The text field and the notices lie over the cells and take their own presses.
    if (!(event.target instanceof HTMLCanvasElement) || event.button !== 0) return;
    const cell = this.#cellUnder(event);
    if (!cell) return;

    this.#editor.takeWord();
    if (this.#editor.waitsForReference) {
      this.#element.setPointerCapture(event.pointerId);
      this.#pointsFrom = cell;
      this.#editor.insertReference(cellName(cell));
    } else {
      void this.#editor.enter({ by: "pointer", to: cell });
    }
  }

  move(event: PointerEvent): void {
    // Escape or a key has ended the pointing while the button was still down.
    if (!this.#editor.hasReference) this.#pointsFrom = null;
    const from = this.#pointsFrom;
    const to = from && this.#cellUnder(event);
    if (!from || !to) return;

    const first = { row: Math.min(from.row, to.row), column: Math.min(from.column, to.column) };
    const last = { row: Math.max(from.row, to.row), column: Math.max(from.column, to.column) };
    const names = [cellName(first), cellName(last)];
    this.#editor.insertReference(names[0] === names[1] ? cellName(first) : names.join(":"));
  }

  release(): void {
    this.#pointsFrom = null;
  }

  #cellUnder({ clientX, clientY }: PointerEvent): Cell | null {
    const { left, top } = this.#element.getBoundingClientRect();
    return this.#viewport.cellAt(clientX - left, clientY - top);
  }
}
