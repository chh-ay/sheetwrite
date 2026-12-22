import { h } from "./dom.js";

/** One arrow-key step in CSS pixels; Shift+arrow moves four. */
const KEY_STEP = 16;
const SHIFT_STEPS = 4;

/** The width a splitter changes, in CSS pixels. */
export interface SplitterWidth {
  readonly min: number;
  readonly max: number;
  readonly value: number;
  /** Take `width`, clamped to the range. */
  set(width: number): void;
}

export interface SplitterOptions {
  readonly className: string;
  readonly label: string;
  /** The id of the element it resizes. */
  readonly controls: string;
  readonly width: SplitterWidth;
  /** 1 when the element widens as the handle moves right, -1 when it widens to the left. */
  readonly direction: () => 1 | -1;
}

export interface Splitter {
  readonly handle: HTMLElement;
  /** Tells assistive technology the width and range now. */
  update(): void;
}

/**
 * The handle on an element's edge that changes its width: by dragging, and
 * with focus by the Left and Right arrows, Shift for bigger steps, and Home
 * and End for the narrowest and widest.
 */
export function splitter(options: SplitterOptions): Splitter {
  const { className: class_name, label, controls, width, direction } = options;
  const handle = h("div", {
    class: class_name,
    tabIndex: 0,
    role: "separator",
    "aria-orientation": "vertical",
    "aria-controls": controls,
    "aria-label": label,
  });

  const update = (): void => {
    handle.setAttribute("aria-valuemin", String(width.min));
    handle.setAttribute("aria-valuemax", String(width.max));
    handle.setAttribute("aria-valuenow", String(width.value));
  };

  const set = (next: number): void => {
    width.set(next);
    update();
  };

  handle.addEventListener("keydown", (event) => {
    const step = direction() * (event.shiftKey ? KEY_STEP * SHIFT_STEPS : KEY_STEP);
    if (event.key === "ArrowRight") set(width.value + step);
    else if (event.key === "ArrowLeft") set(width.value - step);
    else if (event.key === "Home") set(width.min);
    else if (event.key === "End") set(width.max);
    else return;

    event.preventDefault();
  });

  handle.addEventListener("pointerdown", (event) => {
    if (event.button !== 0) return;

    event.preventDefault();
    const start_x = event.clientX;
    const start_width = width.value;
    handle.setPointerCapture(event.pointerId);
    handle.dataset.dragging = "";

    const on_move = (move: PointerEvent): void => {
      set(start_width + direction() * (move.clientX - start_x));
    };
    const on_end = (): void => {
      delete handle.dataset.dragging;
      handle.removeEventListener("pointermove", on_move);
      handle.removeEventListener("pointerup", on_end);
      handle.removeEventListener("pointercancel", on_end);
    };
    handle.addEventListener("pointermove", on_move);
    handle.addEventListener("pointerup", on_end);
    handle.addEventListener("pointercancel", on_end);
  });

  return { handle, update };
}
