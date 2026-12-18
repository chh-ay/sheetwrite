// The ribbon's floating surfaces: menus, palettes, forms and collapsed
// groups. They form a stack, because a collapsed group's popup can open a
// list of its own, as in Excel. Every surface shares the same dismissal,
// placement and focus-return rules.

import { dialogHeader } from "../dialog-header.js";
import { h } from "../dom.js";
import { listStep } from "../list-step.js";
import {
  drillsDown,
  fillsScreen,
  fitPopup,
  type PopupPlacement,
  popupPosition,
  showInSurface,
} from "../menu-surface.js";
import { leave, setMotionOrigin, stay } from "../motion.js";
import type { IconOverrides } from "../types/grid.js";

/** Popups open under their trigger, with a gap so the two never read as one surface. */
const POPUP_PLACEMENT: PopupPlacement = { side: "below", gap: 4 };
/** How far a submenu overlaps its parent menu, as the context menu's do. */
const SUBMENU_OVERLAP_PX = 2;

/** Elements arrow keys move between inside an open popup. */
const NAVIGABLE =
  '[role="menuitem"]:not([aria-disabled="true"]), [role="option"], button:not(:disabled), input, textarea';

/** Tab stops inside a dialog surface; of a radio group only the checked radio is one. */
const DIALOG_TAB_STOPS =
  'input:not(:disabled):not([type="radio"]), input[type="radio"]:checked:not(:disabled), textarea:not(:disabled), button:not(:disabled)';

export interface PopupOptions {
  /** ARIA role of the surface: "menu", "listbox", "dialog" or "group". */
  readonly role: string;
  readonly label: string;
  /** Move focus into the popup; true when it was opened from the keyboard. */
  readonly focus: boolean;
  /** Runs after the popup closes, e.g. to move a borrowed group body back. */
  readonly onClose?: () => void;
  /**
   * On a phone or touch screen (`drillsDown`), a popup opened from inside
   * another takes its place, with Back first, as the context menu's submenus
   * do, instead of stacking over it.
   */
  readonly drillIn?: boolean;
  /**
   * Beside the trigger instead of below it, its first row level with the
   * trigger, as a submenu flies out beside its row; flipped to the other
   * side when it does not fit.
   */
  readonly beside?: boolean;
  /**
   * On a phone (`fillsScreen`), a popup that holds form fields fills the
   * screen as a dialog under a header with this title and a close button,
   * as the filter dropdown does there, instead of floating beside its
   * trigger with the fields squeezed into the room left.
   */
  readonly sheet?: string;
}

interface OpenPopup {
  readonly surface: HTMLElement;
  readonly trigger: HTMLElement;
  /** Viewport position of the trigger when the popup was placed. */
  readonly anchor: { readonly left: number; readonly top: number };
  /** Viewport size used to place and constrain the surface. */
  readonly viewportWidth: number;
  readonly viewportHeight: number;
  readonly onClose: (() => void) | undefined;
  /** The parent a drill-in popup covers; it shows again when this one closes. */
  readonly covers: HTMLElement | undefined;
  /** What had the focus when the popup opened: a tap leaves it in the grid. */
  readonly opener: Element | null;
}

/** Whether the trigger left the position its popup was placed against. */
function trigger_moved(popup: OpenPopup): boolean {
  const rect = popup.trigger.getBoundingClientRect();
  return (
    Math.abs(rect.left - popup.anchor.left) >= 0.5 || Math.abs(rect.top - popup.anchor.top) >= 0.5
  );
}

/** Focus an element of a popup without a document scroll; see `showInSurface`. */
export function focusInSurface(surface: HTMLElement, element: HTMLElement): void {
  element.focus({ preventScroll: true });
  showInSurface(surface, element);
}

let popup_serial = 0;

export class RibbonPopup {
  /** Open popups, outermost first. */
  private readonly stack: OpenPopup[] = [];
  private readonly listeners = new AbortController();
  /** What `whenAllClosed` asked to run once the last popup closes. */
  private after_close: (() => void) | null = null;

  constructor(
    private readonly host: HTMLElement,
    private readonly icons?: IconOverrides,
  ) {
    const signal = this.listeners.signal;
    document.addEventListener("pointerdown", this.on_outside_pointer, { capture: true, signal });
    document.addEventListener("keydown", this.on_outside_escape, { capture: true, signal });
    // Resize and scroll close a popup only when the geometry it was placed
    // against changed, so a late event does not close it.
    window.addEventListener("resize", this.on_resize, { signal });
    document.addEventListener("scroll", this.on_scroll, { capture: true, signal });
  }

