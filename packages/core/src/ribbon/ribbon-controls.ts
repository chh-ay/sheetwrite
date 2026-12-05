// DOM for each command spec. Controls only render and dispatch: what a
// control does lives in ribbon-model.ts, and the popup rules in
// ribbon-popup.ts. The full ribbon, the compact ribbon and the toolbar all
// render through `renderControl`, so they share look, state and keyboard.

import { actionFeedbackFor, errorDetail } from "../action-feedback.js";
import { isDashboard } from "../dashboard.js";
import { dropdown } from "../dropdown.js";
import type { IconName } from "../icons/icon-names.js";
import { iconNode } from "../icons/resolve.js";
import { isKeyboardAction } from "../keymap.js";
import { drillsDown, showInSurface } from "../menu-surface.js";
import { selectionCell } from "../selection.js";
import type { Grid, GridCommandName, GridCommandState, IconOverrides } from "../types/grid.js";
import {
  EDIT_STATE_COMMAND,
  type RibbonAvailability,
  type RibbonButtonSpec,
  type RibbonCheckSpec,
  type RibbonColorSpec,
  type RibbonComboSpec,
  type RibbonControlSpec,
  type RibbonFieldSpec,
  type RibbonFocus,
  type RibbonFormSpec,
  type RibbonGallerySpec,
  type RibbonMenuItem,
  type RibbonMenuSpec,
  type RibbonPlacementSpec,
  type RibbonSubmenuItem,
} from "./command-spec.js";
import { pivotInsertForm } from "./pivot-insert-form.js";
import { STANDARD_COLORS, THEME_COLOR_ROWS } from "./ribbon-colors.js";
import { steppedZoom, ZOOM_RESET, zoomLabel } from "./ribbon-model.js";
import { focusInSurface, type RibbonPopup } from "./ribbon-popup.js";

/**
 * Command state lookup: backed by an event's snapshot when one arrived, else
 * by `grid.getCommandState`, which answers one command at a time.
 */
export type RibbonCommandStates = (command: GridCommandName) => GridCommandState;

/**
 * What one refresh shows, computed once for all controls: selection changes
 * refresh every visible control, so per-control reads would repeat the work.
 */
interface RibbonSnapshot {
  readonly state: RibbonCommandStates;
  readonly focus: RibbonFocus;
}

/** What every control needs from the ribbon that owns it. */
export interface RibbonContext {
  readonly grid: Grid;
  readonly popup: RibbonPopup;
  /** The focus cell's style now, for reads outside a refresh (a commit or a revert). */
  readonly focus: () => RibbonFocus;
  /** Hand keyboard focus back to the grid, as Excel does after a pick. */
  readonly focusGrid: () => void;
  /** Run a command once at a time; a failure becomes visible feedback. */
  readonly run: (key: string, command: () => unknown, control?: HTMLButtonElement) => void;
  /** Host glyph overrides, applied to every button and menu item. */
  readonly icons?: IconOverrides;
}

export interface RibbonControlView {
  readonly element: HTMLElement;
  refresh(snapshot: RibbonSnapshot): void;
}

/** Mouse presses on ribbon chrome must not take focus or selection from the grid. */
const keep_focus = (event: Event): void => event.preventDefault();

/** A click with `detail` 0 came from the keyboard (Enter or Space). */
const from_keyboard = (event: MouseEvent): boolean => event.detail === 0;

export function isDisabled(availability: RibbonAvailability, states: RibbonCommandStates): boolean {
  if (availability === "view") return false;
  return states(availability === "edit" ? EDIT_STATE_COMMAND : availability).disabled;
}

/**
 * A ribbon or toolbar button: the dense ghost button primitive plus its area
 * class. A mouse press on it keeps focus and selection in the grid.
 */
export function ribbonButton(areaClass = "sheetwrite-ribbon-button"): HTMLButtonElement {
  const button = document.createElement("button");
  button.type = "button";
  button.className = `sheetwrite-button ${areaClass}`;
  button.dataset.variant = "ghost";
  button.dataset.size = "sm";
  button.addEventListener("mousedown", keep_focus);
  return button;
}

/** A glyph in an icon slot: the slot holds a host override, which may be text or an svg. */
export function iconSlot(name: IconName, overrides: IconOverrides | undefined): HTMLSpanElement {
  const span = document.createElement("span");
  span.className = "sheetwrite-icon-slot";
  span.appendChild(iconNode(name, overrides));
  return span;
}

/** The chevron of a button that opens a menu or list. */
export function chevron(): HTMLSpanElement {
  const span = document.createElement("span");
  span.className = "sheetwrite-chevron";
  span.setAttribute("aria-hidden", "true");
  return span;
}

/** A button's text: the label edge child. */
export function buttonLabel(text: string): HTMLSpanElement {
  const label = document.createElement("span");
  label.className = "sheetwrite-label";
  label.textContent = text;
  return label;
}

