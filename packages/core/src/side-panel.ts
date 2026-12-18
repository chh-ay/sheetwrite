// Chrome of the docked side panel: a resize handle on its inner edge and a
// header with the title and a close button over a scrolling body. The grid
// owns the host element, the panel's width and when a panel opens; this
// module only builds what goes inside it. The panel is not modal: the sheet
// stays usable while it is open.

import { h } from "./dom.js";
import { iconNode } from "./icons/resolve.js";
import { leave } from "./motion.js";
import { checkIconStyles, checkStylePart } from "./style-parts.js";
import type { GridPanel, IconOverrides } from "./types/grid.js";

/**
 * Controls that take keyboard focus when the panel opens. A control with
 * `tabindex="-1"` is not a tab stop, such as an unchecked radio of a group
 * whose one stop is its checked radio.
 */
const FOCUSABLE =
  ':is(button, input, select, textarea):not(:disabled):not([tabindex="-1"]), [tabindex="0"]';

/** The width a panel opens at until the user resizes one, in CSS pixels. */
const DEFAULT_WIDTH = 320;
/** The narrowest panel whose fields and buttons still fit, in CSS pixels. */
const MIN_WIDTH = 280;
/** The widest panel; past this, lines get too long to read. */
const MAX_WIDTH = 720;
/** The width of cells a panel always leaves beside it, in CSS pixels. */
const MIN_CELLS_WIDTH = 160;
/** A grid narrower than this, a phone's, shows a panel over its whole width. */
const COVER_BELOW = 600;
/** One arrow-key step of the resize handle; Shift+arrow moves four. */
const KEY_STEP = 16;
const SHIFT_STEPS = 4;

let panel_serial = 0;

/**
 * The side panel's width. The grid keeps one for its whole life, and it
 * remembers a width for each panel, by title, as Excel does for its task
 * panes: a width the user drags or keys to stays for that panel when it opens
 * again later in the session. The range follows the grid: the panel leaves at
 * least 160 px of cells, but never narrows below 280 px. A narrower grid
 * shrinks the panel only while it is narrow; the chosen width comes back when
 * the grid widens. Below 600 px the panel covers the whole grid instead, and
 * cannot be resized.
 */
export class PanelWidth {
  private readonly chosen_by_panel = new Map<string, number>();
  private panel_title = "";
  private watcher: (() => void) | undefined;

  /**
   * @param host_width - The grid's width now; 0 while it is not laid out,
   *   which leaves the panel's width unlimited by it.
   * @param apply - Puts the panel at the width it takes now.
   */
  constructor(
    private readonly host_width: () => number,
    private readonly apply: () => void,
  ) {}

  readonly min = MIN_WIDTH;

  get max(): number {
    const host_width = this.host_width();
    if (host_width === 0) return MAX_WIDTH;
    return Math.max(MIN_WIDTH, Math.min(MAX_WIDTH, host_width - MIN_CELLS_WIDTH));
  }

  /** Take the width remembered for the panel titled `title`; call it before placing the panel. */
  select(title: string): void {
    this.panel_title = title;
  }

  /** The width the open panel takes beside the cells in the grid's width now. */
  get value(): number {
    const chosen = this.chosen_by_panel.get(this.panel_title) ?? DEFAULT_WIDTH;
    return Math.min(Math.max(chosen, MIN_WIDTH), this.max);
  }

  /** Whether the panel covers the whole grid, which is too narrow to share. */
  get covers(): boolean {
    const host_width = this.host_width();
    return host_width !== 0 && host_width < COVER_BELOW;
  }

  /** Choose `width` for the open panel, clamped to the range, and put the panel at it. */
  set(width: number): void {
    this.chosen_by_panel.set(
      this.panel_title,
      Math.min(Math.max(Math.round(width), MIN_WIDTH), this.max),
    );
    this.apply();
    this.watcher?.();
  }

  /** The grid changed its width: the open panel's handle shows the new range. */
  resized(): void {
    this.watcher?.();
  }

  /** Call `watcher` after each change of width or range, until the returned stop. */
  watch(watcher: () => void): () => void {
    this.watcher = watcher;
    return () => {
      if (this.watcher === watcher) this.watcher = undefined;
    };
  }
}

/**
 * The window-splitter handle on the panel's inner edge. Dragging it resizes
 * the panel; with focus, Left and Right arrows widen and narrow it, Shift
 * takes bigger steps, and Home and End go to the narrowest and widest. It is
 * hidden while the panel covers the grid. Returns the handle and a stop for
 * its updates.
 */
