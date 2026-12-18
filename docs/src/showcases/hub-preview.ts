/*
 * The showcase hub's preview (routes/showcases.index.tsx renders it as static
 * markup): the selected row's sheet, beside the list. Pressing a row selects
 * it, as do the arrow keys in the list; pressing the selected row again, the
 * sheet or the button opens the showcase. Where the preview does not show (a
 * narrow screen), a row is a plain link and this does nothing.
 *
 * A selected row's sheet shows at once as its picture (hub-stills.ts, one
 * per theme, of which the stylesheet shows the site's), and
 * the live sheet takes the picture's place once it has drawn: the showcase's
 * own page in a frame, in its embedded form (ShowcasePage.tsx: the sheet
 * alone, zoomed to show whole). The frame is a view, not a second place to
 * work: it takes no pointer and no focus, so the list keeps the keyboard and
 * the page keeps its scroll. A framework workbench is a page of its own with
 * no embedded form, so its row keeps its picture. No frame is loaded during
 * the page's load, or for a visitor who is saving data.
 */
import { afterLoadWhenIdle, sparesData } from "@docs/lib/deferred-start.js";
import { observeSiteTheme } from "@docs/lib/site-theme.js";

import { hubStillUrl } from "./hub-stills.js";
import { SHEET_FRAMED_MESSAGE } from "./lib/first-view.js";

const ROW_SELECTOR = "a.sw-hub-row";
const EMBED_PARAMETER = "embed";

/** A framed page that never says its sheet is framed (a showcase without a sheet) shows this long after it loads. */
const UNFRAMED_REVEAL_MS = 1500;

/** A showcase's address in its embedded form. */
function embedded_address(href: string): string {
  const url = new URL(href, location.href);
  url.searchParams.set(EMBED_PARAMETER, "1");
  return url.href;
}

function required<T extends Element>(root: Element, selector: string): T {
  const found = root.querySelector<T>(selector);
  if (found === null) throw new Error(`The showcase hub's preview has no ${selector}`);
  return found;
}

export function installHubPreview(pane: HTMLElement): void {
  const list = document.querySelector<HTMLElement>(".sw-hub__list");
  if (list === null) return;
  const title = required<HTMLElement>(pane, "[data-preview-title]");
  const summary = required<HTMLElement>(pane, "[data-preview-summary]");
  const open = required<HTMLAnchorElement>(pane, "[data-preview-open]");
  const frame_host = required<HTMLAnchorElement>(pane, "[data-preview-frame]");
  const stills = Array.from(pane.querySelectorAll<HTMLImageElement>("[data-preview-still]"));
  const rows = Array.from(list.querySelectorAll<HTMLAnchorElement>(ROW_SELECTOR));

  let selected = list.querySelector<HTMLAnchorElement>(`${ROW_SELECTOR}[aria-current]`);
  /** The frame that shows, and the one drawing under it on its way in. */
  let shown: HTMLIFrameElement | undefined;
  let arriving: HTMLIFrameElement | undefined;
  let reveal_timer = 0;
  /** False until the page has loaded and the browser is idle, and for a data-saving visitor. */
  let may_load = false;

  const shows = () => pane.getClientRects().length > 0;

  /** Points each theme's picture at the selected row's. */
  const show_still = (row: HTMLAnchorElement) => {
    for (const still of stills) {
      still.alt = row.dataset.stillAlt ?? "";
      still.src = hubStillUrl(
        row.dataset.still ?? "",
        still.dataset.previewStill === "light" ? "light" : "dark",
      );
    }
  };

  const reveal = (frame: HTMLIFrameElement) => {
    if (frame !== arriving) return;
    window.clearTimeout(reveal_timer);
    shown?.remove();
    shown = frame;
    arriving = undefined;
    frame.removeAttribute("data-arriving");
    pane.dataset.state = "live";
  };

  /** Runs the selected row's showcase in a frame under what shows, where the pane shows and the row has one. */
  const run_selected = () => {
    if (selected === null || !may_load || !shows()) return;
    arriving?.remove();
    arriving = undefined;
    window.clearTimeout(reveal_timer);
    if (!selected.hasAttribute("data-preview")) {
      shown?.remove();
      shown = undefined;
      pane.dataset.state = "still";
      return;
    }
    const address = embedded_address(selected.href);
    if (shown?.src === address) {
      pane.dataset.state = "live";
      return;
    }

    pane.dataset.state = "loading";
    const frame = document.createElement("iframe");
    frame.inert = true;
    frame.tabIndex = -1;
    frame.title = `${selected.querySelector(".sw-hub-row__name")?.textContent ?? ""}, running live`;
    frame.setAttribute("data-arriving", "");
    frame.addEventListener("load", () => {
      reveal_timer = window.setTimeout(() => reveal(frame), UNFRAMED_REVEAL_MS);
    });
    frame.src = address;
    arriving = frame;
    frame_host.prepend(frame);
  };

  // The framed page says when its sheet is framed; the frame shows from then.
  window.addEventListener("message", (event) => {
    if (event.origin !== location.origin || event.data !== SHEET_FRAMED_MESSAGE) return;
    if (arriving !== undefined && event.source === arriving.contentWindow) reveal(arriving);
  });

  const select = (row: HTMLAnchorElement) => {
    if (row === selected) return;
    selected?.removeAttribute("aria-current");
    row.setAttribute("aria-current", "true");
    selected = row;
    const href = row.getAttribute("href") ?? row.href;
    title.textContent = row.querySelector(".sw-hub-row__name")?.textContent ?? "";
    summary.textContent = row.dataset.summary ?? "";
    open.setAttribute("href", href);
    frame_host.setAttribute("href", href);
    // The picture shows at once; a frame of the row before is no longer its sheet.
    shown?.remove();
    shown = undefined;
    show_still(row);
    run_selected();
  };

  const row_of = (target: EventTarget | null): HTMLAnchorElement | null =>
    target instanceof Element ? target.closest<HTMLAnchorElement>(ROW_SELECTOR) : null;

  list.addEventListener("click", (event) => {
    const row = row_of(event.target);
    // The selected row opens its showcase, as does a press meant for a new tab or window.
    const opens =
      row === selected || event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey;
    if (row === null || !shows() || opens) return;
    event.preventDefault();
    select(row);
  });

  list.addEventListener("keydown", (event) => {
    const row = row_of(event.target);
    if (row === null || !shows()) return;
    const from = rows.indexOf(row);
    const to = { ArrowDown: from + 1, ArrowUp: from - 1, Home: 0, End: rows.length - 1 }[event.key];
    const next = to === undefined ? undefined : rows[to];
    if (next === undefined) return;
    event.preventDefault();
    next.focus();
    select(next);
  });

  // The frame's page read the theme when it loaded; a later change is passed on.
  observeSiteTheme(() => {
    const theme = document.documentElement.dataset.theme;
    for (const frame of [shown, arriving]) {
      const framed = frame?.contentDocument?.documentElement;
      if (framed !== undefined && theme !== undefined) framed.dataset.theme = theme;
    }
  });

  if (sparesData()) return;
  afterLoadWhenIdle(() => {
    may_load = true;
    run_selected();
  });
}
