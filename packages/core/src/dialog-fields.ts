/**
 * The controls dialogs and panels share: a labelled field, a select, a text
 * box, a checkbox, a radio group, and the tabs of Format Cells and Data
 * Validation. They carry the shared control primitives (`primitives.css`)
 * and the dialog's layout classes, so every dialog lines up the same way.
 * They load with the dialogs and panels that use them.
 */

/**
 * The select primitive's box around `select`, with its drawn chevron. A
 * select already in its box returns that box, so callers can wrap freely.
 */
export function selectBox(select: HTMLSelectElement): HTMLElement {
  const parent = select.parentElement;
  if (parent?.classList.contains("sheetwrite-select")) return parent;
  const box = document.createElement("span");
  box.className = "sheetwrite-select";
  const chevron = document.createElement("span");
  chevron.className = "sheetwrite-chevron";
  chevron.setAttribute("aria-hidden", "true");
  box.append(select, chevron);
  return box;
}

/** A label over its control; a select goes in its {@link selectBox}. */
export function dialogField(label: string, control: HTMLElement): HTMLLabelElement {
  const wrapper = document.createElement("label");
  wrapper.className = "sheetwrite-dialog-field";
  const text = document.createElement("span");
  text.className = "sheetwrite-dialog-label";
  text.textContent = label;
  wrapper.append(text, control instanceof HTMLSelectElement ? selectBox(control) : control);
  return wrapper;
}

/** A `<select>` with `[value, label]` options; {@link dialogField} boxes it. */
export function dialogSelect(
  options: readonly (readonly [string, string])[],
  value: string,
): HTMLSelectElement {
  const element = document.createElement("select");
  element.className = "sheetwrite-dialog-control";
  for (const [option_value, label] of options) {
    const option = document.createElement("option");
    option.value = option_value;
    option.textContent = label;
    element.append(option);
  }
  element.value = value;
  return element;
}

/** A one-line text box, or a multi-line one. */
export function dialogTextBox(
  value: string,
  maxLength: number,
  multiline = false,
): HTMLInputElement | HTMLTextAreaElement {
  const element = document.createElement(multiline ? "textarea" : "input");
  element.className = `sheetwrite-dialog-control ${multiline ? "sheetwrite-textarea" : "sheetwrite-input"}`;
  element.maxLength = maxLength;
  element.value = value;
  return element;
}

/** A checkbox whose whole row is its label. */
export function dialogCheckbox(
  label: string | Node,
  checked: boolean,
): { wrapper: HTMLLabelElement; input: HTMLInputElement } {
  const wrapper = document.createElement("label");
  wrapper.className = "sheetwrite-dialog-choice sheetwrite-choice";
  const input = document.createElement("input");
  input.type = "checkbox";
  input.className = "sheetwrite-check";
  input.checked = checked;
  wrapper.append(input, label);
  return { wrapper, input };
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
  const group = document.createElement("fieldset");
  group.className = "sheetwrite-dialog-choices";
  if (legend !== null) {
    const title = document.createElement("legend");
    title.className = "sheetwrite-dialog-heading sheetwrite-heading";
    title.textContent = legend;
    group.append(title);
  }
  const inputs = options.map(([option_value, label]) => {
    const wrapper = document.createElement("label");
    wrapper.className = "sheetwrite-dialog-choice sheetwrite-choice";
    const input = document.createElement("input");
    input.type = "radio";
    input.className = "sheetwrite-radio";
    input.name = name;
    input.value = option_value;
    input.checked = option_value === value;
    wrapper.append(input, label);
    group.append(wrapper);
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
  const element = document.createElement("div");
  element.className = "sheetwrite-dialog-field";
  const title = document.createElement("span");
  title.id = `${id}-label`;
  title.className = "sheetwrite-dialog-label";
  title.textContent = label;
  const list = document.createElement("div");
  list.className = "sheetwrite-dialog-listbox sheetwrite-menu";
  list.setAttribute("role", "listbox");
  list.setAttribute("aria-labelledby", title.id);
  list.tabIndex = 0;
  const rows = options.map(([option_value, text], index) => {
    const row = document.createElement("div");
    row.id = `${id}-option-${index}`;
    row.className = "sheetwrite-row";
    row.setAttribute("role", "option");
    row.dataset.value = option_value;
    row.append(text);
    return row;
  });
  list.append(...rows);
  element.append(title, list);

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
  const list = document.createElement("div");
  list.className = "sheetwrite-dialog-tabs sheetwrite-segmented";
  // A dialog's tabs span its content: equal columns, edges on the fields' edges.
  list.dataset.width = "full";
  list.setAttribute("role", "tablist");
  list.setAttribute("aria-label", label);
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
    const tab = document.createElement("button");
    tab.type = "button";
    tab.id = `${id}-tab-${index}`;
    tab.className = "sheetwrite-dialog-tab sheetwrite-segment";
    tab.setAttribute("role", "tab");
    tab.textContent = text;
    const panel = document.createElement("div");
    panel.id = `${id}-panel-${index}`;
    panel.className = "sheetwrite-dialog-section";
    panel.setAttribute("role", "tabpanel");
    panel.setAttribute("aria-labelledby", tab.id);
    tab.setAttribute("aria-controls", panel.id);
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