/** A ribbon button that shows only a glyph; `label` is its accessible name and tooltip. */
function icon_button(
  label: string,
  icon_name: IconName,
  overrides: IconOverrides | undefined,
): HTMLButtonElement {
  const button = ribbonButton();
  button.title = label;
  button.setAttribute("aria-label", label);
  button.append(iconSlot(icon_name, overrides));
  return button;
}

/**
 * Whether the space before `words[index]` must not break: a one-letter word
 * stays with the word after it, or with the word before it when it ends the
 * label.
 */
function tied_to_previous(words: readonly string[], index: number): boolean {
  return (
    words[index - 1]?.length === 1 || (words[index]?.length === 1 && index === words.length - 1)
  );
}

/**
 * A large button's label or a folded group's name on at most two lines,
 * joined by a line feed, as Excel's large buttons show them: broken at the
 * space that keeps the longer line shortest, never at a space that would
 * strand a one-letter word. "Get & Transform Data" reads "Get & Transform" /
 * "Data" and "Sort A to Z" reads "Sort" / "A to Z"; one word stays on one line.
 */
export function twoLineLabel(label: string): string {
  const words = label.split(" ");
  let break_at = -1;
  let longest = Number.POSITIVE_INFINITY;
  for (let index = 1; index < words.length; index += 1) {
    if (tied_to_previous(words, index)) continue;
    const first = words.slice(0, index).join(" ").length;
    const second = words.slice(index).join(" ").length;
    if (Math.max(first, second) >= longest) continue;
    longest = Math.max(first, second);
    break_at = index;
  }
  if (break_at === -1) return label;
  return `${words.slice(0, break_at).join(" ")}\n${words.slice(break_at).join(" ")}`;
}

/**
 * A command's button. A large one shows its label on up to two lines; when it
 * `opens_menu`, its chevron ends the second line, as in Excel: after "Panes"
 * in "Freeze" / "Panes", and on a line of its own under a one-line label
 * such as "Insert", which the trailing line feed gives it.
 */
function command_button(
  label: string,
  icon_name: IconName,
  large: boolean,
  overrides: IconOverrides | undefined,
  opens_menu = false,
): HTMLButtonElement {
  const button = icon_button(label, icon_name, overrides);
  if (large) button.dataset.large = "";
  let shown = large ? twoLineLabel(label) : label;
  if (large && opens_menu && !shown.includes("\n")) shown += "\n";
  button.append(buttonLabel(shown));
  if (opens_menu) button.append(chevron());
  return button;
}

/** The tooltip: the description or label, and the shortcut when the grid binds one to the command. */
function command_title(spec: RibbonButtonSpec, grid: Grid): string {
  const text = spec.description ?? spec.label;
  if (!isKeyboardAction(spec.id)) return text;

  const shortcut = grid.getShortcutLabel(spec.id);
  return shortcut === "" ? text : `${text} (${shortcut})`;
}

function render_button(spec: RibbonButtonSpec, context: RibbonContext): RibbonControlView {
  const button = command_button(spec.label, spec.icon, spec.large === true, context.icons);
  button.addEventListener("click", () =>
    context.run(spec.id, () => spec.run(context.grid), button),
  );

  // Written only on change: every selection move refreshes every toggle.
  let pressed: string | null = null;
  return {
    element: button,
    refresh({ state }) {
      button.disabled = isDisabled(spec.availability, state);
      const title = command_title(spec, context.grid);
      if (button.title !== title) button.title = title;

      let next: string;
      if (spec.pressed !== undefined) next = String(spec.pressed(context.grid));
      else {
        const pressed_by = spec.toggle ? spec.availability : "view";
        if (pressed_by === "edit" || pressed_by === "view") return;
        const activity = state(pressed_by).activity;
        next = activity === "mixed" ? "mixed" : String(activity === "active");
      }
      if (next === pressed) return;
      pressed = next;
      button.setAttribute("aria-pressed", next);
    },
  };
}

/** Delay before a hovered row opens its submenu, as the context menu waits (context-menu.ts). */
const SUBMENU_HOVER_MS = 120;

/**
 * A `role="menu"` surface. A command row runs once and closes the menu; a
 * submenu row opens its list on a click, ArrowRight or a hover, and
 * ArrowLeft in the list goes back to the row.
 */
