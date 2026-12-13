/**
 * Marks the ends of a sideways scroller that hide its content ("start",
 * "end", or both) in its `data-more`, and the stylesheet fades those ends
 * (`.sheetwrite-scroll-fade`, primitives.css), so an item cut by an edge
 * shows that more follows. A scroller built before it is shown measures once
 * laid out, then on each scroll and resize, until it leaves the document.
 */
export function markScrollEnds(scroller: HTMLElement): void {
  const mark = (): void => {
    const hidden = scroller.scrollWidth - scroller.clientWidth;
    // Right to left, scrollLeft runs from 0 down to minus the hidden width.
    const scrolled = Math.abs(scroller.scrollLeft);
    const ends = [scrolled > 1 && "start", scrolled < hidden - 1 && "end"].filter(Boolean);
    if (ends.length > 0) scroller.dataset.more = ends.join(" ");
    else delete scroller.dataset.more;
  };
  scroller.addEventListener("scroll", mark, { passive: true });
  new ResizeObserver((_, observer) => {
    if (scroller.isConnected) mark();
    else observer.disconnect();
  }).observe(scroller);
}
