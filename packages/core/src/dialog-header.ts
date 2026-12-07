/**
 * The header of a full dialog: its title and a close button (grid.css's
 * `.sheetwrite-dialog-header`). Modal dialogs use it, and so does the filter
 * dropdown when it fills a phone's screen.
 */

import { h } from "./dom.js";
import { iconNode } from "./icons/resolve.js";
import type { IconOverrides } from "./types/grid.js";

/** A header for `title`; the title element gets `titleId`, for `aria-labelledby`. */
export function dialogHeader(
  title: string,
  titleId: string,
  icons: IconOverrides | undefined,
): { readonly header: HTMLElement; readonly close: HTMLButtonElement } {
  const close = h(
    "button",
    {
      type: "button",
      className: "sheetwrite-dialog-close sheetwrite-icon-button",
      "data-variant": "ghost",
      title: "Close",
      "aria-label": `Close ${title}`,
    },
    h(
      "span",
      { className: "sheetwrite-icon-slot", "aria-hidden": "true" },
      iconNode("close", icons),
    ),
  );
  const header = h(
    "div",
    "sheetwrite-dialog-header",
    h("h2", { id: titleId, className: "sheetwrite-dialog-title" }, title),
    close,
  );
  return { header, close };
}
