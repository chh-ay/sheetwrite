/**
 * The dialog shell: modal dialogs over the grid, the merge warning, Excel's
 * Insert and Delete choices and alerts, and (re-exported) the controls every
 * dialog shares. The module loads on first use, like the find bar, so a grid
 * that never opens a dialog pays nothing for it.
 *
 * Only the grid imports it, dynamically, and hands it to each dialog module
 * in its `DialogHost` (dialog-host.ts). A dialog module imports only types.
 * Then every bundler keeps the shell in one chunk of its
 * own, whatever its size: webpack copies a module that several chunks import
 * into each of them while their shared part is under 20 KB.
 */

import { dialogRadios } from "./dialog-fields.js";
import { dialogHeader } from "./dialog-header.js";
import { h } from "./dom.js";
import { EDIT_SURFACE_ATTRIBUTE } from "./editor-textarea.js";
import { leave, setMotionOrigin } from "./motion.js";
import { checkStylePart } from "./style-parts.js";
import type { IconOverrides } from "./types/grid.js";
import type { PaintedStyle } from "./types/painted-style.js";
import type { Theme } from "./types/render.js";
import type { Style } from "./types/style.js";
import { seedWidgetTheme } from "./widget-theme.js";

/** One button in a dialog's button row. */
interface DialogButton {
  readonly label: string;
  /** What {@link Dialog.result} resolves to when this button is chosen. */
  readonly value: string;
  /** Enter chooses this button from anywhere in the dialog but another button or a multi-line field. */
  readonly default?: boolean;
  /** Puts the button at the start of the row, apart from the buttons that answer the dialog. */
  readonly start?: boolean;
}

/** What a dialog shows and how it answers. */
interface DialogOptions {
  /** The dialog's name, shown as its heading. */
  readonly title: string;
  /** `alertdialog` for a warning the user must answer; `dialog` otherwise. */
  readonly role?: "dialog" | "alertdialog";
  /**
   * `small` (the default) fits a message; `medium` is wider; `large` is wider
   * and tall, its body filling the rest, and fills a phone's screen. The
   * widths are the --sheetwrite-width-* tokens.
   */
  readonly size?: "small" | "medium" | "large";
  /** A message, which also describes the dialog, or the dialog's content. */
  readonly body: string | HTMLElement;
  readonly buttons: readonly DialogButton[];
  /** The value Escape and {@link Dialog.close} resolve to. */
  readonly cancel: string;
  /** The element focused on open; the default button otherwise. */
  readonly initialFocus?: HTMLElement;
  /**
   * The dialog helps with the open cell edit, so moving the focus into it
   * does not end the edit. When it closes, the caller moves the focus on: the
   * grid, which gets it from other dialogs, would end the edit too.
   */
  readonly keepsEdit?: boolean;
  /**
   * Called before a button other than `cancel` closes the dialog; `false`
   * keeps it open, for example while a field is invalid.
   */
  readonly accept?: (value: string) => boolean;
}

interface Dialog {
  readonly element: HTMLElement;
  /** Resolves once the dialog closes, with the chosen button's value or `cancel`. */
  readonly result: Promise<string>;
  /** Close the dialog with `value` (`cancel` by default); later calls do nothing. */
  close(value?: string): void;
}

export {
  dialogCheckbox,
  dialogField,
  type DialogListbox,
  dialogListbox,
  dialogRadios,
  type DialogTabs,
  dialogTabs,
  dialogTextBox,
} from "./dialog-fields.js";

/** What a dialog needs from the grid that opens it. */
export interface DialogSurface {
  /** The grid root, which holds the dialog element. */
  readonly host: HTMLElement;
  /** The grid's theme, for the widget variables. */
  theme(): Theme;
  /** Give the grid its focus back when the dialog closes. */
  returnFocus(): void;
  /** Keep `close`, which the grid calls when another dialog opens or the grid is destroyed. */
  adopt(close: () => void): void;
  /** The host's icon overrides (`config.icons`), for the close button's glyph. */
  icons(): IconOverrides | undefined;
  /** What a cell with this style looks like, in the workbook's theme colors. */
  lookOf(style: Style): PaintedStyle;
}

