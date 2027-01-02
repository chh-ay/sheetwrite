import { areaName } from "#grid/address";
import type { Editor } from "#grid/editor";
import { areaBetween, everything, extendTo, press, pressMore, type Whole } from "#grid/selection";
import type { Cell } from "#grid/state";
import type { Point, PressedSpot, Viewport } from "#grid/viewport";

interface PressedWithKeys extends PressedSpot {
  readonly withShift: boolean;
  readonly withCtrl: boolean;
}

/** From the button going down until it comes up. */
interface Press {
  move(cell: Cell): void;
}

const IS_MAC = /Mac|iPhone|iPad/.test(navigator.platform);

/** `null` if the press isn't for it. */
type PressKind = (spot: PressedWithKeys, editor: Editor) => Press | null;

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

const selectAll: PressKind = ({ isCorner }, editor) => {
  if (!isCorner) return null;

  void editor.enter(everything);
  // There is nothing left to extend.
  return { move() {} };
};

const selectCells: PressKind = ({ cell, whole, withShift, withCtrl }, editor) => {
  if (withShift) void editor.enter(extendTo(cell, whole));
  else void editor.enter((withCtrl ? pressMore : press)(cell, whole));

  return { move: (other) => editor.extend(extendTo(other)) };
};

/** The first that takes a press keeps it. */
const PRESS_KINDS: readonly PressKind[] = [pointAtCells, selectAll, selectCells];

export class Pointer {
  readonly #element: HTMLElement;
  readonly #viewport: Viewport;
  readonly #editor: Editor;
  #press: Press | null = null;
  /** Of the mouse or the finger that has pressed. */
  #pointerId = 0;
  /** Along which a held pointer scrolls. */
  #whole: Whole = null;
  #last: Point = { x: 0, y: 0 };
  /** A grid that gets smaller under a held pointer must not scroll by itself. */
  #hasLeft = false;

  constructor(element: HTMLElement, viewport: Viewport, editor: Editor) {
    this.#element = element;
    this.#viewport = viewport;
    this.#editor = editor;
  }

  press(event: PointerEvent): void {
    // The text field and the notices lie over the cells and take their own presses.
    const isRightClick = event.button !== 0 || (IS_MAC && event.ctrlKey);
    if (!(event.target instanceof HTMLCanvasElement) || isRightClick || this.#press) return;
    this.#last = this.#pointOf(event);
    this.#hasLeft = false;
    const spot = this.#viewport.spotAt(this.#last);
    if (!spot) return;

    this.#whole = spot.whole;
    this.#editor.takeWord();
    this.#pointerId = event.pointerId;
    this.#element.setPointerCapture(event.pointerId);
    const pressed = {
      ...spot,
      withShift: event.shiftKey,
      withCtrl: event.ctrlKey || event.metaKey,
    };
    for (const kind of PRESS_KINDS) {
      this.#press = kind(pressed, this.#editor);
      if (this.#press) return;
    }
  }

  move(event: PointerEvent): void {
    if (!this.#press || event.pointerId !== this.#pointerId) return;
    this.#last = this.#pointOf(event);
    const { x, y } = this.#viewport.beyondEdge(this.#last);
    this.#hasLeft = x !== 0 || y !== 0;
    this.#press.move(this.#viewport.cellNear(this.#last));
  }

  lose({ pointerId }: PointerEvent): void {
    if (pointerId === this.#pointerId) this.release();
  }

  release(): void {
    this.#press = null;
  }

  /** The first press has selected the cell and has entered what was open. */
  pressTwice(event: MouseEvent): void {
    const spot = this.#viewport.spotAt(this.#pointOf(event));
    if (spot && !spot.whole && !this.#editor.openDraft) this.#editor.editCell();
  }

  /** In each frame, as long as the pointer is held beyond the edge. */
  scrollAtEdge(): void {
    if (!this.#press || !this.#hasLeft) return;
    const { x, y } = this.#viewport.beyondEdge(this.#last);
    const right = this.#whole === "rows" ? 0 : x;
    const down = this.#whole === "columns" ? 0 : y;
    if (!this.#viewport.scrollBy(right, down)) return;

    this.#press.move(this.#viewport.cellNear(this.#last));
  }

  #pointOf({ clientX, clientY }: MouseEvent): Point {
    const { left, top } = this.#element.getBoundingClientRect();
    return { x: clientX - left, y: clientY - top };
  }
}
