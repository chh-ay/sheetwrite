// DOM helpers shared by the side panels, and the message a panel shows when
// the grid rejects a change.

import { selectBox } from "../dialog-fields.js";
import type { ApplyTransactionResult } from "../types/transaction.js";

const NOT_APPLIED = "The grid did not accept this change.";
const READ_ONLY = "The grid is read-only; nothing was written.";

/**
 * What a panel shows after one grid operation: null when it was applied, else
 * the reason the grid gave (protection, a limit, an invalid definition).
 */
export function rejectionMessage(result: ApplyTransactionResult): string | null {
  if (result.status === "applied") return null;
  if (result.status === "noop" && result.reason === "read-only") return READ_ONLY;
  if (result.status === "rejected") return result.issues[0]?.message ?? NOT_APPLIED;
  return NOT_APPLIED;
}

let field_serial = 0;

/** A `<label>` over one control, with an optional inline error under it. */
export interface PanelField<T extends HTMLElement> {
  readonly element: HTMLElement;
  readonly control: T;
  /** Show `message` under the control and mark it invalid; `null` clears it. */
  setError(message: string | null): void;
}

export function panelField<T extends HTMLInputElement | HTMLSelectElement>(
  label: string,
  control: T,
  focusKey: string,
): PanelField<T> {
  field_serial += 1;
  const error_id = `sheetwrite-panel-error-${field_serial}`;

  const element = document.createElement("label");
  element.className = "sheetwrite-panel-field";
  const text = document.createElement("span");
  text.className = "sheetwrite-panel-label";
  text.textContent = label;
  panelControl(control);
  control.dataset.focusKey = focusKey;
  const error = document.createElement("span");
  error.className = "sheetwrite-panel-error";
  error.id = error_id;
  error.hidden = true;
  element.append(text, control instanceof HTMLSelectElement ? selectBox(control) : control, error);

  return {
    element,
    control,
    setError(message) {
      error.hidden = message === null;
      error.textContent = message ?? "";
      if (message === null) {
        control.removeAttribute("aria-invalid");
        control.removeAttribute("aria-describedby");
      } else {
        control.setAttribute("aria-invalid", "true");
        control.setAttribute("aria-describedby", error_id);
      }
    },
  };
}

/** A `<select>` with `[value, label]` options. */
export function selectOf(
  options: readonly (readonly [string, string])[],
  value: string,
): HTMLSelectElement {
  const select = document.createElement("select");
  for (const [option_value, label] of options) {
    const option = document.createElement("option");
    option.value = option_value;
    option.textContent = label;
    select.appendChild(option);
  }
  select.value = value;
  return select;
}

/** What {@link committingInput} returns. */
export interface CommittingInput {
  readonly input: HTMLInputElement;
  /** Show the model's text, unless the user is typing a draft in this field. */
  show(text: string): void;
}

/**
 * A text input that commits on Enter or on blur, once per change: the panel
 * then runs ONE grid operation. `commit` returns an error message to show, or
 * null when the value was accepted. Escape inside the field restores the last
 * committed text before the panel sees the key.
 */
export function committingInput(
  value: string,
  commit: (text: string) => string | null,
  onError: (message: string | null) => void,
): CommittingInput {
  const input = document.createElement("input");
  input.type = "text";
  input.autocomplete = "off";
  input.spellcheck = false;
  input.value = value;
  let committed = value;

  const submit = (): void => {
    if (input.value === committed) {
      onError(null);
      return;
    }
    const message = commit(input.value);
    onError(message);
    if (message === null) committed = input.value;
  };

  input.addEventListener("keydown", (event) => {
    if (event.key === "Enter") {
      event.preventDefault();
      submit();
    } else if (event.key === "Escape" && input.value !== committed) {
      // The first Escape drops the draft; the next one closes the panel.
      event.preventDefault();
      input.value = committed;
      onError(null);
    }
  });
  input.addEventListener("blur", submit);

  return {
    input,
    show(text) {
      const drafting = document.activeElement === input && input.value !== committed;
      committed = text;
      if (!drafting) {
        input.value = text;
        onError(null);
      }
    },
  };
}

/** A titled group of controls inside a panel body. */
export function panelSection(title: string): HTMLElement {
  const section = document.createElement("section");
  section.className = "sheetwrite-panel-section";
  const heading = document.createElement("h3");
  heading.className = "sheetwrite-panel-heading sheetwrite-heading";
  heading.textContent = title;
  section.appendChild(heading);
  return section;
}

/**
 * Give `control` the shared control primitive its element calls for (button,
 * text area, checkbox or input) and the panel's layout class. A select's
 * primitive is the box around it: place {@link selectBox} of it, as
 * {@link panelField} does.
 */
