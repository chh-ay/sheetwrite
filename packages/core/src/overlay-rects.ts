/**
 * The styles of the overlay's pooled rect divs, written only when they change.
 *
 * The overlay repaints on every scroll and resize frame, and with an active
 * cell every frame draws the focus ring, the selection and the fill handle
 * again. A div that keeps its box and colours between two frames is given no
 * style at all, and a moved one only its new left and top: each inline style
 * write costs the browser a style invalidation, and a test DOM much more.
 */

/** A pooled rect's outline: the plain mark, the focus ring, a fill preview, or none. */
export interface RectOutline {
  readonly width: string;
  readonly style: string;
}

export const SOLID_OUTLINE: RectOutline = { width: "1.5px", style: "solid" };
export const RING_OUTLINE: RectOutline = { width: "2px", style: "solid" };
export const DASHED_OUTLINE: RectOutline = { width: "1.5px", style: "dashed" };
export const THIN_OUTLINE: RectOutline = { width: "1px", style: "solid" };
export const NO_OUTLINE: RectOutline = { width: "1.5px", style: "none" };

/**
 * The box, fill and outline a pooled div was last given. NaN and null mean
 * not written yet, or no longer known (a cut's dashes replace the background).
 */
export interface WrittenRect {
  left: number;
  top: number;
  width: number;
  height: number;
  background: string | null;
  outlineColor: string | null;
  outlineWidth: string | null;
  outlineStyle: string | null;
}

export function unwrittenRect(): WrittenRect {
  return {
    left: Number.NaN,
    top: Number.NaN,
    width: Number.NaN,
    height: Number.NaN,
    background: null,
    outlineColor: null,
    outlineWidth: null,
    outlineStyle: null,
  };
}

/** The custom properties an icon or a pivot +/- button sets on a pooled div. */
const POOLED_CUSTOM_PROPERTIES = [
  "--sheetwrite-icon-size",
  "--sheetwrite-expand-line",
  "--sheetwrite-expand-arm",
] as const;

/** The attributes the overlay's other marks put on a pooled div. */
const POOLED_ATTRIBUTES = [
  "data-filtered",
  "data-pivot",
  "data-icon",
  "data-sheetwrite-presence",
  "data-sheetwrite-flash",
  "data-sheetwrite-presence-range",
  "aria-hidden",
  "title",
] as const;

/**
 * Clear what another use left on a pooled div, so it can serve another rect:
 * a cut's moving dashes, a class, attributes, text and the inline styles of a
 * note marker's clip, a placeholder's font or an icon's size. A style is
 * written only when it is set.
 */
export function clearRect(el: HTMLDivElement, written: WrittenRect): void {
  if (el.hasAttribute("data-sheetwrite-cut")) {
    el.removeAttribute("data-sheetwrite-cut");
    for (const animation of el.getAnimations?.() ?? []) animation.cancel();
    // The dashes are background longhands, which only a background write clears.
    written.background = null;
  }
  if (el.className) el.className = "";
  for (const name of POOLED_ATTRIBUTES) el.removeAttribute(name);
  if (el.style.clipPath) el.style.clipPath = "";
  for (const name of POOLED_CUSTOM_PROPERTIES) {
    if (el.style.getPropertyValue(name)) el.style.removeProperty(name);
  }
  if (el.firstChild) el.textContent = "";
  if (el.style.color) el.style.color = "";
  if (el.style.font) el.style.font = "";
  if (el.style.lineHeight) el.style.lineHeight = "";
  if (el.style.paddingLeft) el.style.paddingLeft = "";
  if (el.style.cursor) el.style.cursor = "";
}

/** Give a pooled div this box, fill and outline, writing only what differs from `written`. */
export function writeRect(
  el: HTMLDivElement,
  written: WrittenRect,
  left: number,
  top: number,
  width: number,
  height: number,
  background: string,
  border: string,
  outline: RectOutline,
): void {
  const shown_width = Math.max(0, width);
  const shown_height = Math.max(0, height);
  if (written.left !== left) {
    written.left = left;
    el.style.left = `${left}px`;
  }
  if (written.top !== top) {
    written.top = top;
    el.style.top = `${top}px`;
  }
  if (written.width !== shown_width) {
    written.width = shown_width;
    el.style.width = `${shown_width}px`;
  }
  if (written.height !== shown_height) {
    written.height = shown_height;
    el.style.height = `${shown_height}px`;
  }
  if (written.background !== background) {
    written.background = background;
    el.style.background = background;
  }
  if (written.outlineColor !== border) {
    written.outlineColor = border;
    el.style.outlineColor = border;
  }
  if (written.outlineWidth !== outline.width) {
    written.outlineWidth = outline.width;
    el.style.outlineWidth = outline.width;
  }
  if (written.outlineStyle !== outline.style) {
    written.outlineStyle = outline.style;
    el.style.outlineStyle = outline.style;
  }
}
