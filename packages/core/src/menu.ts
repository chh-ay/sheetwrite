// The menu and listbox primitive: a row of a menu or list, and the keys that
// move through one. Where a popup sits, and when it drills down or fills a
// phone's screen, is menu-surface.ts. This module loads with the menus and
// lists that use it, never with the grid's first chunk.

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

/** How {@link listStep} moves. */
export interface ListMoves {
  /** Past either end to the other, as a menu does; else it stops there, as a list does. */
  readonly wrap: boolean;
  /**
   * The arrows that move: Down and Up for a list or menu (the default), Right
   * and Left for a row of tabs or buttons, or both for a surface of either.
   */
  readonly orientation?: "vertical" | "horizontal" | "both";
  /** How far Page Down and Page Up move; without it they move nothing. */
  readonly page?: number;
  /**
   * Whether an item can take the move. A move lands on the nearest such
   * item, searching on in the arrow's direction, or back toward the current
   * item for Home, End and a page; it stays put when there is none.
   */
  readonly enabled?: (index: number) => boolean;
}

/**
 * The item a key moves to among `count` items from `current` (-1 when none
 * is current): an arrow of the orientation moves by one, Page Down and Page
 * Up by a page, Home and End to the ends. From no item, a move forward
 * starts at the first and a move back at the last. Null when the key moves
 * nothing.
 */
export function listStep(
  key: string,
  current: number,
  count: number,
  moves: ListMoves,
): number | null {
  if (count === 0) return null;
  const vertical = moves.orientation !== "horizontal";
  const horizontal = moves.orientation === "horizontal" || moves.orientation === "both";
  const forward = (vertical && key === "ArrowDown") || (horizontal && key === "ArrowRight");
  const back = (vertical && key === "ArrowUp") || (horizontal && key === "ArrowLeft");
  const page =
    moves.page !== undefined && (key === "PageDown" || key === "PageUp") ? moves.page : 0;
  let target: number;
  if (key === "Home") target = 0;
  else if (key === "End") target = count - 1;
  else if (!forward && !back && page === 0) return null;
  else if (current < 0) target = forward || key === "PageDown" ? 0 : count - 1;
  else {
    const next = current + (forward ? 1 : back ? -1 : key === "PageDown" ? page : -page);
    target = moves.wrap ? (next + count) % count : Math.max(0, Math.min(count - 1, next));
  }
  const enabled = moves.enabled;
  if (enabled === undefined) return target;
  const toward = forward || key === "Home" || key === "PageUp" ? 1 : -1;
  for (let at = target; at >= 0 && at < count; at += toward) if (enabled(at)) return at;
  return current;
}
