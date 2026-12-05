/**
 * The controls dialogs and panels share: a labelled field, a text box, a
 * checkbox, a radio group, and the tabs of Format Cells and Data Validation.
 * They carry the shared control primitives (`primitives.css`) and the
 * dialog's layout classes, so every dialog lines up the same way. They load
 * with the dialogs and panels that use them; the dropdown is `dropdown.ts`.
 */

import { h } from "./dom.js";

/** A label over its control. */
export function dialogField(label: string, control: HTMLElement): HTMLLabelElement {
  return h(
    "label",
    "sheetwrite-dialog-field",
    h("span", "sheetwrite-dialog-label", label),
    control,
  );
}

/** A one-line text box, or a multi-line one. */
export function dialogTextBox(
  value: string,
  maxLength: number,
  multiline = false,
): HTMLInputElement | HTMLTextAreaElement {
  return h(multiline ? "textarea" : "input", {
    className: `sheetwrite-dialog-control ${multiline ? "sheetwrite-textarea" : "sheetwrite-input"}`,
    maxLength,
    value,
  });
}

/** A checkbox whose whole row is its label. */
export function dialogCheckbox(
  label: string | Node,
  checked: boolean,
): { wrapper: HTMLLabelElement; input: HTMLInputElement } {
  const input = h("input", { type: "checkbox", className: "sheetwrite-check", checked });
  return { wrapper: h("label", "sheetwrite-dialog-choice sheetwrite-choice", input, label), input };
}

/**
 * A group of radio buttons under `legend`; `value()` is the checked one's
 * value. Without a legend, the caller names the group (`aria-labelledby`).
 */
export function dialogRadios(
  name: string,
  legend: string | null,
  options: readonly (readonly [string, string | Node])[],
  value: string,
): { group: HTMLFieldSetElement; inputs: HTMLInputElement[]; value: () => string } {
  const group = h("fieldset", "sheetwrite-dialog-choices");
  if (legend !== null)
    group.append(h("legend", "sheetwrite-dialog-heading sheetwrite-heading", legend));
  const inputs = options.map(([option_value, label]) => {
    const input = h("input", {
      type: "radio",
      className: "sheetwrite-radio",
      name,
      value: option_value,
      checked: option_value === value,
    });
    group.append(h("label", "sheetwrite-dialog-choice sheetwrite-choice", input, label));
    return input;
  });
  return {
    group,
    inputs,
    value: () => inputs.find((input) => input.checked)?.value ?? value,
  };
}

/** What {@link dialogListbox} returns. */
export interface DialogListbox {
  /** The labelled field holding the list. */
  readonly element: HTMLElement;
  /** The list itself, which takes focus. */
  readonly list: HTMLElement;
  /** The selected option's value. */
  value(): string;
}

/**
 * A visible list of options with a label above it, as Excel's Category and
 * Type lists: one option selected at a time, chosen by a press, the arrow
 * keys, Home, End or a letter. The list keeps focus and points at its
 * selection with `aria-activedescendant`. An option shows its text, or a
 * node such as a line sample beside its name. `onChange` runs after each
 * change of selection.
 */
