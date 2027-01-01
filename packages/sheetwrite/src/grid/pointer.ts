import { areaName } from "#grid/address";
import type { Editor } from "#grid/editor";
import { areaBetween, everything, extendTo, press, pressMore, type Whole } from "#grid/selection";
import type { Cell } from "#grid/state";
import type { Point, Viewport } from "#grid/viewport";

interface PressedPlace {
  readonly cell: Cell;
  /** Of a header, all its line. */
  readonly whole: Whole;
  readonly isCorner: boolean;
  readonly withShift: boolean;
  readonly withCtrl: boolean;
}

/** From the button going down until it comes up. */
interface Press {
  move(cell: Cell): void;
}

/** `null` if the press isn't for it. */
type PressKind = (place: PressedPlace, editor: Editor) => Press | null;

/** A formula that waits for a reference gets the cells that are pointed at. */
const pointAtCells: PressKind = ({ cell, whole }, editor) => {
  if (!editor.waitsForReference) return null;

  const pointTo = (other: Cell): void =>
    editor.insertReference(areaName(areaBetween(cell, other, whole)));
  pointTo(cell);
  return {
    move(other) {
      // Escape or a key has ended the pointing while the button was still down.
      if (editor.hasReference) pointTo(other);
    },
  };
};

const selectCells: PressKind = ({ cell, whole, isCorner, withShift, withCtrl }, editor) => {
  if (isCorner) void editor.enter(everything);
  else if (withShift) void editor.enter(extendTo(cell));
  else void editor.enter((withCtrl ? pressMore : press)(cell, whole));

  return { move: (other) => editor.extend(extendTo(other)) };
};

/** The first that takes a press keeps it. */
const PRESS_KINDS: readonly PressKind[] = [pointAtCells, selectCells];

export class Pointer {
  readonly #element: HTMLElement;
  readonly #viewport: Viewport;
  readonly #editor: Editor;
  #press: Press | null = null;
  /** Along which a held pointer scrolls. */
  #whole: Whole = null;
  #last: Point = { x: 0, y: 0 };

  constructor(element: HTMLElement, viewport: Viewport, editor: Editor) {
    this.#element = element;
    this.#viewport = viewport;
    this.#editor = editor;
  }

  press(event: PointerEvent): void {
    // The text field and the notices lie over the cells and take their own presses.
    if (!(event.target instanceof HTMLCanvasElement) || event.button !== 0) return;
    this.#last = this.#pointOf(event);
    const place = this.#viewport.placeAt(this.#last);
    if (!place) return;

    this.#whole = place.whole;
    this.#editor.takeWord();
    this.#element.setPointerCapture(event.pointerId);
    const pressed = {
      ...place,
      withShift: event.shiftKey,
      withCtrl: event.ctrlKey || event.metaKey,
    };
    for (const kind of PRESS_KINDS) {
      this.#press = kind(pressed, this.#editor);
      if (this.#press) return;
    }
  }

  move(event: PointerEvent): void {
    if (!this.#press) return;
    this.#last = this.#pointOf(event);
    this.#press.move(this.#viewport.cellNear(this.#last));
  }

  release(): void {
    this.#press = null;
  }

  /** In each frame, as long as the pointer is held beyond the edge. */
  scrollAtEdge(): void {
    if (!this.#press) return;
    const { x, y } = this.#viewport.beyondEdge(this.#last);
    const right = this.#whole === "rows" ? 0 : x;
    const down = this.#whole === "columns" ? 0 : y;
    if (!this.#viewport.scrollBy(right, down)) return;

    this.#press.move(this.#viewport.cellNear(this.#last));
  }

  #pointOf({ clientX, clientY }: PointerEvent): Point {
    const { left, top } = this.#element.getBoundingClientRect();
    return { x: clientX - left, y: clientY - top };
  }
}
