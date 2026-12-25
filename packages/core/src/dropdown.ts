// Sheetwrite's one dropdown, in every dialog, panel and menu: a select-only
// combobox (WAI-ARIA APG). The trigger is the field itself and keeps focus;
// its listbox is fixed over the nearest dialog, menu or grid host, so a
// scrolling panel cannot clip it, and it closes when its trigger scrolls
// away, as Excel's drop-down lists do.

import { h } from "./dom.js";
import { floatUnder } from "./float-under.js";
import { listStep } from "./list-step.js";
import { showInSurface } from "./menu-surface.js";
import { leave } from "./motion.js";

/** Where the list mounts: the nearest surface that owns focus and dismissal, else the grid. */
const LIST_HOST = "dialog, .sheetwrite-menu, .sheetwrite-popover, .sheetwrite-shell, .sheetwrite";

/** How long typed letters keep adding to one typeahead search. */
const TYPEAHEAD_MS = 500;

/** Options PageUp and PageDown move past. */
const PAGE_STEP = 10;

/** `[value, label]`, and `true` third for an option that cannot be chosen. */
export type DropdownOption = readonly [value: string, label: string, disabled?: boolean];

/** Options under a heading, as an `<optgroup>`. */
interface DropdownGroup {
  readonly group: string;
  readonly options: readonly DropdownOption[];
}

export type DropdownEntry = DropdownOption | DropdownGroup;

/**
 * The trigger button. `value` reads and sets the chosen option as a select's
 * does (a value no option has reads as ""), and a choice the user makes
 * fires bubbling `input` and `change` events.
 */
export interface Dropdown extends HTMLButtonElement {
  /** Replace the options; `value` defaults to the current one, else the first option. */
  setOptions(entries: readonly DropdownEntry[], value?: string): void;
}

let dropdown_serial = 0;