export function dialogListbox(
  id: string,
  label: string,
  options: readonly (readonly [string, string | Node])[],
  value: string,
  onChange: (value: string) => void,
): DialogListbox {
  const title = h("span", { id: `${id}-label`, className: "sheetwrite-dialog-label" }, label);
  const rows = options.map(([option_value, text], index) =>
    h(
      "div",
      {
        id: `${id}-option-${index}`,
        className: "sheetwrite-row",
        role: "option",
        "data-value": option_value,
      },
      text,
    ),
  );
  const list = h(
    "div",
    {
      className: "sheetwrite-dialog-listbox sheetwrite-menu",
      role: "listbox",
      "aria-labelledby": title.id,
      tabIndex: 0,
    },
    ...rows,
  );
  const element = h("div", "sheetwrite-dialog-field", title, list);

  let selected = Math.max(
    0,
    rows.findIndex((row) => row.dataset.value === value),
  );
  const select = (index: number, notify: boolean): void => {
    const row = rows[index];
    if (row === undefined) return;
    selected = index;
    for (const [at, candidate] of rows.entries()) {
      candidate.setAttribute("aria-selected", String(at === index));
    }
    list.setAttribute("aria-activedescendant", row.id);
    row.scrollIntoView?.({ block: "nearest" });
    if (notify) onChange(row.dataset.value ?? "");
  };
  select(selected, false);

  list.addEventListener("click", (event) => {
    const row = event.target instanceof Element ? event.target.closest("[role=option]") : null;
    const index = rows.findIndex((candidate) => candidate === row);
    if (index >= 0 && index !== selected) select(index, true);
  });
  list.addEventListener("keydown", (event) => {
    const last = rows.length - 1;
    let next: number | null = null;
    if (event.key === "ArrowDown") next = Math.min(last, selected + 1);
    else if (event.key === "ArrowUp") next = Math.max(0, selected - 1);
    else if (event.key === "Home") next = 0;
    else if (event.key === "End") next = last;
    else if (event.key.length === 1 && !event.ctrlKey && !event.metaKey && !event.altKey) {
      // A letter selects the next option that starts with it, wrapping, as a native list does.
      const letter = event.key.toLowerCase();
      for (let step = 1; step <= rows.length; step++) {
        const index = (selected + step) % rows.length;
        if (rows[index]?.textContent?.toLowerCase().startsWith(letter)) {
          next = index;
          break;
        }
      }
    }
    if (next === null) return;
    event.preventDefault();
    if (next !== selected) select(next, true);
  });

  return { element, list, value: () => rows[selected]?.dataset.value ?? value };
}

/** What {@link dialogTabs} returns. */
export interface DialogTabs {
  /** The tab list, to place above the panels. */
  readonly list: HTMLElement;
  /** One panel per tab, in order. */
  readonly panels: readonly HTMLElement[];
  /** Add a tab and return its panel. */
  add(label: string): HTMLElement;
  /** Show the panel of tab `index`, and focus its tab with `focus`. */
  show(index: number, focus?: boolean): void;
  /** The tab buttons, in order. */
  readonly tabs: readonly HTMLButtonElement[];
}

/**
 * Tabs over panels, by the ARIA tabs pattern: Left and Right arrows move
 * between the tabs (wrapping), Home and End go to the first and last, and Tab
 * enters the shown panel. `id` prefixes the elements' IDs.
 */
export function dialogTabs(id: string, label: string): DialogTabs {
  // A dialog's tabs span its content: equal columns, edges on the fields' edges.
  const list = h("div", {
    className: "sheetwrite-dialog-tabs sheetwrite-segmented",
    "data-width": "full",
    role: "tablist",
    "aria-label": label,
  });
  const tabs: HTMLButtonElement[] = [];
  const panels: HTMLElement[] = [];

  const show = (index: number, focus = false): void => {
    for (const [at, tab] of tabs.entries()) {
      const selected = at === index;
      tab.setAttribute("aria-selected", String(selected));
      tab.tabIndex = selected ? 0 : -1;
      const panel = panels[at];
      if (panel) panel.hidden = !selected;
    }
    if (focus) tabs[index]?.focus();
  };

  const add = (text: string): HTMLElement => {
    const index = tabs.length;
    const tab = h(
      "button",
      {
        type: "button",
        id: `${id}-tab-${index}`,
        className: "sheetwrite-dialog-tab sheetwrite-segment",
        role: "tab",
        "aria-controls": `${id}-panel-${index}`,
      },
      text,
    );
    const panel = h("div", {
      id: `${id}-panel-${index}`,
      className: "sheetwrite-dialog-section",
      role: "tabpanel",
      "aria-labelledby": tab.id,
    });
    tab.addEventListener("click", () => show(index));
    tabs.push(tab);
    panels.push(panel);
    list.append(tab);
    return panel;
  };

  list.addEventListener("keydown", (event) => {
    const current = tabs.findIndex((tab) => tab === event.target);
    if (current < 0) return;
    const last = tabs.length - 1;
    const moves: Readonly<Record<string, number>> = {
      ArrowRight: current === last ? 0 : current + 1,
      ArrowLeft: current === 0 ? last : current - 1,
      Home: 0,
      End: last,
    };
    const next = moves[event.key];
    if (next === undefined) return;
    event.preventDefault();
    show(next, true);
  });

  return { list, panels, tabs, add, show };
}