function menu_surface(items: readonly RibbonMenuItem[], context: RibbonContext): HTMLElement {
  const menu = document.createElement("div");
  // The submenu row whose list is open, so hovering another row closes it.
  let open_row: HTMLElement | null = null;
  let hover_timer = 0;
  const open_submenu = (row: HTMLElement, entry: RibbonSubmenuItem, focus: boolean): void => {
    if (context.popup.isOpen(row)) {
      if (focus) context.popup.focusFirst(row);
      return;
    }
    open_row = row;
    const list = menu_surface(entry.items, context);
    list.addEventListener("keydown", (event) => {
      if (event.key !== "ArrowLeft") return;
      event.preventDefault();
      event.stopImmediatePropagation();
      context.popup.closeFrom(row, true);
    });
    context.popup.open(row, list, {
      role: "menu",
      label: entry.label,
      focus,
      drillIn: true,
      beside: true,
    });
  };
  for (const entry of items) {
    const item = document.createElement("button");
    item.type = "button";
    item.className = "sheetwrite-row";
    item.setAttribute("role", "menuitem");
    item.tabIndex = -1;
    if (entry.description !== undefined) item.title = entry.description;
    if (entry.keyTip !== undefined) item.dataset.keyTip = entry.keyTip;
    if (entry.thumbnail !== undefined) {
      const slot = document.createElement("span");
      slot.className = "sheetwrite-ribbon-thumbnail";
      slot.setAttribute("aria-hidden", "true");
      slot.appendChild(entry.thumbnail());
      item.appendChild(slot);
    } else if (entry.icon !== undefined) {
      item.appendChild(iconSlot(entry.icon, context.icons));
    }
    item.appendChild(row_label(entry.label));
    item.addEventListener("mousedown", keep_focus);
    if (entry.items === undefined) {
      const run = entry.run;
      item.addEventListener("click", (event) => {
        const keyboard = from_keyboard(event);
        context.popup.closeAll(keyboard);
        context.run(entry.label, () => run(context.grid));
        if (!keyboard) context.focusGrid();
      });
    } else {
      item.setAttribute("aria-haspopup", "menu");
      item.setAttribute("aria-expanded", "false");
      const arrow = chevron();
      arrow.dataset.direction = "end";
      item.appendChild(arrow);
      item.addEventListener("click", (event) => open_submenu(item, entry, from_keyboard(event)));
      item.addEventListener("keydown", (event) => {
        if (event.key !== "ArrowRight") return;
        event.preventDefault();
        event.stopPropagation();
        open_submenu(item, entry, true);
      });
    }
    // A hover opens a submenu row's list and closes another row's, as in
    // Excel; a phone or touch screen moves through the menu by taps only.
    item.addEventListener("pointerenter", (event) => {
      if (event.pointerType !== "mouse" || drillsDown()) return;
      window.clearTimeout(hover_timer);
      hover_timer = window.setTimeout(() => {
        if (!menu.isConnected) return;
        if (entry.items !== undefined) open_submenu(item, entry, false);
        else if (open_row !== null) context.popup.closeFrom(open_row, false);
      }, SUBMENU_HOVER_MS);
    });
    menu.appendChild(item);
  }
  return menu;
}

function render_menu(spec: RibbonMenuSpec, context: RibbonContext): RibbonControlView {
  const large = spec.large === true;
  const open = (trigger: HTMLButtonElement, keyboard: boolean): void => {
    if (context.popup.isOpen(trigger)) {
      context.popup.closeFrom(trigger, keyboard);
      return;
    }
    const items = typeof spec.items === "function" ? spec.items(context.grid) : spec.items;
    context.popup.open(trigger, menu_surface(items, context), {
      role: "menu",
      label: spec.label,
      focus: keyboard,
    });
  };

  const arrow_key_opens = (trigger: HTMLButtonElement) => (event: KeyboardEvent) => {
    if (event.key !== "ArrowDown") return;
    event.preventDefault();
    open(trigger, true);
  };

  if (spec.run === undefined) {
    const trigger = command_button(spec.label, spec.icon, large, context.icons, true);
    trigger.setAttribute("aria-haspopup", "menu");
    trigger.setAttribute("aria-expanded", "false");
    trigger.addEventListener("click", (event) => open(trigger, from_keyboard(event)));
    trigger.addEventListener("keydown", arrow_key_opens(trigger));
    return {
      element: trigger,
      refresh({ state }) {
        trigger.disabled = isDisabled(spec.availability, state);
      },
    };
  }

  // Split button: the face repeats the default command, the arrow opens the list.
  const run = spec.run;
  const face = command_button(spec.label, spec.icon, large, context.icons);
  face.addEventListener("click", () => context.run(spec.id, () => run(context.grid), face));
  const arrow = split_arrow(spec.label);
  // Large, the label and caret are the arrow half, as in Excel; the face is the icon.
  if (large) arrow.prepend(buttonLabel(face.querySelector(".sheetwrite-label")?.textContent ?? ""));
  arrow.addEventListener("click", (event) => open(arrow, from_keyboard(event)));
  arrow.addEventListener("keydown", arrow_key_opens(arrow));
  face.addEventListener("keydown", arrow_key_opens(arrow));
  const split = split_button(face, arrow, large);
  return {
    element: split,
    refresh({ state }) {
      const disabled = isDisabled(spec.availability, state);
      face.disabled = disabled;
      arrow.disabled = disabled;
    },
  };
}

/**
 * The arrow half of a split button: it opens the list of the face's command.
 * An icon button, so the chevron alone sets its width; a large one also shows
 * the label, which ribbon.css shows instead of the face's.
 */