export function panelControl<T extends HTMLElement>(control: T): T {
  control.classList.add("sheetwrite-panel-control");
  if (control instanceof HTMLSelectElement) return control;
  const primitive =
    control instanceof HTMLButtonElement
      ? "sheetwrite-button"
      : control instanceof HTMLTextAreaElement
        ? "sheetwrite-textarea"
        : control instanceof HTMLInputElement && control.type === "checkbox"
          ? "sheetwrite-check"
          : "sheetwrite-input";
  control.classList.add(primitive);
  return control;
}

/**
 * A panel button. `primary` marks the one action a form or row exists for;
 * `focusKey` lets {@link rebuildPanel} put focus back on it.
 */
export function panelButton(
  label: string,
  run: () => void,
  focusKey?: string,
  primary = false,
): HTMLButtonElement {
  const button = panelControl(document.createElement("button"));
  button.type = "button";
  button.textContent = label;
  if (focusKey !== undefined) button.dataset.focusKey = focusKey;
  if (primary) button.dataset.variant = "primary";
  button.addEventListener("click", run);
  return button;
}

/** The primary button that submits a panel's form. */
export function panelSubmit(label: string, focusKey?: string): HTMLButtonElement {
  const button = panelControl(document.createElement("button"));
  button.type = "submit";
  button.dataset.variant = "primary";
  button.textContent = label;
  if (focusKey !== undefined) button.dataset.focusKey = focusKey;
  return button;
}

/** A checkbox whose whole row is its label. */
export function panelCheckbox(
  label: string,
  checked: boolean,
  focusKey?: string,
): { element: HTMLLabelElement; box: HTMLInputElement } {
  const element = document.createElement("label");
  element.className = "sheetwrite-panel-check sheetwrite-choice";
  const box = document.createElement("input");
  box.type = "checkbox";
  box.className = "sheetwrite-check";
  box.checked = checked;
  if (focusKey !== undefined) box.dataset.focusKey = focusKey;
  element.append(box, label);
  return { element, box };
}

/** A row of buttons that wraps on a narrow panel. */
export function panelActions(...buttons: HTMLElement[]): HTMLDivElement {
  const row = document.createElement("div");
  row.className = "sheetwrite-panel-actions";
  row.append(...buttons);
  return row;
}

/** A one-line text input without autocomplete or spell check. */
export function panelTextInput(value = ""): HTMLInputElement {
  const input = document.createElement("input");
  input.type = "text";
  input.autocomplete = "off";
  input.spellcheck = false;
  input.value = value;
  return input;
}

/** Muted secondary text. */
export function panelNote(text = ""): HTMLParagraphElement {
  const paragraph = document.createElement("p");
  paragraph.className = "sheetwrite-panel-note";
  paragraph.textContent = text;
  return paragraph;
}

/** The line a panel reports its last action on; screen readers announce it. */
export function panelStatus(): HTMLParagraphElement {
  const paragraph = document.createElement("p");
  paragraph.className = "sheetwrite-panel-status";
  paragraph.setAttribute("role", "status");
  paragraph.setAttribute("aria-live", "polite");
  return paragraph;
}

/** A list of {@link panelCard} items. */
export function panelList(label?: string): HTMLUListElement {
  const list = document.createElement("ul");
  list.className = "sheetwrite-panel-list";
  if (label !== undefined) list.setAttribute("aria-label", label);
  return list;
}

/**
 * One item of a {@link panelList}: a bold title, then any muted lines and
 * controls the caller appends.
 */
export function panelCard(title: string): HTMLLIElement {
  const card = document.createElement("li");
  card.className = "sheetwrite-panel-card sheetwrite-card";
  const heading = document.createElement("strong");
  heading.className = "sheetwrite-panel-card-title";
  heading.textContent = title;
  card.append(heading);
  return card;
}

/** A muted secondary line inside a card. */
export function panelMeta(text: string): HTMLElement {
  const line = document.createElement("small");
  line.className = "sheetwrite-panel-meta";
  line.textContent = text;
  return line;
}

/**
 * Rebuild `body` with `build`, then put focus back on the control that had it,
 * found by its `data-focus-key`. Panels rebuild after every committed change
 * and after changes from elsewhere (undo, a collaborator).
 */
export function rebuildPanel(body: HTMLElement, build: (body: HTMLElement) => void): void {
  const active = document.activeElement;
  const key =
    active instanceof HTMLElement && body.contains(active) ? active.dataset.focusKey : undefined;
  body.replaceChildren();
  build(body);
  if (key === undefined) return;
  body.querySelector<HTMLElement>(`[data-focus-key="${key}"]`)?.focus();
}
