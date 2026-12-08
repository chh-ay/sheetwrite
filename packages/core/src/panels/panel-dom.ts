// DOM helpers shared by the side panels, and the message a panel shows when
// the grid rejects a change.

import { h } from "../dom.js";
import type { Dropdown } from "../dropdown.js";
import type { IconName } from "../icons/icon-names.js";
import { iconNode } from "../icons/resolve.js";
import type { IconOverrides } from "../types/grid.js";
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

export function panelField<T extends HTMLInputElement | Dropdown>(
  label: string,
  control: T,
  focusKey: string,
): PanelField<T> {
  field_serial += 1;
  const error_id = `sheetwrite-panel-error-${field_serial}`;

  panelControl(control);
  control.dataset.focusKey = focusKey;
  const error = h("span", { className: "sheetwrite-panel-error", id: error_id, hidden: true });
  const element = h(
    "label",
    "sheetwrite-panel-field",
    h("span", "sheetwrite-panel-label", label),
    control,
    error,
  );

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
  const input = panelTextInput(value);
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
  return h(
    "section",
    "sheetwrite-panel-section",
    h("h3", "sheetwrite-panel-heading sheetwrite-heading", title),
  );
}

/**
 * Give `control` the shared control primitive its element calls for (button,
 * text area, checkbox or input) and the panel's layout class. A dropdown is
 * its own primitive already.
 */
export function panelControl<T extends HTMLElement>(control: T): T {
  control.classList.add("sheetwrite-panel-control");
  if (control.classList.contains("sheetwrite-select")) return control;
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
  const button = panelControl(h("button", { type: "button", "data-focus-key": focusKey }, label));
  if (primary) button.dataset.variant = "primary";
  button.addEventListener("click", run);
  return button;
}

/** The primary button that submits a panel's form. */
export function panelSubmit(label: string, focusKey?: string): HTMLButtonElement {
  return panelControl(
    h("button", { type: "submit", "data-variant": "primary", "data-focus-key": focusKey }, label),
  );
}

/** A checkbox whose whole row is its label. */
export function panelCheckbox(
  label: string,
  checked: boolean,
  focusKey?: string,
): { element: HTMLLabelElement; box: HTMLInputElement } {
  const box = h("input", {
    type: "checkbox",
    className: "sheetwrite-check",
    checked,
    "data-focus-key": focusKey,
  });
  const element = h("label", "sheetwrite-panel-check sheetwrite-choice", box, label);
  return { element, box };
}

/** A row of buttons that wraps on a narrow panel. */
export function panelActions(...buttons: HTMLElement[]): HTMLDivElement {
  return h("div", "sheetwrite-panel-actions", ...buttons);
}

/** A one-line text input without autocomplete or spell check. */
export function panelTextInput(value = ""): HTMLInputElement {
  return h("input", { type: "text", autocomplete: "off", spellcheck: false, value });
}

/** Muted secondary text. */
export function panelNote(text = ""): HTMLParagraphElement {
  return h("p", "sheetwrite-panel-note", text);
}

/** The line a panel reports its last action on; screen readers announce it. */
export function panelStatus(): HTMLParagraphElement {
  return h("p", {
    className: "sheetwrite-panel-status",
    role: "status",
    "aria-live": "polite",
  });
}

/** A list of {@link panelCard} items. */
export function panelList(label?: string): HTMLUListElement {
  return h("ul", { className: "sheetwrite-panel-list", "aria-label": label });
}

/**
 * One item of a {@link panelList}: a bold title, then any muted lines and
 * controls the caller appends.
 */
export function panelCard(title: string): HTMLLIElement {
  return h(
    "li",
    "sheetwrite-panel-card sheetwrite-card",
    h("strong", "sheetwrite-panel-card-title", title),
  );
}

/** A framed list of {@link panelRow} items, on the list anatomy (primitives.css). */
export function panelRows(label: string): HTMLUListElement {
  return h("ul", { className: "sheetwrite-list", "aria-label": label });
}

/** What one {@link panelRow} shows. */
export interface PanelRowParts {
  /** A sample or icon before the text. */
  readonly lead?: Node;
  readonly name: string;
  /** Secondary text under the name. */
  readonly detail?: string;
  /** The row's pick button: a press anywhere on the row runs it. */
  readonly pick?: { readonly label: string; readonly run: () => void };
  /** Controls at the row's end, over the pick button. */
  readonly end?: readonly HTMLElement[];
}

/**
 * One row of a {@link panelRows} list: its lead, its name over its detail,
 * and its end controls. Long text ends in an ellipsis; its title holds it.
 */
export function panelRow(parts: PanelRowParts): HTMLLIElement {
  const { lead, name, detail, pick, end } = parts;
  const row = h("li", "sheetwrite-list-row");
  if (pick !== undefined) {
    const button = h("button", {
      type: "button",
      className: "sheetwrite-list-pick",
      "aria-label": pick.label,
    });
    button.addEventListener("click", pick.run);
    row.append(button);
  }
  if (lead !== undefined) {
    row.append(h("span", { className: "sheetwrite-list-lead", "aria-hidden": "true" }, lead));
  }
  row.append(h("span", { className: "sheetwrite-list-name", title: name }, name));
  if (detail !== undefined) {
    row.append(h("span", { className: "sheetwrite-list-detail", title: detail }, detail));
  }
  if (end !== undefined && end.length > 0) row.append(h("span", "sheetwrite-list-end", ...end));
  return row;
}

/** A ghost icon button named by `label`, drawn with `icon` (or a host's override of it). */
export function panelIconButton(
  icon: IconName,
  label: string,
  run: () => void,
  icons: IconOverrides | undefined,
): HTMLButtonElement {
  const button = h(
    "button",
    {
      type: "button",
      className: "sheetwrite-icon-button",
      "data-variant": "ghost",
      title: label,
      "aria-label": label,
    },
    h("span", { className: "sheetwrite-icon-slot", "aria-hidden": "true" }, iconNode(icon, icons)),
  );
  button.addEventListener("click", run);
  return button;
}

/** A muted secondary line inside a card. */
export function panelMeta(text: string): HTMLElement {
  return h("small", "sheetwrite-panel-meta", text);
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
