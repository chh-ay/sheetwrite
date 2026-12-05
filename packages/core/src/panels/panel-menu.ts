// A menu button for panel rows: the keyboard path for what drag and drop
// does. The menu opens below its button inside the panel, so the panel's
// scrolling and clipping apply to it.

import { h } from "../dom.js";
import { listStep } from "../menu-surface.js";

/** One menu entry; a disabled entry stays visible so the menu keeps its shape. */
export interface PanelMenuItem {
  readonly label: string;
  readonly disabled?: boolean;
  readonly run: () => void;
}

let menu_serial = 0;

/**
 * A button that opens a `role="menu"` list of `items()`, read on each open.
 * Arrow keys, Home and End move between entries; Enter or Space runs one;
 * Escape and Tab close the menu and return focus to the button. `focusKey`
 * lets a re-rendered panel put focus back on the new button. `signal` is the
 * panel's: when it aborts, an open menu stops listening on the document.
 */
export function menuButton(
  label: string,
  focusKey: string,
  items: () => readonly PanelMenuItem[],
  signal: AbortSignal,
): HTMLElement {
  menu_serial += 1;
  const menu_id = `sheetwrite-panel-menu-${menu_serial}`;

  const button = h(
    "button",
    {
      type: "button",
      className: "sheetwrite-panel-menu-button sheetwrite-icon-button sheetwrite-button",
      "data-variant": "ghost",
      title: label,
      "aria-label": label,
      "aria-haspopup": "menu",
      "aria-expanded": "false",
      "data-focus-key": focusKey,
    },
    h("span", { className: "sheetwrite-chevron", "aria-hidden": "true" }),
  );
  const wrapper = h("div", "sheetwrite-panel-menu-anchor", button);

  let menu: HTMLElement | null = null;

  const close = (return_focus: boolean): void => {
    if (menu === null) return;
    menu.remove();
    menu = null;
    button.setAttribute("aria-expanded", "false");
    button.removeAttribute("aria-controls");
    document.removeEventListener("pointerdown", on_outside_pointer, true);
    if (return_focus) button.focus();
  };

  const on_outside_pointer = (event: PointerEvent): void => {
    if (event.target instanceof Node && wrapper.contains(event.target)) return;
    close(false);
  };

  const entries = (): HTMLElement[] =>
    menu === null
      ? []
      : [...menu.querySelectorAll<HTMLElement>('[role="menuitem"]:not([aria-disabled="true"])')];

  const on_menu_keydown = (event: KeyboardEvent): void => {
    const list = entries();
    const current = list.findIndex((entry) => entry === document.activeElement);
    const next = listStep(event.key, current, list.length, { wrap: true });
    if (next !== null) {
      event.preventDefault();
      list[next]?.focus();
    } else if (event.key === "Escape" || event.key === "Tab") {
      // Handled here, so the panel's own Escape (close the panel) does not run.
      event.preventDefault();
      close(true);
    }
  };

  const open = (keyboard: boolean): void => {
    menu = h("div", {
      className: "sheetwrite-panel-menu sheetwrite-menu",
      id: menu_id,
      role: "menu",
      "aria-label": label,
    });
    for (const item of items()) {
      const entry = h(
        "button",
        {
          type: "button",
          className: "sheetwrite-panel-menu-item sheetwrite-row",
          role: "menuitem",
          tabIndex: -1,
        },
        item.label,
      );
      if (item.disabled === true) entry.setAttribute("aria-disabled", "true");
      else {
        entry.addEventListener("click", () => {
          close(true);
          item.run();
        });
      }
      menu.appendChild(entry);
    }
    menu.addEventListener("keydown", on_menu_keydown);
    wrapper.appendChild(menu);
    button.setAttribute("aria-expanded", "true");
    button.setAttribute("aria-controls", menu_id);
    document.addEventListener("pointerdown", on_outside_pointer, { capture: true, signal });
    // A pointer user keeps focus on the button; a keyboard user lands on the first entry.
    if (keyboard) entries()[0]?.focus();
  };

  button.addEventListener("click", (event) => {
    if (menu !== null) close(false);
    else open(event.detail === 0);
  });
  button.addEventListener("keydown", (event) => {
    if (event.key !== "ArrowDown" || menu !== null) return;
    event.preventDefault();
    open(true);
  });

  return wrapper;
}
