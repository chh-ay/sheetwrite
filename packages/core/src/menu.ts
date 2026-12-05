// A row of a menu or list: the row half of the menu and listbox primitive.
// The keys that move through one are list-step.ts; where a popup sits, and
// when it drills down or fills a phone's screen, is menu-surface.ts. This
// module loads with the menus that use it, never with the grid's first chunk.

import { h } from "./dom.js";

/** How long the pointer rests on a submenu row before its list opens, as in Excel. */
export const SUBMENU_HOVER_MS = 120;

/** What one row of a menu or list shows. */
export interface MenuRow {
  readonly label: string;
  /** The row's ARIA role; a menu item when absent. */
  readonly role?: "menuitem" | "menuitemcheckbox" | "option";
  /**
   * The glyph column: a glyph, or null for an empty column that keeps the
   * labels of a menu with glyphs in line. Absent, the row has no column.
   */
  readonly icon?: Node | null;
  /** The row opens a submenu: it ends in the chevron and says so to assistive technology. */
  readonly submenu?: boolean;
  /** The area's class, after the row primitive's. */
  readonly className?: string;
}

/**
 * One row of a menu or list on the row primitive (primitives.css), which
 * gives it the touch target: its role, out of the tab order for the roving
 * focus, its glyph column, its label and, for a submenu, the chevron.
 */
export function menuRow<K extends "button" | "div">(
  tag: K,
  row: MenuRow,
): HTMLElementTagNameMap[K] {
  const element = h(tag, row.className ? `sheetwrite-row ${row.className}` : "sheetwrite-row");
  if (element instanceof HTMLButtonElement) element.type = "button";
  element.setAttribute("role", row.role ?? "menuitem");
  element.tabIndex = -1;
  if (row.icon !== undefined) {
    const slot = h("span", { className: "sheetwrite-icon-slot", "aria-hidden": "true" });
    if (row.icon !== null) slot.append(row.icon);
    element.append(slot);
  }
  element.append(h("span", "sheetwrite-label", row.label));
  if (row.submenu === true) {
    element.setAttribute("aria-haspopup", "menu");
    element.setAttribute("aria-expanded", "false");
    element.append(
      h("span", {
        className: "sheetwrite-chevron",
        "data-direction": "end",
        "aria-hidden": "true",
      }),
    );
  }
  return element;
}
