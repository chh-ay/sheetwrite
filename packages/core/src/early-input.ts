/** Holds what a person does with a grid that shows already but can't be edited yet. */

const POINTER_EVENTS = ["pointerdown", "pointerup", "click", "dblclick", "contextmenu"] as const;

interface HeldPointer {
  readonly event: PointerEvent | MouseEvent;
  readonly target: EventTarget | null;
  /** Where the sheet stood, because scrolling goes on meanwhile. */
  readonly scrollLeft: number;
  readonly scrollTop: number;
}

/** What a grid does with the input that waited. */
interface InputReceiver {
  replayKey(event: KeyboardEvent): void;
}

/** Keys and clicks on one grid, in order, until {@link release} or {@link drop}. */
export class EarlyInput {
  private readonly held: (KeyboardEvent | HeldPointer)[] = [];
  private readonly listeners = new AbortController();

  /** `scroller` finds the element that scrolls the sheet; another start of the grid makes a new one. */
  constructor(
    private readonly host: HTMLElement,
    private readonly scroller: () => Element | null,
  ) {
    const options = { capture: true, signal: this.listeners.signal };
    host.addEventListener("keydown", this.hold_key, options);
    for (const type of POINTER_EVENTS) host.addEventListener(type, this.hold_pointer, options);
  }

  private readonly hold_key = (event: KeyboardEvent): void => {
    event.stopImmediatePropagation();
    event.preventDefault();
    this.held.push(event);
  };

  private readonly hold_pointer = (event: PointerEvent | MouseEvent): void => {
    event.stopImmediatePropagation();
    // The press may still move the focus to the grid, so that the next keys come here.
    if (!event.type.startsWith("pointer")) event.preventDefault();
    const { scrollLeft = 0, scrollTop = 0 } = this.scroller() ?? {};
    this.held.push({ event, target: event.target, scrollLeft, scrollTop });
  };

  /** Forgets everything, for a grid that didn't start. */
  drop(): void {
    this.listeners.abort();
    this.held.length = 0;
  }

  /** Lets `grid` do what waited, in order, and everything from now on at once. */
  release(grid: InputReceiver): void {
    this.listeners.abort();
    for (const input of this.held.splice(0)) {
      if (input instanceof KeyboardEvent) grid.replayKey(input);
      else this.replay_pointer(input);
    }
  }

  /** Acts on the cell that was under the pointer then, wherever the sheet stands now. */
  private replay_pointer({ event, target, scrollLeft, scrollTop }: HeldPointer): void {
    const now = this.scroller();
    const is_on_cells = now !== null && target instanceof Node && now.contains(target);
    const x = event.clientX + (is_on_cells ? scrollLeft - now.scrollLeft : 0);
    const y = event.clientY + (is_on_cells ? scrollTop - now.scrollTop : 0);

    // A second start of the grid has replaced the element that was pressed.
    const place =
      target instanceof Node && target.isConnected
        ? target
        : (this.host.ownerDocument.elementFromPoint(event.clientX, event.clientY) ?? this.host);
    const init: PointerEventInit = {
      bubbles: true,
      cancelable: true,
      composed: true,
      clientX: x,
      clientY: y,
      button: event.button,
      buttons: event.buttons,
      detail: event.detail,
      ctrlKey: event.ctrlKey,
      metaKey: event.metaKey,
      shiftKey: event.shiftKey,
      altKey: event.altKey,
    };
    if (event instanceof PointerEvent) {
      const { pointerId, pointerType, isPrimary } = event;
      place.dispatchEvent(
        new PointerEvent(event.type, { ...init, pointerId, pointerType, isPrimary }),
      );
    } else {
      place.dispatchEvent(new MouseEvent(event.type, init));
    }
  }
}