const FOCUSABLE = "button, input, select, textarea, [tabindex]:not([tabindex='-1'])";

let dialog_count = 0;

/**
 * Open a modal dialog, centred in the window as Excel's are, whatever the
 * size and place of the grid: a `<dialog>` in the browser's top layer, so no
 * ancestor's overflow, transform or stacking can cut it. A scrim dims the
 * page, which is inert until the dialog closes. The header holds the title
 * and a close button, which cancels; the body scrolls when the window is
 * short, and the header and the button row stay in view. Tab and Shift+Tab
 * stay inside the dialog, Escape cancels and Enter chooses the default
 * button. Keys never reach the grid while the dialog has focus. On close the
 * dialog is removed and the grid gets its focus back.
 */
export function openDialog(grid: DialogSurface, options: DialogOptions): Dialog {
  const { host } = grid;
  seedWidgetTheme(host, grid.theme());
  const id = `sheetwrite-dialog-${++dialog_count}`;

  // The dialog stays in the grid root, so it inherits the widget variables.
  const element = h("dialog", {
    class: "sheetwrite-dialog sheetwrite-modal",
    "data-size": options.size ?? "small",
    role: options.role ?? "dialog",
    "aria-modal": "true",
    "aria-labelledby": `${id}-title`,
    "data-motion": "grow",
    // Set before the dialog opens: the browser focuses its first control then.
    ...(options.keepsEdit === true ? { [EDIT_SURFACE_ATTRIBUTE]: "" } : {}),
  });
  // It grows out of what opened it: a ribbon button, a menu row, the grid.
  const opener = document.activeElement;
  // A press on the backdrop keeps focus in the dialog.
  element.addEventListener("pointerdown", (event) => {
    if (event.target === element) event.preventDefault();
  });

  const { header, close: close_button } = dialogHeader(options.title, `${id}-title`, grid.icons());

  const body = h("div", "sheetwrite-dialog-body");
  if (typeof options.body === "string") {
    body.append(h("p", { id: `${id}-message`, class: "sheetwrite-dialog-message" }, options.body));
    element.setAttribute("aria-describedby", `${id}-message`);
  } else {
    body.append(options.body);
  }

  const { promise: result, resolve } = Promise.withResolvers<string>();
  let open = true;
  const close = (value: string = options.cancel): void => {
    if (!open) return;
    open = false;
    // Out of the top layer at once, so the page takes input while it fades.
    element.close();
    leave(element, () => element.remove());
    window.removeEventListener("resize", place);
    if (options.keepsEdit !== true) grid.returnFocus();
    resolve(value);
  };

  // A fixed box's containing block leaves out the window's scroll bar, or the
  // gutter `scrollbar-gutter: stable` keeps for it, so the dialog would sit
  // half of it off the window's centre. Measure it and reach over it. The
  // styles give the laid out width; the box on screen is still growing.
  const place = (): void => {
    element.style.removeProperty("--sheetwrite-dialog-gutter");
    const style = getComputedStyle(element);
    const block =
      Number.parseFloat(style.width) +
      Number.parseFloat(style.marginLeft) +
      Number.parseFloat(style.marginRight);
    const gutter = window.innerWidth - block;
    if (gutter > 0) element.style.setProperty("--sheetwrite-dialog-gutter", `${gutter}px`);
  };

  const row = h("div", "sheetwrite-dialog-buttons");
  let default_button: HTMLButtonElement | null = null;
  for (const spec of options.buttons) {
    const button = h(
      "button",
      { type: "button", class: "sheetwrite-dialog-button sheetwrite-button" },
      spec.label,
    );
    if (spec.default) {
      button.classList.add("sheetwrite-dialog-default");
      button.dataset.variant = "primary";
      default_button = button;
    }
    if (spec.start) button.dataset.start = "";
    button.addEventListener("click", () => {
      if (spec.value !== options.cancel && options.accept?.(spec.value) === false) return;
      close(spec.value);
    });
    row.append(button);
  }
  close_button.addEventListener("click", () => close());

  element.addEventListener("keydown", (event) => {
    // The grid listens on its root, the dialog's parent: its keys stop here.
    event.stopPropagation();
    if (event.isComposing) return;
    if (event.key === "Escape") {
      event.preventDefault();
      close();
    } else if (event.key === "Enter") {
      const target = event.target;
      if (target instanceof HTMLButtonElement || target instanceof HTMLTextAreaElement) return;
      if (default_button === null) return;
      event.preventDefault();
      default_button.click();
    } else if (event.key === "Tab") {
      const focusable = [...element.querySelectorAll<HTMLElement>(FOCUSABLE)].filter(
        (candidate) =>
          candidate.tabIndex >= 0 &&
          !(candidate as HTMLButtonElement).disabled &&
          candidate.closest("[hidden]") === null,
      );
      const first = focusable[0];
      const last = focusable.at(-1);
      if (first === undefined || last === undefined) return;
      const active = element.ownerDocument.activeElement;
      if (event.shiftKey ? active === first : active === last) {
        event.preventDefault();
        (event.shiftKey ? last : first).focus();
      } else if (!(active instanceof Node) || !element.contains(active)) {
        event.preventDefault();
        first.focus();
      }
    }
  });

  // The browser's own close request (Escape, or the Back gesture) cancels too.
  element.addEventListener("cancel", (event) => {
    event.preventDefault();
    close();
  });

  element.append(header, body, row);
  host.append(element);
  element.showModal();
  place();
  if (opener instanceof HTMLElement && opener !== document.body) {
    const from = opener.getBoundingClientRect();
    setMotionOrigin(element, from, element.getBoundingClientRect());
  }
  window.addEventListener("resize", place);
  checkStylePart(element, "grid", "The dialog");
  (
    options.initialFocus ??
    default_button ??
    body.querySelector<HTMLElement>(FOCUSABLE) ??
    row.querySelector<HTMLElement>(FOCUSABLE) ??
    close_button
  ).focus();
  grid.adopt(() => close());

  return { element, result, close };
}