function split_arrow(label: string): HTMLButtonElement {
  const arrow = ribbonButton("sheetwrite-ribbon-split-arrow");
  arrow.classList.replace("sheetwrite-button", "sheetwrite-icon-button");
  arrow.title = `${label} options`;
  arrow.setAttribute("aria-label", `${label} options`);
  arrow.setAttribute("aria-haspopup", "menu");
  arrow.setAttribute("aria-expanded", "false");
  arrow.appendChild(chevron());
  return arrow;
}

/** The face and arrow joined into one split button. */
function split_button(
  face: HTMLButtonElement,
  arrow: HTMLButtonElement,
  large: boolean,
): HTMLDivElement {
  const split = document.createElement("div");
  split.className = "sheetwrite-split sheetwrite-ribbon-split";
  if (large) split.dataset.large = "";
  split.append(face, arrow);
  return split;
}

let combo_serial = 0;

function render_combo(spec: RibbonComboSpec, context: RibbonContext): RibbonControlView {
  combo_serial += 1;
  const list_id = `sheetwrite-ribbon-list-${combo_serial}`;
  const box = document.createElement("div");
  box.className = "sheetwrite-field sheetwrite-ribbon-combo";
  box.dataset.size = "sm";

  const input = document.createElement("input");
  input.type = "text";
  input.className = "sheetwrite-field-input";
  // The box fits its longest common value in the field's own font.
  input.size = spec.chars;
  input.title = spec.label;
  input.setAttribute("role", "combobox");
  input.setAttribute("aria-label", spec.label);
  input.setAttribute("aria-autocomplete", "list");
  input.setAttribute("aria-expanded", "false");
  input.setAttribute("aria-controls", list_id);
  input.spellcheck = false;

  // The field's trailing edge child: a bare icon slot that opens the list.
  const arrow = document.createElement("button");
  arrow.type = "button";
  arrow.className = "sheetwrite-icon-slot";
  arrow.tabIndex = -1;
  arrow.setAttribute("aria-label", `${spec.label} list`);
  arrow.appendChild(chevron());
  arrow.addEventListener("mousedown", keep_focus);

  // The box shows what the focus cell has, written only on change. A value
  // longer than the box ends in an ellipsis, so the tooltip names it whole.
  const show = (value: string): void => {
    if (input.value === value) return;
    input.value = value;
    input.title = value === "" ? spec.label : `${spec.label}: ${value}`;
  };
  const revert = (): void => show(spec.read(context.focus()));
  const commit = (value: string): void => {
    context.popup.closeAll(false);
    if (value !== spec.read(context.focus()) && !spec.apply(context.grid, value)) {
      input.setAttribute("aria-invalid", "true");
    } else {
      input.removeAttribute("aria-invalid");
    }
    revert();
    context.focusGrid();
  };

  const open_list = (focus: boolean): void => {
    const list = document.createElement("div");
    list.id = list_id;
    const current = input.value;
    for (const value of spec.options) {
      const option = document.createElement("div");
      option.className = "sheetwrite-row";
      option.setAttribute("role", "option");
      option.setAttribute("aria-selected", String(value === current));
      option.tabIndex = -1;
      option.appendChild(row_label(value));
      // `inherit` is not valid inside a family list, so fall back to a generic.
      if (spec.previewFont) option.style.fontFamily = `"${value}", system-ui, sans-serif`;
      list.appendChild(option);
    }

    // One set of listeners for the whole list instead of one per option.
    const option_of = (target: EventTarget | null): HTMLElement | null =>
      target instanceof HTMLElement ? target.closest<HTMLElement>('[role="option"]') : null;
    list.addEventListener("mousedown", keep_focus);
    list.addEventListener("click", (event) => {
      const option = option_of(event.target);
      if (option?.textContent != null) commit(option.textContent);
    });
    list.addEventListener("keydown", (event) => {
      if (event.key !== "Enter" && event.key !== " ") return;
      const option = option_of(event.target);
      if (option?.textContent == null) return;
      event.preventDefault();
      commit(option.textContent);
    });

    context.popup.open(input, list, { role: "listbox", label: spec.label, focus });
    const selected = list.querySelector<HTMLElement>('[aria-selected="true"]');
    if (selected !== null) showInSurface(list, selected);
  };

  arrow.addEventListener("click", () => {
    if (context.popup.isOpen(input)) context.popup.closeFrom(input, false);
    else open_list(false);
  });
  input.addEventListener("focus", () => input.select());
  input.addEventListener("keydown", (event) => {
    if (event.key === "Enter") {
      event.preventDefault();
      commit(input.value);
    } else if (event.key === "Escape") {
      event.preventDefault();
      // Cancel the typing only; the ribbon's Escape handler, next in the
      // bubble path, returns focus to the grid.
      revert();
    } else if (event.key === "ArrowDown" && event.altKey) {
      event.preventDefault();
      open_list(true);
    }
  });
  input.addEventListener("blur", () => {
    if (!context.popup.isOpen(input)) revert();
  });

  box.append(input, arrow);
  return {
    element: box,
    refresh({ state, focus }) {
      const disabled = isDisabled(spec.availability, state);
      input.disabled = disabled;
      arrow.disabled = disabled;
      // Never overwrite what the user is typing.
      if (document.activeElement !== input) show(spec.read(focus));
    },
  };
}

