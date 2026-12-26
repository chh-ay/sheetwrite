/** The one placement rule of popups: where a surface that opens at a cell or a control goes. */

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

/** The area a popup stays inside, in the coordinates of its anchor. */
export interface PopupRoom {
  readonly left: number;
  readonly top: number;
  readonly right: number;
  readonly bottom: number;
}

/** The viewport's visible area, which leaves out the page's scrollbars, less `POPUP_VIEWPORT_MARGIN`. */
function window_room(): PopupRoom {
  const { clientWidth: width, clientHeight: height } = document.documentElement;
  return {
    left: POPUP_VIEWPORT_MARGIN,
    top: POPUP_VIEWPORT_MARGIN,
    right: width - POPUP_VIEWPORT_MARGIN,
    bottom: height - POPUP_VIEWPORT_MARGIN,
  };
}

/**
 * Position of a popup of `size` anchored to `anchor`. The popup is
 * left-aligned with its anchor, sits on `placement.side` when it fits there,
 * on the other side when it fits only there, and else on the roomier one. It
 * stays inside `room`, over its anchor if it must.
 */
export function popupPosition(
  anchor: Pick<DOMRectReadOnly, "left" | "top" | "bottom">,
  size: Pick<DOMRectReadOnly, "width" | "height">,
  placement: PopupPlacement,
  room: PopupRoom = window_room(),
): { left: number; top: number } {
  const below = anchor.bottom + placement.gap;
  const above = anchor.top - placement.gap - size.height;
  const spare_below = room.bottom - size.height - below;
  const spare_above = above - room.top;
  const is_below =
    spare_below >= 0 && spare_above >= 0 ? placement.side === "below" : spare_below >= spare_above;
  const inside = (at: number, first: number, last: number) => Math.max(first, Math.min(at, last));
  return {
    left: inside(anchor.left, room.left, room.right - size.width),
    top: inside(is_below ? below : above, room.top, room.bottom - size.height),
  };
}

/**
 * Size `surface` so it fits `room` beside `anchor`: never wider than the
 * room, and, when it is too tall for either side, only as tall as
 * the roomier side, so it scrolls instead of running off screen (a phone).
 * Returns its size after that, for `popupPosition`.
 */
export function fitPopup(
  surface: HTMLElement,
  anchor: Pick<DOMRectReadOnly, "top" | "bottom">,
  placement: PopupPlacement,
  room: PopupRoom = window_room(),
): DOMRect {
  surface.style.maxWidth = `${room.right - room.left}px`;
  const size = surface.getBoundingClientRect();
  const room_below = room.bottom - anchor.bottom - placement.gap;
  const room_above = anchor.top - placement.gap - room.top;
  if (size.height <= room_below || size.height <= room_above) return size;
  surface.style.maxHeight = `${Math.max(room_below, room_above)}px`;
  return surface.getBoundingClientRect();
}

/** The box of a cell in its host, the grid's viewport. */
interface CellBox {
  readonly x: number;
  readonly y: number;
  readonly w: number;
  readonly h: number;
}

/** Where `surface`, inside `host`, opens at the cell at `box`: under it, or over it near the host's lower edge. */
export function positionAtCell(
  host: HTMLElement,
  surface: HTMLElement,
  box: CellBox,
  gap = 0,
): { left: number; top: number } {
  const anchor = { left: box.x, top: box.y, bottom: box.y + box.h };
  const room = { left: 0, top: 0, right: host.clientWidth, bottom: host.clientHeight };
  const { style } = surface;
  // At the start, with its own height: near an edge an absolute box shrinks.
  style.left = "0px";
  style.maxHeight = "";
  fitPopup(surface, anchor, { side: "below", gap }, room);
  const size = { width: surface.offsetWidth, height: surface.offsetHeight };
  return popupPosition(anchor, size, { side: "below", gap }, room);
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