/** Labels for {@link confirmDialog}. */
export interface ConfirmOptions {
  readonly title: string;
  readonly message: string;
  /** Lines listed under the message, such as the values an action would discard. */
  readonly details?: readonly string[];
  /** The accepting button; "OK" by default. */
  readonly ok?: string;
}

/**
 * Ask the user to confirm, as Excel's OK and Cancel warnings do: an alert
 * dialog with the message, its details as a list, OK (the default) and
 * Cancel. `result` resolves to `true` for OK and to `false` for Cancel,
 * Escape or close.
 */
export function confirmDialog(
  grid: DialogSurface,
  options: ConfirmOptions,
): { readonly result: Promise<boolean>; close(): void } {
  let body: string | HTMLElement = options.message;
  const list = options.details?.length
    ? h("ul", "sheetwrite-dialog-list", ...options.details.map((line) => h("li", null, line)))
    : null;
  if (list) {
    body = h(
      "div",
      { id: `sheetwrite-dialog-details-${++dialog_count}`, class: "sheetwrite-dialog-section" },
      h("p", "sheetwrite-dialog-message", options.message),
      list,
    );
  }
  const dialog = openDialog(grid, {
    title: options.title,
    role: "alertdialog",
    body,
    buttons: [
      { label: options.ok ?? "OK", value: "ok", default: true },
      { label: "Cancel", value: "cancel" },
    ],
    cancel: "cancel",
  });
  if (typeof body !== "string") dialog.element.setAttribute("aria-describedby", body.id);
  if (list) {
    // Firefox gives a scrolling box a Tab stop even when it does not scroll.
    // The list takes one only while it scrolls, so the keyboard can still
    // scroll a long list; a resize can rewrap its lines, so check again then.
    const sync_tab_stop = (): void => {
      list.tabIndex = list.scrollHeight > list.clientHeight ? 0 : -1;
    };
    sync_tab_stop();
    if (typeof ResizeObserver !== "undefined") {
      const observer = new ResizeObserver(sync_tab_stop);
      observer.observe(list);
      void dialog.result.finally(() => observer.disconnect());
    }
  }
  return { result: dialog.result.then((value) => value === "ok"), close: () => dialog.close() };
}