/** Swatches carry their color as data; the palette handles all picks with one listener. */
function swatch(label: string, color: string | null): HTMLButtonElement {
  const button = document.createElement("button");
  button.type = "button";
  button.tabIndex = -1;
  button.title = label;
  button.dataset.color = color ?? "";
  button.setAttribute("role", "menuitem");
  button.setAttribute("aria-label", label);
  if (color === null) {
    button.className = "sheetwrite-row";
    button.appendChild(row_label(label));
  } else {
    button.className = "sheetwrite-swatch";
    button.style.setProperty("--sheetwrite-swatch", color);
  }
  return button;
}

/** A row's text, as the label child its edge spacing reads (primitives.css). */
function row_label(text: string): HTMLSpanElement {
  const label = document.createElement("span");
  label.className = "sheetwrite-label";
  label.textContent = text;
  return label;
}

function render_color(spec: RibbonColorSpec, context: RibbonContext): RibbonControlView {
  let current = spec.initial;
  const face = command_button(spec.label, spec.icon, false, context.icons);
  // The bar under the icon shows the color the face applies, as in Excel. It
  // sits in the icon's slot, so the face's edge children stay the icon and label.
  const bar = document.createElement("span");
  bar.className = "sheetwrite-ribbon-color-bar";
  bar.style.backgroundColor = current;
  face.querySelector(".sheetwrite-icon-slot")?.appendChild(bar);

  const apply = (color: string | null): void => {
    context.popup.closeAll(false);
    if (color !== null) {
      current = color;
      bar.style.backgroundColor = color;
    }

    context.run(spec.id, () => spec.apply(context.grid, color));
    context.focusGrid();
  };

  face.addEventListener("click", () =>
    context.run(spec.id, () => spec.apply(context.grid, current), face),
  );

  const arrow = split_arrow(spec.label);
  arrow.addEventListener("click", (event) => {
    if (context.popup.isOpen(arrow)) {
      context.popup.closeFrom(arrow, false);
      return;
    }

    const palette = document.createElement("div");
    palette.className = "sheetwrite-ribbon-palette";
    palette.appendChild(swatch(spec.clearLabel, null));
    for (const [heading, rows] of [
      ["Theme Colors", THEME_COLOR_ROWS],
      ["Standard Colors", [STANDARD_COLORS]],
    ] as const) {
      const title = document.createElement("div");
      title.className = "sheetwrite-heading";
      title.textContent = heading;
      const grid = document.createElement("div");
      grid.className = "sheetwrite-ribbon-palette-grid";
      for (const row of rows) for (const color of row) grid.appendChild(swatch(color, color));
      palette.append(title, grid);
    }

    // One listener for every swatch; an empty color is "Automatic" / "No Fill".
    palette.addEventListener("mousedown", (pressed) => {
      if (pressed.target instanceof HTMLButtonElement) pressed.preventDefault();
    });

    palette.addEventListener("click", (picked) => {
      const button =
        picked.target instanceof HTMLElement
          ? picked.target.closest<HTMLButtonElement>("button[data-color]")
          : null;
      if (button) apply(button.dataset.color || null);
    });

    const more = document.createElement("label");
    more.className = "sheetwrite-row";
    more.appendChild(row_label("More Colors…"));
    const input = document.createElement("input");
    input.type = "color";
    input.value = current;
    input.setAttribute("aria-label", "More colors");
    // `change` fires once when the native picker closes; `input` fires per drag.
    input.addEventListener("change", () => apply(input.value));
    more.appendChild(input);
    palette.appendChild(more);
    context.popup.open(arrow, palette, {
      role: "menu",
      label: spec.label,
      focus: from_keyboard(event),
    });
  });

  const split = split_button(face, arrow, false);
  return {
    element: split,
    refresh({ state }) {
      const disabled = isDisabled("edit", state);
      face.disabled = disabled;
      arrow.disabled = disabled;
    },
  };
}

function render_form(spec: RibbonFormSpec, context: RibbonContext): RibbonControlView {
  const trigger = command_button(spec.label, spec.icon, true, context.icons);
  trigger.setAttribute("aria-haspopup", "dialog");
  trigger.setAttribute("aria-expanded", "false");
  trigger.addEventListener("click", () => {
    const cell = selectionCell(context.grid.getSelection());
    if (cell === null) return;

    const form = document.createElement("form");
    form.className = "sheetwrite-ribbon-form";
    const label = document.createElement("label");
    label.textContent = spec.field;
    const field = spec.multiline
      ? document.createElement("textarea")
      : document.createElement("input");
    field.className = spec.multiline ? "sheetwrite-textarea" : "sheetwrite-input";
    field.value = spec.read(context.grid, cell);

    const error = document.createElement("p");
    error.className = "sheetwrite-ribbon-form-error";
    error.setAttribute("role", "alert");
    error.hidden = true;

    const save = document.createElement("button");
    save.type = "submit";
    save.className = "sheetwrite-button";
    save.dataset.variant = "primary";
    save.textContent = "OK";

    label.appendChild(field);
    form.append(label, error, save);
    form.addEventListener("submit", (event) => {
      event.preventDefault();
      const message = spec.submit(context.grid, cell, field.value);
      if (message !== null) {
        error.textContent = message;
        error.hidden = false;
        focusInSurface(form, field);
        return;
      }

      context.popup.closeAll(false);
      context.focusGrid();
    });

    context.popup.open(trigger, form, { role: "dialog", label: spec.label, focus: true });
  });

  return {
    element: trigger,
    refresh({ state }) {
      trigger.disabled = isDisabled("edit", state);
    },
  };
}

