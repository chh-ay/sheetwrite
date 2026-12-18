/**
 * A row of tabs that scrolls sideways on a phone hides its scroll bar, so an
 * item cut by the edge reads as broken unless the edge says "there is more".
 * The rail is marked with the ends that hide items (`data-more="start end"`)
 * and the stylesheet fades those edges.
 */

/** Sub-pixel layout can leave a fraction of a pixel of overflow at an end. */
const EDGE_TOLERANCE_PX = 1;
/** Room kept past a revealed item, so the edge's fade does not cover it. */
const REVEAL_MARGIN_PX = 40;

function mark_hidden_ends(rail: HTMLElement): void {
  const hidden = [
    rail.scrollLeft > EDGE_TOLERANCE_PX ? "start" : "",
    rail.scrollLeft + rail.clientWidth < rail.scrollWidth - EDGE_TOLERANCE_PX ? "end" : "",
  ].filter(Boolean);
  if (hidden.length === 0) delete rail.dataset.more;
  else rail.dataset.more = hidden.join(" ");
}

/** Keeps `rail`'s hidden ends marked as it scrolls and resizes; returns the function that stops. */
export function watchSidewaysRail(rail: HTMLElement): () => void {
  const mark = (): void => mark_hidden_ends(rail);
  // Marked now, not at the observer's first report a frame later, so a mark
  // the page shipped with is never shown corrected late.
  mark();
  rail.addEventListener("scroll", mark, { passive: true });
  const sizes = new ResizeObserver(mark);
  sizes.observe(rail);
  return () => {
    rail.removeEventListener("scroll", mark);
    sizes.disconnect();
  };
}

/** Scrolls the rail, never the page, until `item` is whole and clear of the faded edge. */
export function revealInRail(rail: HTMLElement, item: HTMLElement): void {
  const rail_box = rail.getBoundingClientRect();
  const item_box = item.getBoundingClientRect();
  if (item_box.left < rail_box.left) {
    rail.scrollLeft -= rail_box.left - item_box.left + REVEAL_MARGIN_PX;
  } else if (item_box.right > rail_box.right) {
    rail.scrollLeft += item_box.right - rail_box.right + REVEAL_MARGIN_PX;
  }
}