  isOpen(trigger: HTMLElement): boolean {
    return this.stack.some((popup) => popup.trigger === trigger);
  }

  /** Whether `node` is inside an open popup. */
  contains(node: Node | null): boolean {
    return node !== null && this.stack.some((popup) => popup.surface.contains(node));
  }

  /** The innermost open popup's surface. */
  top(): HTMLElement | undefined {
    return this.stack.at(-1)?.surface;
  }

  /**
   * Open `surface` below `trigger`. Popups that contain the trigger stay open
   * as its parents; any others close first.
   */
  open(trigger: HTMLElement, surface: HTMLElement, options: PopupOptions): void {
    let parents = this.stack.length;
    while (parents > 0 && !this.stack[parents - 1]?.surface.contains(trigger)) parents -= 1;
    this.close_above(parents, false);
    const parent = parents > 0 ? this.stack[parents - 1]?.surface : undefined;
    const sheet =
      options.sheet !== undefined &&
      fillsScreen() &&
      surface.querySelector(".sheetwrite-ribbon-field") !== null;
    const covers = !sheet && options.drillIn === true && drillsDown() ? parent : undefined;

    popup_serial += 1;
    surface.id = `sheetwrite-ribbon-popup-${popup_serial}`;
    // Every popup is a menu surface with the ribbon's dense rows and controls.
    surface.classList.add("sheetwrite-ribbon-popup", "sheetwrite-menu", "sheetwrite-scope");
    surface.dataset.density = "compact";
    surface.setAttribute("role", sheet ? "dialog" : options.role);
    surface.setAttribute("aria-label", options.label);
    surface.addEventListener("keydown", this.on_keydown);
    trigger.setAttribute("aria-expanded", "true");
    trigger.setAttribute("aria-controls", surface.id);
    if (covers !== undefined) surface.prepend(this.back_row(trigger, covers));
    if (sheet && options.sheet !== undefined) {
      const { header, close } = dialogHeader(options.sheet, `${surface.id}-title`, this.icons);
      close.addEventListener("click", () => this.closeFrom(trigger, true));
      surface.prepend(header);
      surface.dataset.layout = "screen";
    }

    // A fixed surface does not move the trigger, so this is also its placed position.
    const anchor = trigger.getBoundingClientRect();
    // A popup beside or under its trigger grows out of it; a phone's sheet and
    // a drill-in page show in place.
    const grows = !sheet && covers === undefined;
    stay(surface);
    if (grows) surface.dataset.motion = "grow";
    // Fixed before it is attached: a surface in the page's flow, even for one
    // layout, makes the browser's scroll anchoring scroll the page, which
    // moves the trigger and closes the popup.
    surface.style.position = "fixed";
    surface.style.left = "0px";
    surface.style.top = "0px";
    this.host.appendChild(surface);
    this.stack.push({
      surface,
      trigger,
      anchor: { left: anchor.left, top: anchor.top },
      viewportWidth: window.innerWidth,
      viewportHeight: window.innerHeight,
      onClose: options.onClose,
      covers,
      opener: document.activeElement,
    });
    if (sheet) this.place_sheet(surface);
    else if (covers !== undefined) this.place_over(covers, surface);
    else if (options.beside === true && parent !== undefined) {
      this.place_beside(parent, anchor, surface);
    } else this.place(anchor, surface);
    if (grows) setMotionOrigin(surface, anchor, surface.getBoundingClientRect());

    if (options.focus) this.focus_first(surface);
  }

  /** Focus the first row of the popup `trigger` opened. */
  focusFirst(trigger: HTMLElement): void {
    const popup = this.stack.find((candidate) => candidate.trigger === trigger);
    if (popup !== undefined) this.focus_first(popup.surface);
  }

  /** The first row, not a drill-in popup's Back: the next press acts on the list. */
  private focus_first(surface: HTMLElement): void {
    const rows = [...surface.querySelectorAll<HTMLElement>(NAVIGABLE)];
    const first = rows.find((row) => !row.matches(".sheetwrite-ribbon-back")) ?? rows[0];
    if (first !== undefined) focusInSurface(surface, first);
  }

  /** A drill-in popup's first row: Back, which shows the popup it covers again. */
  private back_row(trigger: HTMLElement, covers: HTMLElement): HTMLButtonElement {
    const back = h(
      "button",
      {
        type: "button",
        class: "sheetwrite-row sheetwrite-ribbon-back",
        "aria-label": `Back to ${covers.getAttribute("aria-label") ?? "the menu"}`,
      },
      h("span", "sheetwrite-label", "‹ Back"),
    );
    back.addEventListener("click", () => this.closeFrom(trigger, true));
    return back;
  }

