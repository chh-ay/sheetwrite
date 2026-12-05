/**
 * The menu and listbox primitive: where an anchored popup sits in the
 * viewport, when a popup drills down or fills a phone's screen, a row of a
 * menu or list, and the keys that move through one.
 */

import { h } from "./dom.js";

/** Least distance between a popup and the viewport edge. */
export const POPUP_VIEWPORT_MARGIN = 8;

/**
 * Screens with no room for a popup beside the one it opens from: phone widths
 * (grid.css's phone breakpoint) and touch screens, where a fly-out would cover
 * the rows the finger just used. There the second popup drills down in place
 * of the first, with Back.
 */
const DRILL_DOWN_QUERY = "(max-width: 37.5em), (pointer: coarse)";

/** Whether a popup opened from another drills down in its place (`DRILL_DOWN_QUERY`). */
export function drillsDown(): boolean {
  return typeof matchMedia === "function" && matchMedia(DRILL_DOWN_QUERY).matches;
}

/** A phone: a window under 600 CSS px, grid.css's phone breakpoint. */
const PHONE_QUERY = "(max-width: 37.5em)";

/**
 * Whether a tall popup fills the screen instead of sitting beside its
 * anchor: on a phone, as a large dialog does there (grid.css). Beside its
 * anchor it would get only the room above or below a header row.
 */
export function fillsScreen(): boolean {
  return typeof matchMedia === "function" && matchMedia(PHONE_QUERY).matches;
}

/** Where an anchored popup goes: on which side of its anchor, and how far from it. */
export interface PopupPlacement {
  /** Side tried first; the popup flips to the other side when it does not fit. */
  readonly side: "below" | "above";
  readonly gap: number;
}

/**
 * Viewport position of a popup of `size` anchored to `anchor`. The popup is
 * left-aligned with its anchor, sits on `placement.side` when it fits there,
 * and stays `POPUP_VIEWPORT_MARGIN` inside the viewport's visible area, which
 * leaves out the page's scrollbars.
 */
export function popupPosition(
  anchor: Pick<DOMRectReadOnly, "left" | "top" | "bottom">,
  size: Pick<DOMRectReadOnly, "width" | "height">,
  placement: PopupPlacement,
): { left: number; top: number } {
  const { clientWidth: client_width, clientHeight: client_height } = document.documentElement;
  const max_left = client_width - size.width - POPUP_VIEWPORT_MARGIN;
  const left = Math.max(POPUP_VIEWPORT_MARGIN, Math.min(anchor.left, max_left));
  const below = anchor.bottom + placement.gap;
  const above = anchor.top - size.height - placement.gap;
  const fits_below = below + size.height <= client_height - POPUP_VIEWPORT_MARGIN;
  const fits_above = above >= POPUP_VIEWPORT_MARGIN;
  const prefer_below =
    placement.side === "below" ? fits_below || !fits_above : !fits_above && fits_below;
  return { left, top: Math.max(POPUP_VIEWPORT_MARGIN, prefer_below ? below : above) };
}

/**
 * Size `surface` so it fits the viewport beside `anchor`: never wider than
 * the viewport, and, when it is too tall for either side, only as tall as
 * the roomier side, so it scrolls instead of running off screen (a phone).
 * Returns its size after that, for `popupPosition`.
 */
export function fitPopup(
  surface: HTMLElement,
  anchor: Pick<DOMRectReadOnly, "top" | "bottom">,
  placement: PopupPlacement,
): DOMRect {
  const { clientWidth: client_width, clientHeight: client_height } = document.documentElement;
  surface.style.maxWidth = `${client_width - 2 * POPUP_VIEWPORT_MARGIN}px`;
  const size = surface.getBoundingClientRect();
  const room_below = client_height - anchor.bottom - placement.gap - POPUP_VIEWPORT_MARGIN;
  const room_above = anchor.top - placement.gap - POPUP_VIEWPORT_MARGIN;
  if (size.height <= room_below || size.height <= room_above) return size;
  surface.style.maxHeight = `${Math.max(room_below, room_above)}px`;
  return surface.getBoundingClientRect();
}

/**
 * Scroll only the surface to show an element of a popup, when the surface is
 * taller than its maximum height. `scrollIntoView` and a focus scroll can also
 * scroll the document (WebKit does, even for a fixed surface); that moves the
 * trigger, which closes the popup.
 */
