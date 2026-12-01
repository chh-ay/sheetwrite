// Sheetwrite's one dropdown, in every dialog, panel and menu: a select-only
// combobox (WAI-ARIA APG). The trigger is the field itself and keeps focus;
// its listbox is fixed over the nearest dialog, menu or grid host, so a
// scrolling panel cannot clip it, and it closes when its trigger scrolls
// away, as Excel's drop-down lists do.

import { fitPopup, type PopupPlacement, popupPosition, showInSurface } from "./menu-surface.js";

/** The list opens under its field, as a native select's does. */
const PLACEMENT: PopupPlacement = { side: "below", gap: 2 };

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

  const label = document.createElement("span");
  label.className = "sheetwrite-label";
  const chevron = document.createElement("span");
  chevron.className = "sheetwrite-chevron";
  chevron.setAttribute("aria-hidden", "true");
  const list = document.createElement("div");
  list.id = list_id;
  list.className = "sheetwrite-dropdown sheetwrite-menu sheetwrite-scope";
  list.setAttribute("role", "listbox");

  let rows: HTMLElement[] = [];
  let chosen = "";
  let active = -1;
  let typed = "";
  let typed_at = Number.NEGATIVE_INFINITY;
  let listening: AbortController | null = null;
  let anchor = { left: 0, top: 0 };

  const show = (next: string): void => {
    const index = rows.findIndex((row) => row.dataset.value === next);
    chosen = index === -1 ? "" : next;
    label.textContent = rows[index]?.textContent ?? "";
    for (const [row_index, row] of rows.entries()) {
      row.setAttribute("aria-selected", String(row_index === index));
    }
  };

  const option_row = ([option_value, text, disabled]: DropdownOption): HTMLElement => {
    const row = document.createElement("div");
    row.id = `${list_id}-${rows.length}`;
    row.className = "sheetwrite-row";
    row.setAttribute("role", "option");
    row.dataset.value = option_value;
    row.textContent = text;
    if (disabled === true) row.setAttribute("aria-disabled", "true");
    rows.push(row);
    return row;
  };

  const set_options = (next: readonly DropdownEntry[], next_value?: string): void => {
    rows = [];
    list.replaceChildren(
      ...next.map((entry) => {
        if (!("group" in entry)) return option_row(entry);
        const group = document.createElement("div");
        group.setAttribute("role", "group");
        const heading = document.createElement("div");
        heading.id = `${list_id}-group-${rows.length}`;
        heading.className = "sheetwrite-heading";
        heading.textContent = entry.group;
        group.setAttribute("aria-labelledby", heading.id);
        group.append(heading, ...entry.options.map(option_row));
        return group;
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
    list.remove();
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

  /**
   * Fixed under the trigger, flipped above or narrowed to stay on screen, as
   * `RibbonPopup.place` does: a transformed or contained host moves "fixed"
   * (0, 0), so measure where it lands and subtract it.
   */
  const place = (): void => {
    const rect = trigger.getBoundingClientRect();
    anchor = { left: rect.left, top: rect.top };
    list.style.minWidth = `${rect.width}px`;
    list.style.left = "0px";
    list.style.top = "0px";
    const origin = fitPopup(list, rect, PLACEMENT);
    const { left, top } = popupPosition(rect, origin, PLACEMENT);
    list.style.left = `${left - origin.left}px`;
    list.style.top = `${top - origin.top}px`;
  };

  const trigger_moved = (): boolean => {
    const rect = trigger.getBoundingClientRect();
    return Math.abs(rect.left - anchor.left) >= 0.5 || Math.abs(rect.top - anchor.top) >= 0.5;
  };

  const open = (start: number): void => {
    if (is_open() || trigger.disabled) return;
    const host = trigger.closest(LIST_HOST) ?? document.body;
    list.dataset.size = trigger.dataset.size ?? "";
    host.appendChild(list);
    trigger.setAttribute("aria-expanded", "true");
    place();
    set_active(start);

    listening = new AbortController();
    const signal = listening.signal;
    document.addEventListener(
      "pointerdown",
      (event) => {
        const target = event.target;
        if (target instanceof Node && (trigger.contains(target) || list.contains(target))) return;
        close();
      },
      { capture: true, signal },
    );
    // A scroll inside the list keeps it; one that carries the trigger away closes it.
    document.addEventListener(
      "scroll",
      (event) => {
        if (event.target !== list && trigger_moved()) close();
      },
      { capture: true, signal },
    );
    window.addEventListener("resize", close, { signal });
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
    const last = enabled_from(rows.length - 1, -1, -1);
    const first = enabled_from(0, 1, -1);
    if (!is_open()) {
      if (letter && key !== " ") open(typeahead(key.toLocaleLowerCase()));
      else if (key === "Home") open(first);
      else if (key === "End") open(last);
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
      const moves: Record<string, () => number> = {
        ArrowDown: () => enabled_from(active + 1, 1, active),
        ArrowUp: () => enabled_from(active - 1, -1, active),
        PageDown: () => enabled_from(Math.min(rows.length - 1, active + PAGE_STEP), -1, last),
        PageUp: () => enabled_from(Math.max(0, active - PAGE_STEP), 1, first),
        Home: () => first,
        End: () => last,
      };
      const move = moves[key];
      if (move === undefined) return;
      set_active(move());
    }
    // Handled here, so a dialog, panel or menu around the field does not act on it too.
    event.preventDefault();
    event.stopPropagation();
  };

  const trigger = Object.assign(document.createElement("button"), {
    setOptions: set_options,
  });
  trigger.type = "button";
  trigger.className = "sheetwrite-select";
  trigger.setAttribute("role", "combobox");
  trigger.setAttribute("aria-haspopup", "listbox");
  trigger.setAttribute("aria-expanded", "false");
  trigger.setAttribute("aria-controls", list_id);
  trigger.append(label, chevron);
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
  list.addEventListener("pointerdown", (event) => event.preventDefault());
  list.addEventListener("click", (event) => {
    const row = event.target instanceof Element ? event.target.closest("[role=option]") : null;
    if (row instanceof HTMLElement) choose(rows.indexOf(row));
  });

  set_options(entries, value);
  return trigger;
}