  /**
   * In the place of the popup it covers, at least as wide, which hides until
   * Back. It keeps its box, so the trigger inside it keeps its place too.
   */
  private place_over(covers: HTMLElement, surface: HTMLElement): void {
    const box = covers.getBoundingClientRect();
    surface.style.position = "fixed";
    surface.style.left = covers.style.left;
    surface.style.top = covers.style.top;
    surface.style.minWidth = `${box.width}px`;
    covers.style.visibility = "hidden";
  }

  /**
   * Over the whole viewport, as a phone's sheet. A transformed ancestor
   * makes "fixed" relative to it, so measure where (0, 0) lands, as `place`
   * does.
   */
  private place_sheet(surface: HTMLElement): void {
    const { clientWidth: width, clientHeight: height } = document.documentElement;
    const origin = surface.getBoundingClientRect();
    surface.style.left = `${-origin.left}px`;
    surface.style.top = `${-origin.top}px`;
    surface.style.width = `${width}px`;
    surface.style.height = `${height}px`;
  }

  /**
   * Beside `parent`, overlapping it a little so the pointer crosses without
   * leaving both; flipped to the left when the right edge would clip it, as
   * the context menu's submenus are (context-menu.ts).
   */
  private place_beside(parent: HTMLElement, anchor: DOMRect, surface: HTMLElement): void {
    const box = parent.getBoundingClientRect();
    const width = surface.offsetWidth;
    let left = box.right - SUBMENU_OVERLAP_PX;
    if (left + width > window.innerWidth) {
      left = Math.max(0, box.left - width + SUBMENU_OVERLAP_PX);
    }
    // The first row lines up with the trigger row: up by the surface's inset.
    const inset = Number.parseFloat(getComputedStyle(surface).paddingTop) || 0;
    const top = Math.max(
      0,
      Math.min(anchor.top - inset, window.innerHeight - surface.offsetHeight),
    );
    // Where (0, 0) lands, for a transformed ancestor, as `place` measures it.
    const origin = surface.getBoundingClientRect();
    surface.style.left = `${left - origin.left}px`;
    surface.style.top = `${top - origin.top}px`;
  }

  /** Close the popup `trigger` opened, and any popups opened from inside it. */
  closeFrom(trigger: HTMLElement, returnFocus: boolean): void {
    const index = this.stack.findIndex((popup) => popup.trigger === trigger);
    if (index !== -1) this.close_above(index, returnFocus);
  }

  /**
   * Run `fn` once the last open popup closes, by any path: Esc, a press
   * outside, a command run from it. A later call replaces it.
   */
  whenAllClosed(fn: () => void): void {
    this.after_close = fn;
  }

  /** Close every popup, e.g. after a command ran. */
  closeAll(returnFocus: boolean): void {
    this.close_above(0, returnFocus);
  }

  /** Close the innermost popup only, as Esc does. */
  closeTop(returnFocus: boolean): void {
    this.close_above(Math.max(0, this.stack.length - 1), returnFocus);
  }

  destroy(): void {
    this.closeAll(false);
    this.listeners.abort();
  }

  /**
   * Close popups from the top down until `keep` remain. With `return_focus`,
   * focus goes to the trigger of the last popup closed, which is still on
   * screen because everything above it is gone. The trigger can be in a parent
   * popup, so the focus must not scroll the page (see `focusInSurface`).
   */
  private close_above(keep: number, return_focus: boolean): void {
    let focus_target: HTMLElement | null = null;
    while (this.stack.length > keep) {
      const popup = this.stack.pop();
      if (popup === undefined) break;
      popup.surface.removeEventListener("keydown", this.on_keydown);
      const { surface } = popup;
      leave(surface, () => surface.remove());
      popup.trigger.setAttribute("aria-expanded", "false");
      popup.trigger.removeAttribute("aria-controls");
      popup.covers?.style.removeProperty("visibility");
      popup.onClose?.();
      focus_target = popup.trigger;
    }
    if (return_focus) focus_target?.focus({ preventScroll: true });
    const after_close = this.after_close;
    if (this.stack.length === 0 && after_close !== null) {
      this.after_close = null;
      after_close();
    }
  }

  /**
   * Below the trigger, flipped above or shifted left to stay on screen. The
   * surface is fixed so the grid host's `overflow: hidden` cannot clip it. A
   * transformed ancestor would make "fixed" relative to that ancestor instead
   * of the viewport, so measure where (0, 0) actually lands and subtract it.
   * The surface is never wider than the viewport, so its contents wrap
   * (ribbon.css), and scrolls when it is too tall for either side (`fitPopup`).
   */
  private place(anchor: DOMRect, surface: HTMLElement): void {
    const origin = fitPopup(surface, anchor, POPUP_PLACEMENT);
    const { left, top } = popupPosition(anchor, origin, POPUP_PLACEMENT);
    surface.style.left = `${left - origin.left}px`;
    surface.style.top = `${top - origin.top}px`;
  }