/** Whether the active sheet is a dashboard, where a pivot reads a table and takes a free box. */
function active_dashboard(grid: Grid): boolean {
  const sheet = grid.getActiveSheet();
  return isDashboard(grid.store.getWorkbook().sheets.find((candidate) => candidate.id === sheet));
}

/**
 * On a dashboard, "Choose the table to analyze" replaces the place form: a
 * dashboard has no cells, and slicers filter tables, so its pivot reads a table.
 */
function open_table_picker(
  spec: RibbonPlacementSpec,
  context: RibbonContext,
  trigger: HTMLButtonElement,
): void {
  const form = document.createElement("form");
  form.className = "sheetwrite-ribbon-form";
  const tables = context.grid.store.getWorkbook().sheets.flatMap((sheet) => sheet.tables ?? []);

  const label = document.createElement("label");
  label.textContent = "Choose the table to analyze";
  const select = dropdown(
    tables.map((table) => [table.id, table.name] as const),
    tables[0]?.id ?? "",
  );
  label.appendChild(select);

  const error = document.createElement("p");
  error.className = "sheetwrite-ribbon-form-error";
  error.setAttribute("role", "alert");
  error.hidden = tables.length > 0;
  error.textContent = "Add a table first: a dashboard pivot reads a table.";
  const save = document.createElement("button");
  save.type = "submit";
  save.className = "sheetwrite-button";
  save.dataset.variant = "primary";
  save.textContent = "OK";
  save.disabled = tables.length === 0;
  form.append(label, error, save);

  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    if (save.disabled) return;
    save.disabled = true;
    let message: string | null;
    try {
      message = await spec.submit(context.grid, { kind: "dashboard", table: select.value });
    } catch (cause) {
      message = `${spec.label} could not run: ${errorDetail(cause)}`;
    } finally {
      save.disabled = false;
    }
    if (message !== null) {
      error.textContent = message;
      error.hidden = false;
      return;
    }
    context.popup.closeAll(false);
  });
  context.popup.open(trigger, form, { role: "dialog", label: spec.label, focus: true });
}

let placement_serial = 0;

/**
 * Excel's "Choose where to place" form: a new sheet, or an existing sheet at
 * a cell typed as A1. The button stays disabled, with the reason as its
 * tooltip, when the command cannot run here at all.
 */
