/**
 * The header of a full dialog: its title and a close button (grid.css's
 * `.sheetwrite-dialog-header`). Modal dialogs use it, and so does the filter
 * dropdown when it fills a phone's screen.
 */

import { iconNode } from "./icons/resolve.js";
import type { IconOverrides } from "./types/grid.js";

/** A header for `title`; the title element gets `titleId`, for `aria-labelledby`. */
export function dialogHeader(
  title: string,
  titleId: string,
  icons: IconOverrides | undefined,
): { readonly header: HTMLElement; readonly close: HTMLButtonElement } {
  const header = document.createElement("div");
  header.className = "sheetwrite-dialog-header";
  const heading = document.createElement("h2");
  heading.id = titleId;
  heading.className = "sheetwrite-dialog-title";
  heading.textContent = title;
  const close = document.createElement("button");
  close.type = "button";
  close.className = "sheetwrite-dialog-close sheetwrite-icon-button";
  close.dataset.variant = "ghost";
  close.title = "Close";
  close.setAttribute("aria-label", `Close ${title}`);
  const glyph = document.createElement("span");
  glyph.className = "sheetwrite-icon-slot";
  glyph.setAttribute("aria-hidden", "true");
  glyph.append(iconNode("close", icons));
  close.append(glyph);
  header.append(heading, close);
  return { header, close };
}