/** Labels for {@link alertDialog}. */
export interface AlertOptions {
  readonly title: string;
  readonly message: string;
}

/**
 * Tell the user something they must read, as Excel's message boxes do: an
 * alert dialog with the message and OK. Resolves once it closes.
 */
export async function alertDialog(grid: DialogSurface, options: AlertOptions): Promise<void> {
  await openDialog(grid, {
    title: options.title,
    role: "alertdialog",
    body: options.message,
    buttons: [{ label: "OK", value: "ok", default: true }],
    cancel: "ok",
  }).result;
}

/** One option of {@link choice_dialog}. */
interface DialogChoice {
  readonly value: string;
  readonly label: string;
}

/** What {@link choice_dialog} offers. */
interface ChoiceOptions {
  readonly title: string;
  readonly choices: readonly DialogChoice[];
  /** The choice selected on open. */
  readonly initial: string;
}

/**
 * Ask the user to pick one of `choices`, as Excel's Insert and Delete dialogs
 * do: a group of radio buttons, OK (the default) and Cancel. Arrow keys move
 * between the choices. `result` resolves to the chosen value on OK, and to
 * `null` for Cancel, Escape or close.
 */
function choice_dialog(
  grid: DialogSurface,
  options: ChoiceOptions,
): { readonly result: Promise<string | null>; close(): void } {
  // The dialog's title names the group, as Excel's Insert and Delete show no other.
  const choices = dialogRadios(
    `sheetwrite-dialog-choice-${++dialog_count}`,
    null,
    options.choices.map((choice) => [choice.value, choice.label] as const),
    options.initial,
  );
  const dialog = openDialog(grid, {
    title: options.title,
    body: choices.group,
    buttons: [
      { label: "OK", value: "ok", default: true },
      { label: "Cancel", value: "cancel" },
    ],
    cancel: "cancel",
    initialFocus: choices.inputs.find((radio) => radio.checked),
  });
  const title = dialog.element.getAttribute("aria-labelledby");
  if (title !== null) choices.group.setAttribute("aria-labelledby", title);
  return {
    result: dialog.result.then((value) => (value === "ok" ? choices.value() : null)),
    close: () => dialog.close(),
  };
}

/**
 * Excel's Insert (`insert`) or Delete dialog for a range that is neither
 * whole rows nor whole columns: Shift cells right or down (left or up on
 * delete), Entire row and Entire column. As in Excel, it starts on Shift
 * cells down (up) for a `wide` range and Shift cells right (left) for a tall
 * one. `result` resolves to `shiftRight`, `shiftDown`, `row`, `column` or
 * null.
 */
export function insertDeleteDialog(
  grid: DialogSurface,
  insert: boolean,
  wide: boolean,
): { readonly result: Promise<string | null>; close(): void } {
  const choices = [
    { value: "shiftRight", label: insert ? "Shift cells right" : "Shift cells left" },
    { value: "shiftDown", label: insert ? "Shift cells down" : "Shift cells up" },
    { value: "row", label: "Entire row" },
    { value: "column", label: "Entire column" },
  ];
  const initial = wide ? "shiftDown" : "shiftRight";
  return choice_dialog(grid, { title: insert ? "Insert" : "Delete", choices, initial });
}
