/** Presses on a grid that shows already but can't be edited yet; its keys wait in the grid itself. */

import type { GridImpl } from "./grid.js";

const POINTER_EVENTS = [
  "pointerdown",
  "pointermove",
  "pointerup",
  "pointercancel",
  "click",
  "dblclick",
  "contextmenu",
] as const;

interface HeldPointer {
  readonly event: PointerEvent | MouseEvent;
  readonly is_on_cells: boolean;
  /** Where the sheet stood, because scrolling goes on meanwhile. */
  readonly scrollLeft: number;
  readonly scrollTop: number;
}

export class EarlyInput {
  private readonly listeners = new AbortController();
  private grid: GridImpl | undefined;
  /** The pointer that is down on the cells. */
  private pressed: number | undefined;
  /** A captured press gives its click the host as target. */
  private pressed_cells = false;
  /** Stands for all moves since the last other event; `held` is the latest of them. */
  private last_move: { held: HeldPointer } | undefined;

  constructor(private readonly host: HTMLElement) {
    for (const type of POINTER_EVENTS) {
      host.addEventListener(type, this.hold_pointer, {
        capture: true,
        signal: this.listeners.signal,
      });
    }
  }

  /** Input waits in `grid` from now on, behind what waited in the one before it. */
  attach(grid: GridImpl): void {
    grid.heldInput.start(this.grid?.heldInput);
    this.grid = grid;
  }

  private readonly hold_pointer = (event: PointerEvent | MouseEvent): void => {
    const waiting = this.grid?.heldInput;
    if (!waiting || waiting.isActing) return;
    const { type, target } = event;
    const pointer = event instanceof PointerEvent ? event.pointerId : undefined;
    // Without a press, a move changes only the cursor.
    if (type === "pointermove" && pointer !== this.pressed) return;
    event.stopImmediatePropagation();
    // The press may still move the focus to the grid, so that the next keys come here.
    if (!type.startsWith("pointer")) event.preventDefault();

    const scroller = this.scroller();
    const { scrollLeft = 0, scrollTop = 0 } = scroller ?? {};
    const is_on_cells =
      (target === this.host && this.pressed_cells) ||
      (scroller !== null && target instanceof Node && scroller.contains(target));
    const held: HeldPointer = { event, is_on_cells, scrollLeft, scrollTop };

    if (type === "pointermove") {
      if (this.last_move) {
        this.last_move.held = held;
        return;
      }
      const move = { held };
      this.last_move = move;
      waiting.hold(() => {
        if (this.last_move === move) this.last_move = undefined;
        this.replay(move.held, target);
      });
      return;
    }
    this.last_move = undefined;
    if (type === "pointerdown") {
      this.pressed_cells = is_on_cells;
      if (is_on_cells && pointer !== undefined) {
        this.pressed = pointer;
        this.host.setPointerCapture(pointer);
      }
    } else if (type === "pointerup" || type === "pointercancel") {
      this.pressed = undefined;
    }
    waiting.hold(() => this.replay(held, target));
  };

  private scroller(): Element | null {
    return this.host.querySelector(".sheetwrite-scroller");
  }

  drop(): void {
    this.listeners.abort();
  }

  /** Lets `grid` do what waited; new input goes on waiting behind it until that is done. */
  async release(grid: GridImpl): Promise<void> {
    if (grid !== this.grid) this.attach(grid);
    await grid.heldInput.release();
    this.listeners.abort();
  }

  private replay(held: HeldPointer, target: EventTarget | null): void {
    const { event, is_on_cells, scrollLeft, scrollTop } = held;
    const { clientX, clientY } = event;
    const cells = is_on_cells ? this.scroller() : null;
    // A second start of the grid has replaced the element that was pressed.
    const other =
      target instanceof Node && target.isConnected
        ? target
        : this.host.ownerDocument.elementFromPoint(clientX, clientY);
    const init: PointerEventInit = {
      bubbles: true,
      cancelable: true,
      composed: true,
      clientX,
      clientY,
      button: event.button,
      buttons: event.buttons,
      detail: event.detail,
      ctrlKey: event.ctrlKey,
      metaKey: event.metaKey,
      shiftKey: event.shiftKey,
      altKey: event.altKey,
    };
    const { pointerId, pointerType, isPrimary } =
      event instanceof PointerEvent ? event : new PointerEvent(event.type);
    // The sheet stands for a moment as it did then, so that the same cell is under the pointer.
    const { scrollLeft: left = 0, scrollTop: top = 0 } = cells ?? {};
    cells?.scrollTo({ left: scrollLeft, top: scrollTop, behavior: "instant" });
    (cells ?? other ?? this.host).dispatchEvent(
      event instanceof PointerEvent
        ? new PointerEvent(event.type, { ...init, pointerId, pointerType, isPrimary })
        : new MouseEvent(event.type, init),
    );
    cells?.scrollTo({ left, top, behavior: "instant" });
  }
}