export function showInSurface(surface: HTMLElement, element: HTMLElement): void {
  const shown = surface.getBoundingClientRect();
  const box = element.getBoundingClientRect();
  if (box.top < shown.top) surface.scrollTop -= shown.top - box.top;
  else if (box.bottom > shown.bottom) surface.scrollTop += box.bottom - shown.bottom;
}

/** How long the pointer rests on a submenu row before its list opens, as in Excel. */
export const SUBMENU_HOVER_MS = 120;

/** What one row of a menu or list shows. */
export interface MenuRow {
  readonly label: string;
  /** The row's ARIA role; a menu item when absent. */
  readonly role?: "menuitem" | "menuitemcheckbox" | "option";
  /**
   * The glyph column: a glyph, or null for an empty column that keeps the
   * labels of a menu with glyphs in line. Absent, the row has no column.
   */
  readonly icon?: Node | null;
  /** The row opens a submenu: it ends in the chevron and says so to assistive technology. */
  readonly submenu?: boolean;
  /** The area's class, after the row primitive's. */
  readonly className?: string;
}

/**
 * One row of a menu or list on the row primitive (primitives.css), which
 * gives it the touch target: its role, out of the tab order for the roving
 * focus, its glyph column, its label and, for a submenu, the chevron.
 */
export function menuRow<K extends "button" | "div">(
  tag: K,
  row: MenuRow,
): HTMLElementTagNameMap[K] {
  const element = h(tag, row.className ? `sheetwrite-row ${row.className}` : "sheetwrite-row");
  if (element instanceof HTMLButtonElement) element.type = "button";
  element.setAttribute("role", row.role ?? "menuitem");
  element.tabIndex = -1;
  if (row.icon !== undefined) {
    const slot = h("span", { className: "sheetwrite-icon-slot", "aria-hidden": "true" });
    if (row.icon !== null) slot.append(row.icon);
    element.append(slot);
  }
  element.append(h("span", "sheetwrite-label", row.label));
  if (row.submenu === true) {
    element.setAttribute("aria-haspopup", "menu");
    element.setAttribute("aria-expanded", "false");
    element.append(
      h("span", {
        className: "sheetwrite-chevron",
        "data-direction": "end",
        "aria-hidden": "true",
      }),
    );
  }
  return element;
}

/** How {@link listStep} moves. */
export interface ListMoves {
  /** Past either end to the other, as a menu does; else it stops there, as a list does. */
  readonly wrap: boolean;
  /**
   * The arrows that move: Down and Up for a list or menu (the default), Right
   * and Left for a row of tabs or buttons, or both for a surface of either.
   */
  readonly orientation?: "vertical" | "horizontal" | "both";
  /** How far Page Down and Page Up move; without it they move nothing. */
  readonly page?: number;
  /**
   * Whether an item can take the move. A move lands on the nearest such
   * item, searching on in the arrow's direction, or back toward the current
   * item for Home, End and a page; it stays put when there is none.
   */
  readonly enabled?: (index: number) => boolean;
}

/**
 * The item a key moves to among `count` items from `current` (-1 when none
 * is current): an arrow of the orientation moves by one, Page Down and Page
 * Up by a page, Home and End to the ends. From no item, a move forward
 * starts at the first and a move back at the last. Null when the key moves
 * nothing.
 */
export function listStep(
  key: string,
  current: number,
  count: number,
  moves: ListMoves,
): number | null {
  if (count === 0) return null;
  const vertical = moves.orientation !== "horizontal";
  const horizontal = moves.orientation === "horizontal" || moves.orientation === "both";
  const forward = (vertical && key === "ArrowDown") || (horizontal && key === "ArrowRight");
  const back = (vertical && key === "ArrowUp") || (horizontal && key === "ArrowLeft");
  const page =
    moves.page !== undefined && (key === "PageDown" || key === "PageUp") ? moves.page : 0;
  let target: number;
  if (key === "Home") target = 0;
  else if (key === "End") target = count - 1;
  else if (!forward && !back && page === 0) return null;
  else if (current < 0) target = forward || key === "PageDown" ? 0 : count - 1;
  else {
    const next = current + (forward ? 1 : back ? -1 : key === "PageDown" ? page : -page);
    target = moves.wrap ? (next + count) % count : Math.max(0, Math.min(count - 1, next));
  }
  const enabled = moves.enabled;
  if (enabled === undefined) return target;
  const toward = forward || key === "Home" || key === "PageUp" ? 1 : -1;
  for (let at = target; at >= 0 && at < count; at += toward) if (enabled(at)) return at;
  return current;
}