function resize_handle(
  width: PanelWidth,
  panel_id: string,
  title: string,
): [HTMLElement, () => void] {
  const handle = h("div", {
    class: "sheetwrite-panel-resize",
    tabIndex: 0,
    role: "separator",
    "aria-orientation": "vertical",
    "aria-controls": panel_id,
    "aria-label": `Resize ${title}`,
    "aria-valuemin": String(width.min),
  });

  const show = (): void => {
    handle.hidden = width.covers;
    handle.setAttribute("aria-valuemax", String(width.max));
    handle.setAttribute("aria-valuenow", String(width.value));
  };
  show();
  const stop = width.watch(show);

  handle.addEventListener("keydown", (event) => {
    const step = event.shiftKey ? KEY_STEP * SHIFT_STEPS : KEY_STEP;
    // The handle is on the panel's left edge: moving it left widens the panel.
    if (event.key === "ArrowLeft") width.set(width.value + step);
    else if (event.key === "ArrowRight") width.set(width.value - step);
    else if (event.key === "Home") width.set(width.min);
    else if (event.key === "End") width.set(width.max);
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
    const on_move = (move: PointerEvent): void => width.set(start_width + start_x - move.clientX);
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

  return [handle, stop];
}

/**
 * Build the panel inside `host` and render its body. Unless the panel asks
 * not to (`focus: false`), focus moves to the first control in the body, or to
 * the close button when the body has none. Escape inside the panel and the
 * close button call `close`, which closes it through the grid. `icons` are
 * the host's overrides for the close glyph. Returns a disposer that runs the
 * body's cleanup and removes the DOM.
 */
export function mountSidePanel(
  host: HTMLElement,
  content: GridPanel,
  width: PanelWidth,
  close: () => void,
  icons: IconOverrides | undefined,
): () => void {
  panel_serial += 1;
  const panel_id = `sheetwrite-panel-${panel_serial}`;
  const title_id = `${panel_id}-title`;

  const panel = h("section", {
    class: "sheetwrite-panel sheetwrite-surface",
    id: panel_id,
    role: "complementary",
    "aria-labelledby": title_id,
    "data-motion": "pane",
  });

  const close_button = h(
    "button",
    {
      type: "button",
      class: "sheetwrite-panel-close sheetwrite-icon-button",
      "data-variant": "ghost",
      title: "Close",
      "aria-label": `Close ${content.title}`,
    },
    h("span", { class: "sheetwrite-icon-slot", "aria-hidden": "true" }, iconNode("close", icons)),
  );
  close_button.addEventListener("click", () => close());
  const header = h(
    "div",
    "sheetwrite-panel-header",
    h("h2", { class: "sheetwrite-panel-title", id: title_id }, content.title),
    close_button,
  );

  const body = h("div", "sheetwrite-panel-body");
  const [handle, stop_handle] = resize_handle(width, panel_id, content.title);
  panel.append(handle, header, body);

  // The panel sits inside the grid host, whose handler treats plain keys as
  // cell navigation and typing. Keep them here; Ctrl/Cmd shortcuts (undo)
  // still reach the grid, as they do from the ribbon.
  const on_keydown = (event: KeyboardEvent): void => {
    if (!event.ctrlKey && !event.metaKey) event.stopPropagation();
    if (event.key !== "Escape" || event.defaultPrevented) return;
    event.preventDefault();
    close();
  };
  panel.addEventListener("keydown", on_keydown);

  host.appendChild(panel);
  const cleanup = content.render(body);
  checkStylePart(panel, "panels", `The ${content.title} panel`);
  checkIconStyles(panel, `The ${content.title} panel`);
  if (content.focus !== false) (body.querySelector<HTMLElement>(FOCUSABLE) ?? close_button).focus();

  let disposed = false;
  return () => {
    if (disposed) return;
    disposed = true;
    cleanup();
    stop_handle();
    panel.removeEventListener("keydown", on_keydown);
    slide_out(panel, host);
  };
}

/**
 * The cells take a closing pane's room at once; the pane slides out over
 * them from where it was, out of the host the grid hides, and then goes.
 */
function slide_out(panel: HTMLElement, host: HTMLElement): void {
  const parent = host.parentElement;
  if (parent === null) {
    panel.remove();
    return;
  }
  const box = panel.getBoundingClientRect();
  const frame = parent.getBoundingClientRect();
  panel.style.position = "absolute";
  panel.style.left = `${box.left - frame.left - parent.clientLeft}px`;
  panel.style.top = `${box.top - frame.top - parent.clientTop}px`;
  panel.style.width = `${box.width}px`;
  panel.style.height = `${box.height}px`;
  parent.append(panel);
  leave(panel, () => panel.remove());
}