function render_placement(spec: RibbonPlacementSpec, context: RibbonContext): RibbonControlView {
  const trigger = command_button(spec.label, spec.icon, true, context.icons);
  trigger.setAttribute("aria-haspopup", "dialog");
  trigger.setAttribute("aria-expanded", "false");
  trigger.addEventListener("click", () => {
    if (active_dashboard(context.grid)) {
      open_table_picker(spec, context, trigger);
      return;
    }
    placement_serial += 1;
    const group = `sheetwrite-ribbon-placement-${placement_serial}`;
    const form = document.createElement("form");
    form.className = "sheetwrite-ribbon-form";

    const choices = document.createElement("fieldset");
    choices.className = "sheetwrite-ribbon-choices";
    const legend = document.createElement("legend");
    legend.textContent = `Choose where to place the ${spec.label}`;
    const choice = (text: string, checked: boolean): HTMLInputElement => {
      const label = document.createElement("label");
      label.className = "sheetwrite-choice";
      const radio = document.createElement("input");
      radio.type = "radio";
      radio.className = "sheetwrite-radio";
      radio.name = group;
      radio.checked = checked;
      label.append(radio, text);
      choices.appendChild(label);
      return radio;
    };
    choices.appendChild(legend);
    const new_sheet = choice("New worksheet", true);
    const existing = choice("Existing worksheet", false);

    const location = document.createElement("label");
    location.textContent = "Location";
    const field = document.createElement("input");
    field.className = "sheetwrite-input";
    field.disabled = true;
    field.autocomplete = "off";
    field.spellcheck = false;
    field.placeholder = "A1";
    location.appendChild(field);
    const pick_existing = (): void => {
      field.disabled = !existing.checked;
      if (existing.checked) focusInSurface(form, field);
    };
    new_sheet.addEventListener("change", pick_existing);
    existing.addEventListener("change", pick_existing);

    const error = document.createElement("p");
    error.className = "sheetwrite-ribbon-form-error";
    error.setAttribute("role", "alert");
    error.hidden = true;
    const save = document.createElement("button");
    save.type = "submit";
    save.className = "sheetwrite-button";
    save.dataset.variant = "primary";
    save.textContent = "OK";
    const source = pivotInsertForm(context.grid, `${group}-data`);
    form.append(source.data, choices, location, source.model, error, save);

    form.addEventListener("submit", async (event) => {
      event.preventDefault();
      // Enter may repeat while the optional panel chunk is still loading.
      if (save.disabled) return;
      save.disabled = true;
      let message: string | null;
      try {
        message = await spec.submit(
          context.grid,
          existing.checked ? { kind: "cell", text: field.value } : { kind: "new-sheet" },
          source.choice(),
        );
      } catch (cause) {
        // A failed panel-chunk load must reach the user, not become an unhandled rejection.
        message = `${spec.label} could not run: ${errorDetail(cause)}`;
      } finally {
        save.disabled = false;
      }
      if (message !== null) {
        error.textContent = message;
        error.hidden = false;
        focusInSurface(form, existing.checked ? field : new_sheet);
        return;
      }
      // The command moved focus into the panel it opened; leave it there.
      context.popup.closeAll(false);
    });
    context.popup.open(trigger, form, { role: "dialog", label: spec.label, focus: true });
  });

  let reason: string | null = null;
  return {
    element: trigger,
    refresh({ state }) {
      const next = spec.unavailable(context.grid);
      // A dashboard has no selection; its table picker needs only an editable grid.
      const availability = active_dashboard(context.grid) ? "newDashboard" : "edit";
      trigger.disabled = next !== null || isDisabled(availability, state);
      if (next === reason) return;
      reason = next;
      trigger.title = next ?? spec.label;
      // Assistive technology reads the reason too; a tooltip alone is mouse-only.
      if (next === null) trigger.removeAttribute("aria-description");
      else trigger.setAttribute("aria-description", next);
    },
  };
}

/**
 * One stepper, as in a status-bar zoom: [−] [percent] [+]. The percent is the
 * reset to 100%, so the group shows one number, and it is disabled when the
 * zoom is already 100%. The steps show icons only; their names stay as the
 * accessible name and tooltip. The reset's name starts with the visible
 * percent, so a voice user can say what they see (WCAG 2.5.3).
 */
function render_zoom(context: RibbonContext): RibbonControlView {
  const zoom = document.createElement("div");
  zoom.className = "sheetwrite-segmented sheetwrite-ribbon-zoom";
  zoom.setAttribute("role", "group");
  zoom.setAttribute("aria-label", "Zoom");

  const segment = (): HTMLButtonElement => {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "sheetwrite-segment";
    button.addEventListener("mousedown", keep_focus);
    return button;
  };

  const readout = document.createElement("output");
  readout.className = "sheetwrite-label";
  readout.setAttribute("aria-live", "polite");
  const reset = segment();
  reset.classList.add("sheetwrite-ribbon-zoom-readout");
  reset.title = "Zoom to 100%";
  reset.append(readout);

  // Written only on change: refreshes follow every selection move.
  const show = (): void => {
    const zoom_level = context.grid.getZoom();
    const label = zoomLabel(zoom_level);
    if (readout.textContent !== label) {
      readout.textContent = label;
      reset.setAttribute("aria-label", `${label}, zoom to 100%`);
    }
    const at_reset = zoom_level === ZOOM_RESET;
    if (reset.disabled !== at_reset) reset.disabled = at_reset;
  };
  reset.addEventListener("click", () => {
    context.grid.setZoom(ZOOM_RESET);
    show();
  });

  const step = (label: string, icon_name: IconName, direction: 1 | -1): HTMLButtonElement => {
    const button = segment();
    button.title = label;
    button.setAttribute("aria-label", label);
    button.append(iconSlot(icon_name, context.icons));
    button.addEventListener("click", () => {
      context.grid.setZoom(steppedZoom(context.grid.getZoom(), direction));
      show();
    });
    return button;
  };

  zoom.append(step("Zoom Out", "zoomOut", -1), reset, step("Zoom In", "zoomIn", 1));
  show();
  return { element: zoom, refresh: show };
}

/**
 * Format as Table's gallery: a large button that opens headed sections of
 * thumbnails, Light, Medium and Dark, the chosen one marked, as Excel's.
 * A click or Enter on a thumbnail applies it.
 */
