/*
 * The showcase hub's preview (routes/showcases.index.tsx renders it as static
 * markup): the selected row's showcase, running beside the list. A row is
 * selected by pointing at it or focusing it; following it opens its page.
 *
 * The preview is the showcase's own page in a frame, in its embedded form
 * (ShowcasePage.tsx: the demo alone). It is a view, not a second place to
 * work: the frame takes no pointer and no focus, so the list keeps the
 * keyboard and the page keeps its scroll. A framework workbench is a page of
 * its own with no embedded form, so its row shows a picture of it instead,
 * in the site's theme (hub-stills.ts). Nothing, frame or picture, is loaded
 * during the page's load, on a screen too narrow to show the preview, or for
 * a visitor who is saving data.
 */
import { afterLoadWhenIdle, sparesData } from "@docs/lib/deferred-start.js";
import { observeSiteTheme } from "@docs/lib/site-theme.js";

import { hubStillUrl } from "./hub-stills.js";

/** A pointer must rest on a row this long to select it, so crossing the list selects nothing. */
const SELECT_DELAY_MS = 150;
const ROW_SELECTOR = "a.sw-hub-row";
const EMBED_PARAMETER = "embed";

type PreviewState = "still" | "loading" | "live";

const STATUS: Readonly<Record<PreviewState, string>> = {
  still: "A picture: the showcase opens as its own page.",
  loading: "Starting the live workbook…",
  live: "Running live in this page. Open the showcase to use it.",
};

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
  const list = document.querySelector<HTMLElement>(".sw-hub__index");
  if (list === null) return;
  const title = required<HTMLElement>(pane, "[data-preview-title]");
  const open = required<HTMLAnchorElement>(pane, "[data-preview-open]");
  const note = required<HTMLElement>(pane, "[data-preview-note]");
  const status = required<HTMLElement>(pane, "[data-preview-status]");
  const frame_host = required<HTMLElement>(pane, ".sw-hub-preview__frame");
  const still = required<HTMLImageElement>(pane, "[data-preview-still]");

  let selected = list.querySelector<HTMLAnchorElement>(`${ROW_SELECTOR}[aria-current]`);
  let frame: HTMLIFrameElement | undefined;
  /** False until the page has loaded and the browser is idle, and for a data-saving visitor. */
  let may_load = false;
  let pending = 0;

  const show = (state: PreviewState) => {
    pane.dataset.state = state;
    status.textContent = STATUS[state];
  };

  // The picture shows once it has loaded, and only while its row is selected.
  still.addEventListener("load", () => {
    still.hidden = selected?.dataset.stillAlt === undefined;
  });

  /** Loads the selected row's picture in the site's current theme; a new row's picture shows once loaded. */
  const show_still = (row: HTMLAnchorElement) => {
    const alt = row.dataset.stillAlt;
    if (alt === undefined) {
      still.hidden = true;
      return;
    }
    const theme = document.documentElement.dataset.theme === "light" ? "light" : "dark";
    const address = new URL(hubStillUrl(row.dataset.owner ?? "", theme), location.href).href;
    if (still.src === address) return;
    // A theme change keeps the shown picture until the other one loads.
    if (still.alt !== alt) still.hidden = true;
    still.alt = alt;
    still.src = address;
  };

  /** Runs the selected row's showcase in the frame, where the pane shows and the row has one. */
  const run_selected = () => {
    if (selected === null || !may_load || pane.getClientRects().length === 0) return;
    if (!selected.hasAttribute("data-preview")) {
      frame?.remove();
      frame = undefined;
      show_still(selected);
      show("still");
      return;
    }
    still.hidden = true;
    const address = embedded_address(selected.href);
    if (frame?.src === address) return;
    show("loading");
    if (frame === undefined) {
      frame = document.createElement("iframe");
      frame.inert = true;
      frame.tabIndex = -1;
      frame.setAttribute("aria-hidden", "true");
      frame.addEventListener("load", () => show("live"));
      frame_host.append(frame);
    }
    frame.title = `${selected.querySelector("strong")?.textContent ?? ""}, running live`;
    frame.src = address;
  };

  const select = (row: HTMLAnchorElement) => {
    if (row === selected) return;
    selected?.removeAttribute("aria-current");
    row.setAttribute("aria-current", "true");
    selected = row;
    title.textContent = row.querySelector("strong")?.textContent ?? "";
    note.textContent = row.dataset.proof ?? "";
    open.setAttribute("href", row.getAttribute("href") ?? row.href);
    run_selected();
  };

  const row_of = (target: EventTarget | null): HTMLAnchorElement | null =>
    target instanceof Element ? target.closest<HTMLAnchorElement>(ROW_SELECTOR) : null;

  list.addEventListener("pointerover", (event) => {
    const row = row_of(event.target);
    if (row === null || event.pointerType !== "mouse") return;
    window.clearTimeout(pending);
    pending = window.setTimeout(() => select(row), SELECT_DELAY_MS);
  });
  list.addEventListener("pointerleave", () => window.clearTimeout(pending));
  list.addEventListener("focusin", (event) => {
    const row = row_of(event.target);
    if (row !== null) select(row);
  });

  // The frame's page read the theme when it loaded; a later change is passed
  // on. A shown picture is swapped for the one in the new theme.
  observeSiteTheme(() => {
    const theme = document.documentElement.dataset.theme;
    const framed = frame?.contentDocument?.documentElement;
    if (framed !== undefined && theme !== undefined) framed.dataset.theme = theme;
    if (selected !== null && still.hasAttribute("src") && may_load) show_still(selected);
  });

  if (sparesData()) {
    status.textContent = "This device asked to save data, so no workbook is loaded here.";
    return;
  }
  afterLoadWhenIdle(() => {
    may_load = true;
    run_selected();
  });
}