  /** A press outside closes every popup it is not inside. */
  private readonly on_outside_pointer = (event: PointerEvent): void => {
    const target = event.target;
    if (!(target instanceof Node)) return;
    let keep = this.stack.length;
    while (keep > 0) {
      const popup = this.stack[keep - 1];
      if (popup === undefined || popup.surface.contains(target) || popup.trigger.contains(target)) {
        break;
      }
      keep -= 1;
    }
    this.close_above(keep, false);
  };

  /**
   * Escape closes the innermost popup while the focus is still where it was
   * when the popup opened. A touch press opens a popup and leaves the focus
   * in the grid, so the key never reaches the popup's own handler, which
   * closes it when the focus is inside. Focus that moved on, to another
   * grid's formula bar for example, keeps its Escape.
   */
  private readonly on_outside_escape = (event: KeyboardEvent): void => {
    if (event.key !== "Escape") return;
    const innermost = this.stack.at(-1);
    if (innermost === undefined) return;
    if (!(event.target instanceof Node)) return;
    if (innermost.surface.contains(event.target)) return;
    // The page's body holds everything, so a popup opened with no focus owns
    // only the keys that still reach the body itself.
    const opener = innermost.opener;
    const owned =
      opener === document.body ? event.target === opener : opener?.contains(event.target) === true;
    if (!owned) return;
    event.preventDefault();
    event.stopPropagation();
    this.close_above(this.stack.length - 1, false);
  };

  /**
   * Close the popups whose trigger moved. A scroll that leaves every trigger
   * in place keeps them open: a scroll inside a popup (a long font list), or
   * a page scroll event that WebKit delivers after the popup opened, for a
   * scroll that happened before.
   */
  private readonly on_scroll = (): void => {
    const moved = this.stack.findIndex(trigger_moved);
    if (moved !== -1) this.close_above(moved, false);
  };

  /** A late resize must not dismiss a popup placed after that resize. */
  private readonly on_resize = (): void => {
    const changed = this.stack.findIndex(
      (popup) =>
        popup.viewportWidth !== window.innerWidth ||
        popup.viewportHeight !== window.innerHeight ||
        trigger_moved(popup),
    );
    if (changed !== -1) this.close_above(changed, false);
  };

  private readonly on_keydown = (event: KeyboardEvent): void => {
    // Popups are mounted in the grid host too, so plain keys stop here, as in
    // `Ribbon.on_keydown`.
    if (!event.ctrlKey && !event.metaKey) event.stopPropagation();
    // Nested surfaces both hear the key; only the innermost one acts on it.
    const surface = event.currentTarget;
    if (!(surface instanceof HTMLElement) || this.stack.at(-1)?.surface !== surface) return;

    // A form keeps Tab inside itself, wrapping at the ends; menus and lists
    // close on Tab, as Excel's do. The form moves focus itself, because a
    // native Tab can scroll the page as well (see `focusInSurface`).
    if (event.key === "Tab" && surface.getAttribute("role") === "dialog") {
      const stops = [...surface.querySelectorAll<HTMLElement>(DIALOG_TAB_STOPS)];
      if (stops.length === 0) return;

      event.preventDefault();
      // From outside the stops, Tab starts at the first one and Shift+Tab at the last.
      const current = stops.findIndex((stop) => stop === document.activeElement);
      const offset = event.shiftKey ? -1 : 1;
      let next: number;
      if (current === -1) next = event.shiftKey ? stops.length - 1 : 0;
      else next = (current + offset + stops.length) % stops.length;
      const target = stops[next];
      if (target !== undefined) focusInSurface(surface, target);
      return;
    }
    if (event.key === "Escape" || event.key === "Tab") {
      if (event.key === "Escape") event.preventDefault();
      this.close_above(this.stack.length - 1, true);
      return;
    }

    // Text fields keep their own caret keys.
    if (event.target instanceof HTMLInputElement || event.target instanceof HTMLTextAreaElement) {
      return;
    }

    const items = [...surface.querySelectorAll<HTMLElement>(NAVIGABLE)];
    const current = items.findIndex((element) => element === document.activeElement);
    const next = listStep(event.key, current, items.length, { wrap: true, orientation: "both" });
    if (next === null) return;
    event.preventDefault();
    const target = items[next];
    if (target !== undefined) focusInSurface(surface, target);
  };
}
