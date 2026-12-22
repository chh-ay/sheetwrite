/** Where a sheet tab strip's tabs can show, measured from its rendered parts. */

const padding = (style: CSSStyleDeclaration): { left: number; right: number } => ({
  left: Number.parseFloat(style.paddingLeft) || 0,
  right: Number.parseFloat(style.paddingRight) || 0,
});

/**
 * The part of the strip where a tab is in view, in viewport px: between the
 * leading scroll arrow and the trailing arrow and + button, which stay at
 * the strip's edges, inside its padding, when the tabs overflow. The end's
 * place is where it sticks, not where it stands: beside tabs that fit it
 * stands right after them, which would size a shortened tab by itself.
 */
export function tabViewEdges(host: HTMLElement): { left: number; right: number } {
  const strip = host.getBoundingClientRect();
  const inset = padding(getComputedStyle(host));
  const inner_left = strip.left + inset.left;
  const previous = host.querySelector<HTMLElement>(".sheetwrite-tab-scroll-previous");
  const end = host.querySelector<HTMLElement>(".sheetwrite-tab-end");
  const left = previous && !previous.hidden ? previous.getBoundingClientRect().right : inner_left;
  return {
    left: Math.max(inner_left, left),
    right: strip.right - inset.right - (end?.offsetWidth ?? 0),
  };
}

/** Scrolls the strip, only horizontally, until `tab` is in view between its arrows. */
export function revealTab(host: HTMLElement, tab: HTMLElement): void {
  // The workbook may sit below the page fold, so the page never scrolls.
  if (tab.closest(".sheetwrite-tab-end") !== null) return;
  const { left, right } = tabViewEdges(host);
  const box = tab.getBoundingClientRect();
  if (box.left < left) host.scrollLeft += box.left - left;
  else if (box.right > right) host.scrollLeft += box.right - right;
}

/**
 * Whether the tabs overflow the strip with the active tab's whole name and
 * without the scroll arrows. Both the arrows and the shortened name are
 * layout the overflow itself makes, so measured as they stand they would
 * keep themselves once the room came back.
 */
export function tabsOverflow(
  host: HTMLElement,
  tabstrip: HTMLElement,
  next: HTMLElement,
  active_tab: HTMLElement | undefined,
): boolean {
  const end = next.parentElement;
  if (!end) return false;
  const label = active_tab?.firstElementChild;
  const shortened_by = label ? label.scrollWidth - label.clientWidth : 0;
  const style = getComputedStyle(host);
  const inset = padding(style);
  const end_gap = Number.parseFloat(getComputedStyle(end).columnGap) || 0;
  const end_width = next.hidden ? end.offsetWidth : end.offsetWidth - next.offsetWidth - end_gap;
  const needed =
    inset.left +
    tabstrip.offsetWidth +
    shortened_by +
    (Number.parseFloat(style.columnGap) || 0) +
    end_width +
    inset.right;
  return needed > host.clientWidth + 1;
}