function render_gallery(spec: RibbonGallerySpec, context: RibbonContext): RibbonControlView {
  const trigger = command_button(spec.label, spec.icon, true, context.icons);
  trigger.appendChild(chevron());
  trigger.setAttribute("aria-haspopup", "menu");
  trigger.setAttribute("aria-expanded", "false");
  const open = (keyboard: boolean): void => {
    if (context.popup.isOpen(trigger)) {
      context.popup.closeFrom(trigger, keyboard);
      return;
    }
    const selected = spec.selected?.(context.grid) ?? null;
    const surface = document.createElement("div");
    surface.className = "sheetwrite-ribbon-gallery";
    for (const section of spec.sections) {
      const heading = document.createElement("div");
      heading.className = "sheetwrite-heading";
      heading.textContent = section.label;
      const items = document.createElement("div");
      items.className = "sheetwrite-ribbon-gallery-grid";
      for (const entry of section.items) {
        const item = document.createElement("button");
        item.type = "button";
        item.className = "sheetwrite-ribbon-gallery-item";
        item.setAttribute("role", "menuitemradio");
        item.setAttribute("aria-checked", String(entry.value === selected));
        item.setAttribute("aria-label", entry.label);
        item.title = entry.label;
        item.tabIndex = -1;
        item.dataset.value = entry.value;
        item.appendChild(spec.thumbnail(context.grid, entry.value));
        items.appendChild(item);
      }
      surface.append(heading, items);
    }
    surface.addEventListener("mousedown", keep_focus);
    surface.addEventListener("click", (event) => {
      const item =
        event.target instanceof HTMLElement
          ? event.target.closest<HTMLButtonElement>("button[data-value]")
          : null;
      const value = item?.dataset.value;
      if (value === undefined) return;
      context.popup.closeAll(false);
      context.run(spec.id, () => spec.apply(context.grid, value));
      context.focusGrid();
    });
    // In a collapsed group on a phone, the gallery takes the group's place, with Back.
    context.popup.open(trigger, surface, {
      role: "menu",
      label: spec.label,
      focus: keyboard,
      drillIn: true,
    });
  };
  trigger.addEventListener("click", (event) => open(from_keyboard(event)));
  trigger.addEventListener("keydown", (event) => {
    if (event.key !== "ArrowDown") return;
    event.preventDefault();
    open(true);
  });
  return {
    element: trigger,
    refresh({ state }) {
      trigger.disabled = isDisabled(spec.availability, state);
    },
  };
}

/** A checkbox with its label; it shows what `read` says on every refresh. */
function render_check(spec: RibbonCheckSpec, context: RibbonContext): RibbonControlView {
  const label = document.createElement("label");
  label.className = "sheetwrite-choice sheetwrite-ribbon-check";
  const input = document.createElement("input");
  input.type = "checkbox";
  input.className = "sheetwrite-check";
  label.append(input, row_label(spec.label));
  label.addEventListener("mousedown", keep_focus);
  input.addEventListener("change", () => {
    const checked = input.checked;
    context.run(spec.id, () => spec.apply(context.grid, checked));
  });
  return {
    element: label,
    refresh({ state }) {
      input.disabled = isDisabled(spec.availability, state);
      const checked = spec.read(context.grid);
      if (input.checked !== checked) input.checked = checked;
    },
  };
}

/** A labelled text box that applies on Enter or blur; a refusal shows Excel's message. */
function render_field(spec: RibbonFieldSpec, context: RibbonContext): RibbonControlView {
  const box = document.createElement("label");
  box.className = "sheetwrite-ribbon-field";
  const input = document.createElement("input");
  input.type = "text";
  input.className = "sheetwrite-input";
  input.dataset.size = "sm";
  input.size = spec.chars;
  input.spellcheck = false;
  box.append(row_label(`${spec.label}:`), input);
  const revert = (): void => {
    input.value = spec.read(context.grid);
  };
  const commit = (): void => {
    if (input.value === spec.read(context.grid)) return;
    const refusal = spec.apply(context.grid, input.value);
    if (refusal !== null) {
      actionFeedbackFor(context.grid)?.show(refusal);
      revert();
    }
  };
  input.addEventListener("keydown", (event) => {
    if (event.key === "Enter") {
      event.preventDefault();
      commit();
      context.focusGrid();
    } else if (event.key === "Escape") {
      event.preventDefault();
      revert();
    }
  });
  input.addEventListener("blur", commit);
  return {
    element: box,
    refresh({ state }) {
      input.disabled = isDisabled(spec.availability, state);
      if (document.activeElement !== input) revert();
    },
  };
}

export function renderControl(spec: RibbonControlSpec, context: RibbonContext): RibbonControlView {
  const view = render_spec(spec, context);
  view.element.dataset.command = spec.id;
  if (spec.keyTip !== undefined) view.element.dataset.keyTip = spec.keyTip;
  return view;
}

function render_spec(spec: RibbonControlSpec, context: RibbonContext): RibbonControlView {
  switch (spec.kind) {
    case "button":
      return render_button(spec, context);
    case "menu":
      return render_menu(spec, context);
    case "combo":
      return render_combo(spec, context);
    case "color":
      return render_color(spec, context);
    case "form":
      return render_form(spec, context);
    case "placement":
      return render_placement(spec, context);
    case "gallery":
      return render_gallery(spec, context);
    case "check":
      return render_check(spec, context);
    case "field":
      return render_field(spec, context);
    case "zoom":
      return render_zoom(context);
  }
}
