/** Shared placement rule of popups: where an anchored popup sits in the viewport. */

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
 * Top of a surface `height` tall that opens at a cell, in a host `room` tall:
 * at `below`, or ending at `above` where only that side has room for it.
 */
export function topAtCell(below: number, above: number, height: number, room: number): number {
  const top = below + height > room && above >= height ? above - height : below;
  return Math.max(0, Math.min(top, room - height));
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