/** A dropdown of `entries` showing `value`. */
export function dropdown(entries: readonly DropdownEntry[], value: string): Dropdown {
  dropdown_serial += 1;
  const list_id = `sheetwrite-dropdown-${dropdown_serial}`;

  const label = h("span", "sheetwrite-label");
  const list = h("div", {
    id: list_id,
    class: "sheetwrite-dropdown sheetwrite-menu sheetwrite-scope",
    role: "listbox",
    "data-motion": "grow",
  });

  let rows: HTMLElement[] = [];
  let chosen = "";
  let active = -1;
  let typed = "";
  let typed_at = Number.NEGATIVE_INFINITY;
  let listening: AbortController | null = null;

  const show = (next: string): void => {
    const index = rows.findIndex((row) => row.dataset.value === next);
    chosen = index === -1 ? "" : next;
    label.textContent = rows[index]?.textContent ?? "";
    for (const [row_index, row] of rows.entries()) {
      row.setAttribute("aria-selected", String(row_index === index));
    }
  };

  const option_row = ([option_value, text, disabled]: DropdownOption): HTMLElement => {
    const row = h(
      "div",
      {
        id: `${list_id}-${rows.length}`,
        class: "sheetwrite-row",
        role: "option",
        "data-value": option_value,
        "aria-disabled": disabled === true ? "true" : null,
      },
      text,
    );
    rows.push(row);
    return row;
  };

  const set_options = (next: readonly DropdownEntry[], next_value?: string): void => {
    rows = [];
    list.replaceChildren(
      ...next.map((entry) => {
        if (!("group" in entry)) return option_row(entry);
        const heading = h(
          "div",
          { id: `${list_id}-group-${rows.length}`, class: "sheetwrite-heading" },
          entry.group,
        );
        return h(
          "div",
          { role: "group", "aria-labelledby": heading.id },
          heading,
          ...entry.options.map(option_row),
        );
      }),
    );
    const keeps = rows.some((row) => row.dataset.value === chosen);
    show(next_value ?? (keeps ? chosen : (rows[0]?.dataset.value ?? "")));
  };

  const is_enabled = (index: number): boolean =>
    rows[index] !== undefined && rows[index].getAttribute("aria-disabled") !== "true";

  /** The enabled option nearest `index` going in `step`'s direction, else `fallback`. */
  const enabled_from = (index: number, step: 1 | -1, fallback: number): number => {
    for (let at = index; at >= 0 && at < rows.length; at += step) if (is_enabled(at)) return at;
    return fallback;
  };

  const set_active = (index: number): void => {
    rows[active]?.removeAttribute("data-active");
    active = index;
    const row = rows[index];
    if (row === undefined) {
      trigger.removeAttribute("aria-activedescendant");
      return;
    }
    row.dataset.active = "";
    trigger.setAttribute("aria-activedescendant", row.id);
    showInSurface(list, row);
  };

  const is_open = (): boolean => listening !== null;

  const close = (): void => {
    listening?.abort();
    listening = null;
    set_active(-1);
    typed_at = Number.NEGATIVE_INFINITY;
    leave(list, () => list.remove());
    trigger.setAttribute("aria-expanded", "false");
  };

  const choose = (index: number): void => {
    const next = rows[index]?.dataset.value;
    close();
    if (next === undefined || next === chosen || !is_enabled(index)) return;
    show(next);
    trigger.dispatchEvent(new Event("input", { bubbles: true }));
    trigger.dispatchEvent(new Event("change", { bubbles: true }));
  };

  const open = (start: number): void => {
    if (is_open() || trigger.disabled) return;
    const host = trigger.closest<HTMLElement>(LIST_HOST) ?? document.body;
    list.dataset.density = trigger.dataset.density ?? "";
    trigger.setAttribute("aria-expanded", "true");
    // Safari focuses no button on a click, and the list's keys are the trigger's.
    trigger.focus({ preventScroll: true });
    listening = floatUnder(trigger, list, host, close);
    set_active(start);
  };

  const selected_index = (): number =>
    enabled_from(
      Math.max(
        0,
        rows.findIndex((row) => row.dataset.value === chosen),
      ),
      1,
      -1,
    );

  /**
   * Typeahead: letters typed within `TYPEAHEAD_MS` search option labels by
   * prefix; one letter repeated steps through the options it starts.
   */
  const typeahead = (key: string): number => {
    const now = performance.now();
    typed = now - typed_at > TYPEAHEAD_MS ? key : typed + key;
    typed_at = now;
    const repeated = [...typed].every((letter) => letter === typed[0]);
    const search = repeated ? key : typed;
    const from = active === -1 ? selected_index() : active;
    const start = repeated ? from + 1 : from;
    for (let offset = 0; offset < rows.length; offset += 1) {
      const index = (Math.max(0, start) + offset) % rows.length;
      const text = rows[index]?.textContent?.toLocaleLowerCase() ?? "";
      if (is_enabled(index) && text.startsWith(search)) return index;
    }
    return active;
  };

  const on_keydown = (event: KeyboardEvent): void => {
    const key = event.key;
    const letter = key.length === 1 && !event.ctrlKey && !event.metaKey && !event.altKey;
    const moves = { wrap: false, page: PAGE_STEP, enabled: is_enabled };
    if (!is_open()) {
      if (letter && key !== " ") open(typeahead(key.toLocaleLowerCase()));
      else if (key === "Home" || key === "End") open(listStep(key, -1, rows.length, moves) ?? -1);
      else if (["ArrowDown", "ArrowUp", "Enter", " ", "F4"].includes(key)) open(selected_index());
      else return;
    } else if (key === "Escape") close();
    else if (key === "Tab") {
      choose(active);
      return;
    } else if (
      key === "Enter" ||
      (key === " " && performance.now() - typed_at > TYPEAHEAD_MS) ||
      (key === "ArrowUp" && event.altKey)
    ) {
      choose(active);
    } else if (letter) set_active(typeahead(key.toLocaleLowerCase()));
    else {
      const next = listStep(key, active, rows.length, moves);
      if (next === null) return;
      set_active(next);
    }
    // Handled here, so a dialog, panel or menu around the field does not act on it too.
    event.preventDefault();
    event.stopPropagation();
  };

  const trigger = Object.assign(
    h(
      "button",
      {
        type: "button",
        class: "sheetwrite-select",
        role: "combobox",
        "aria-haspopup": "listbox",
        "aria-expanded": "false",
        "aria-controls": list_id,
      },
      label,
      h("span", { class: "sheetwrite-chevron", "aria-hidden": "true" }),
    ),
    { setOptions: set_options },
  );
  Object.defineProperty(trigger, "value", {
    get: () => chosen,
    set: (next: string) => {
      show(String(next));
    },
  });

  trigger.addEventListener("keydown", on_keydown);
  trigger.addEventListener("click", () => (is_open() ? close() : open(selected_index())));
  trigger.addEventListener("blur", close);
  // A press in the list keeps focus on the trigger, which owns the keyboard.
  // The default kept is mousedown's: WebKit drops a tap's click when its
  // pointerdown is prevented.
  list.addEventListener("mousedown", (event) => event.preventDefault());
  list.addEventListener("click", (event) => {
    const row = event.target instanceof Element ? event.target.closest("[role=option]") : null;
    if (row instanceof HTMLElement) choose(rows.indexOf(row));
  });

  set_options(entries, value);
  return trigger;
}
