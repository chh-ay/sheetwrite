// The Keyboard shortcuts panel: a modal dialog where the user rebinds
// the grid's built-in commands. The grid loads this chunk on first use
// (`Grid.openKeyboardSettings`). Each change applies at once through
// `setConfig` and reaches the host as one `key-bindings-change` event; the
// host stores the bindings, which are a user preference, not workbook data.

import { type DialogHost, openDialog } from "./dialog.js";
import {
  assignKeys,
  COMMAND_GROUPS,
  commandLabel,
  conflictIn,
  exportBindings,
  importBindings,
  isChanged,
  keyboardOptions,
  keysLabel,
  keysOf,
  type KeySlot,
  matchesQuery,
  normalizeBindings,
  ownerOf,
  ownersOf,
  readKeys,
  refusedKeys,
  unreachableKey,
  withBindings,
  withKeys,
} from "./keyboard-settings-model.js";
import { defaultKeys } from "./keymap.js";
import { checkStylePart } from "./style-parts.js";
import type { Grid, GridConfig, KeyBindings, KeyboardAction, KeyShortcut } from "./types/grid.js";

/** What the panel needs from the grid that opens it. */
export interface KeyboardSettingsHost {
  readonly grid: Grid;
  readonly dialogs: DialogHost;
  /** The element that had focus when the panel was asked for; focus goes back to it. */
  readonly opener: Element | null;
  config(): GridConfig | undefined;
  /** Emit `key-bindings-change` with the bindings now applied. */
  changed(bindings: KeyBindings): void;
}

/** Open the panel over the grid. */
export function openKeyboardSettings(host: KeyboardSettingsHost): void {
  new KeyboardSettingsPanel(host);
}

const COMMAND_COUNT = COMMAND_GROUPS.reduce((count, group) => count + group.commands.length, 0);
/** With Ctrl or ⌘, these keys edit the search text, so they never search by keys. */
const TEXT_EDITING_KEYS = /^(a|c|v|x|y|z|arrow.*|home|end|backspace|delete)$/;

let panel_count = 0;

function element<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  class_name: string,
  text?: string,
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (class_name !== "") node.className = class_name;
  if (text !== undefined) node.textContent = text;
  return node;
}

function button(class_name: string, text: string, label?: string): HTMLButtonElement {
  const node = element("button", class_name, text);
  node.type = "button";
  if (label !== undefined) node.setAttribute("aria-label", label);
  return node;
}

/** A row or cell of the commands table, with its role spelled out (see the table). */
function table_part<K extends "tr" | "th" | "td">(
  tag: K,
  class_name: string,
  role: string,
  text?: string,
): HTMLElementTagNameMap[K] {
  const node = element(tag, class_name, text);
  node.setAttribute("role", role);
  return node;
}

function keys_list(action: KeyboardAction, bindings: KeyBindings): string {
  return keysOf(action, bindings).map(keysLabel).join(", ") || "no keys";
}

/** The key slot being recorded: a key's position, or null for added keys. */
interface Recording {
  readonly action: KeyboardAction;
  readonly index: number | null;
  readonly field: HTMLButtonElement;
}

interface Conflict {
  readonly action: KeyboardAction;
  readonly index: number | null;
  readonly shortcut: KeyShortcut;
  readonly owner: KeySlot;
}

class KeyboardSettingsPanel {
  private readonly host: KeyboardSettingsHost;
  private readonly locked: ReadonlySet<KeyboardAction>;
  /** The host handles keys itself (`keyboard: false` or a function): nothing can change. */
  private readonly fixed: boolean;
  private bindings: KeyBindings;
  private query = "";
  /** Keys pressed in the search box; the list shows the commands they run. */
  private pressed: KeyShortcut | null = null;
  private changed_only = false;
  private recording: Recording | null = null;
  private conflict: Conflict | null = null;
  /** The bindings the toast's Undo restores. */
  private undo_to: KeyBindings | null = null;

  private readonly body: HTMLDivElement;
  private readonly search: HTMLInputElement;
  private readonly count: HTMLSpanElement;
  private readonly rows: HTMLTableSectionElement;
  /** The table's surface, hidden while no command shows. */
  private readonly scroll: HTMLDivElement;
  /** Why no command shows, in place of an empty table. */
  private readonly empty: HTMLParagraphElement;
  private readonly prompt: HTMLDivElement;
  private readonly prompt_text: HTMLParagraphElement;
  private readonly prompt_buttons: HTMLDivElement;
  private readonly message: HTMLParagraphElement;
  private readonly undo_button: HTMLButtonElement;
  private readonly file: HTMLInputElement;
  /** The third column's name, shown once a row differs from Excel's default. */
  private readonly default_label = element("span", "sheetwrite-keys-hidden-label", "Excel default");

  constructor(host: KeyboardSettingsHost) {
    this.host = host;
    const config = host.config();
    const settings = config?.keyboardSettings;
    this.locked = new Set(typeof settings === "object" ? (settings.locked ?? []) : []);
    const options = keyboardOptions(config);
    this.fixed = options === null;
    this.bindings = normalizeBindings(options?.bindings ?? {});

    const id = `sheetwrite-keys-${++panel_count}`;
    this.body = element("div", "sheetwrite-keys");

    const toolbar = element("div", "sheetwrite-keys-toolbar");
    this.search = element("input", "sheetwrite-input sheetwrite-keys-search");
    this.search.type = "search";
    this.search.placeholder = "Search, or press keys";
    this.search.autocomplete = "off";
    this.search.spellcheck = false;
    this.search.setAttribute("aria-label", "Search commands or press keys");
    this.search.setAttribute("aria-describedby", `${id}-hint`);
    this.search.setAttribute("aria-controls", `${id}-table`);
    this.search.addEventListener("input", () => {
      this.query = this.search.value;
      this.pressed = null;
      this.render();
    });

    const changed_label = element("label", "sheetwrite-choice sheetwrite-keys-filter");
    const changed_only = element("input", "sheetwrite-check");
    changed_only.type = "checkbox";
    changed_only.setAttribute("aria-label", "Show changed only");
    changed_only.addEventListener("change", () => {
      this.changed_only = changed_only.checked;
      this.render();
    });
    changed_label.append(changed_only, " Show changed only");
    this.count = element("span", "sheetwrite-keys-count");
    toolbar.append(this.search, changed_label, this.count);

    const hint = element(
      "p",
      "sheetwrite-keys-hint",
      this.fixed
        ? "Your app handles the keys itself, so they can't be changed here."
        : "Type a name or keys, or press keys to find the command that uses them. Excel's keys are the defaults. F6 and Shift+F6 always move to the next or previous part of the window, and out of the grid.",
    );
    hint.id = `${id}-hint`;

    this.prompt = element("div", "sheetwrite-card sheetwrite-keys-conflict");
    this.prompt.dataset.tone = "accent";
    this.prompt.setAttribute("role", "group");
    this.prompt.setAttribute("aria-labelledby", `${id}-conflict`);
    this.prompt.hidden = true;
    this.prompt_text = element("p", "sheetwrite-keys-conflict-text");
    this.prompt_text.id = `${id}-conflict`;
    this.prompt_buttons = element("div", "sheetwrite-keys-conflict-buttons");
    this.prompt.append(this.prompt_text, this.prompt_buttons);

    this.scroll = element("div", "sheetwrite-surface sheetwrite-keys-scroll");
    this.empty = element("p", "sheetwrite-keys-empty");
    // Explicit table roles: on a phone the rows stack as grids, and a table
    // laid out that way loses its native semantics in some browsers.
    const table = element("table", "sheetwrite-keys-table");
    table.id = `${id}-table`;
    table.setAttribute("role", "table");
    table.setAttribute("aria-label", "Commands and their keys");
    const head = element("thead", "");
    head.setAttribute("role", "rowgroup");
    const head_row = element("tr", "");
    head_row.setAttribute("role", "row");
    for (const text of ["Command", "Keys"]) {
      const cell = table_part("th", "", "columnheader", text);
      cell.scope = "col";
      head_row.append(cell);
    }
    // The third column shows Excel's default and Reset on changed rows only;
    // while no row is changed its name is for screen readers alone.
    const default_header = table_part("th", "", "columnheader");
    default_header.scope = "col";
    default_header.append(this.default_label);
    head_row.append(default_header);
    head.append(head_row);
    this.rows = element("tbody", "");
    this.rows.setAttribute("role", "rowgroup");
    table.append(head, this.rows);
    this.scroll.append(table);

    const toast = element("div", "sheetwrite-keys-toast");
    this.message = element("p", "sheetwrite-keys-message");
    this.message.setAttribute("role", "status");
    this.undo_button = button("sheetwrite-button sheetwrite-keys-undo", "Undo");
    this.undo_button.hidden = true;
    this.undo_button.addEventListener("click", () => {
      if (this.undo_to !== null) this.commit(this.undo_to, "Undid the last change.", null, false);
    });
    toast.append(this.message, this.undo_button);

    this.file = element("input", "");
    this.file.type = "file";
    this.file.accept = ".json,application/json";
    this.file.hidden = true;
    this.file.addEventListener("change", () => void this.import_file());

    this.body.append(toolbar, hint, this.prompt, this.empty, this.scroll, toast, this.file);
    this.body.addEventListener("keydown", this.on_keydown);
    this.body.addEventListener("focusout", this.on_focusout);
    this.render();

    const dialog = openDialog(
      { ...host.dialogs, returnFocus: () => this.return_focus() },
      {
        title: "Keyboard shortcuts",
        size: "large",
        body: this.body,
        buttons: [
          { label: "Import…", value: "import", start: true },
          { label: "Export", value: "export", start: true },
          { label: "Reset all", value: "reset", start: true },
          { label: "Done", value: "close", default: true },
        ],
        cancel: "close",
        initialFocus: this.search,
        accept: (value) => {
          this.footer(value);
          return false;
        },
      },
    );
    dialog.element.classList.add("sheetwrite-keyboard-settings");
    dialog.element.setAttribute("aria-describedby", hint.id);
    checkStylePart(dialog.element, "panels", "The Keyboard shortcuts panel");
  }

  private footer(value: string): void {
    if (this.fixed) {
      this.say("Your app handles the keys itself, so they can't be changed here.");
    } else if (value === "import") {
      this.file.click();
    } else if (value === "export") {
      this.export_file();
    } else if (value === "reset") {
      this.reset_all();
    }
  }

  /** Rebuild the rows for the bindings, search and filter. Focus stays where it is. */
  private render(): void {
    const owners = this.pressed === null ? null : ownersOf(this.bindings, this.pressed);
    let shown = 0;
    let changed = 0;
    const rows: HTMLTableRowElement[] = [];
    for (const group of COMMAND_GROUPS) {
      const header = table_part("tr", "sheetwrite-keys-group", "row");
      const title = table_part("th", "", "rowheader", group.label);
      title.scope = "rowgroup";
      title.colSpan = 3;
      header.append(title);
      rows.push(header);
      let group_shown = 0;
      for (const [action, label] of group.commands) {
        const is_action_changed = isChanged(action, this.bindings);
        if (is_action_changed) changed += 1;
        const visible =
          (owners === null
            ? matchesQuery(action, group.label, this.bindings, this.query)
            : owners.has(action)) &&
          (!this.changed_only || is_action_changed);
        const row = this.render_row(action, label, is_action_changed);
        row.hidden = !visible;
        if (visible) group_shown += 1;
        rows.push(row);
      }
      header.hidden = group_shown === 0;
      shown += group_shown;
    }
    this.empty.hidden = shown !== 0;
    this.scroll.hidden = shown === 0;
    this.empty.textContent =
      shown !== 0
        ? ""
        : this.pressed !== null
          ? `No command uses ${keysLabel(this.pressed)}.`
          : this.changed_only && this.query.trim() === ""
            ? "No command has changed keys."
            : `No command matches “${this.query.trim()}”.`;
    this.rows.replaceChildren(...rows);
    const total =
      shown === COMMAND_COUNT ? `${shown} commands` : `${shown} of ${COMMAND_COUNT} commands`;
    this.count.textContent = `${total}, ${changed} changed`;
    this.default_label.className = changed === 0 ? "sheetwrite-keys-hidden-label" : "";
  }

  private render_row(action: KeyboardAction, label: string, changed: boolean): HTMLTableRowElement {
    const row = table_part("tr", "", "row");
    row.dataset.action = action;
    const name = table_part("th", "", "rowheader", label);
    name.scope = "row";

    // Each binding is one chip: its keys, which record new ones when pressed,
    // and a remove button that shows on hover and when it has the focus.
    const keys_cell = table_part("td", "sheetwrite-keys-current", "cell");
    const keys = keysOf(action, this.bindings);
    const editable = !this.fixed && !this.locked.has(action);
    // A key the browser keeps stays listed, struck through, with the reason
    // under the keys, so the user sees why it does nothing and binds another.
    const unreachable = new Set<string>();
    keys.forEach((key, index) => {
      const text = keysLabel(key);
      const chip = element("span", "sheetwrite-kbd sheetwrite-keys-chip");
      const reason = unreachableKey(key);
      if (reason !== null) {
        chip.dataset.unavailable = "";
        chip.title = reason;
        unreachable.add(reason);
      }
      if (editable) {
        const change = button(
          "sheetwrite-label sheetwrite-keys-change",
          text,
          `Change ${text} for ${label}`,
        );
        change.dataset.focus = `${action}:${index}`;
        change.addEventListener("click", () => this.start_recording(action, index, change));
        const remove = button(
          "sheetwrite-icon-slot sheetwrite-keys-remove",
          "×",
          `Remove ${text} from ${label}`,
        );
        remove.dataset.focus = `${action}:${index}:remove`;
        remove.addEventListener("click", () => this.remove_key(action, index));
        chip.append(change, remove);
      } else {
        chip.append(element("kbd", "sheetwrite-label", text));
      }
      keys_cell.append(chip);
    });
    if (keys.length === 0) keys_cell.append(element("span", "sheetwrite-keys-none", "None"));
    if (editable) {
      const add = button(
        "sheetwrite-button sheetwrite-keys-add",
        "Add keys",
        `Add keys for ${label}`,
      );
      add.dataset.variant = "ghost";
      add.dataset.focus = `${action}:add`;
      add.addEventListener("click", () => this.start_recording(action, null, add));
      keys_cell.append(add);
    }
    for (const reason of unreachable) {
      keys_cell.append(element("p", "sheetwrite-keys-warning", reason));
    }

    // Excel's default and Reset show only where the keys differ from it, so
    // an unchanged list does not repeat every binding twice.
    const defaults = table_part("td", "sheetwrite-keys-default", "cell");
    if (!editable) {
      defaults.textContent = "Set by your app";
    } else if (changed) {
      const text = element(
        "span",
        "",
        `Excel: ${defaultKeys(action).map(keysLabel).join(", ") || "None"}`,
      );
      text.dataset.default = "";
      const reset_button = button("sheetwrite-button", "Reset", `Reset ${label}`);
      reset_button.dataset.variant = "ghost";
      reset_button.dataset.focus = `${action}:reset`;
      reset_button.addEventListener("click", () => this.reset_action(action));
      defaults.append(text, reset_button);
    }

    row.append(name, keys_cell, defaults);
    return row;
  }

  private focus_slot(key: string | null): void {
    const target =
      (key === null ? null : this.rows.querySelector<HTMLElement>(`[data-focus="${key}"]`)) ??
      this.search;
    target.focus();
  }

  private say(message: string, undo = false): void {
    this.message.textContent = message;
    this.undo_button.hidden = !undo;
  }

  private start_recording(
    action: KeyboardAction,
    index: number | null,
    field: HTMLButtonElement,
  ): void {
    if (this.recording !== null) this.stop_recording(null);
    this.close_conflict();
    const label = commandLabel(action);
    this.recording = { action, index, field };
    field.textContent = "Press keys…";
    field.setAttribute("aria-label", `Recording keys for ${label}`);
    field.dataset.recording = "";
    field.focus();
    this.say(`Recording keys for ${label}. Press the new keys, or Escape to cancel.`);
  }

  /** Leave recording mode; the row shows its keys again and keeps the focus. */
  private stop_recording(message: string | null): void {
    const recording = this.recording;
    if (recording === null) return;
    this.recording = null;
    this.render();
    this.focus_slot(`${recording.action}:${recording.index ?? "add"}`);
    if (message !== null) this.say(message);
  }

  private readonly on_focusout = (event: FocusEvent): void => {
    // Focus left the field being recorded, as a click elsewhere moves it.
    if (this.recording !== null && event.target === this.recording.field) {
      const recording = this.recording;
      queueMicrotask(() => {
        if (this.recording === recording && document.activeElement !== recording.field) {
          this.stop_recording(null);
        }
      });
    }
  };

  private readonly on_keydown = (event: KeyboardEvent): void => {
    if (event.isComposing) return;
    if (this.recording !== null && event.target === this.recording.field) {
      this.record_key(event, this.recording);
    } else if (event.target === this.search) {
      this.search_key(event);
    } else if (
      this.conflict !== null &&
      event.key === "Escape" &&
      event.target instanceof Node &&
      this.prompt.contains(event.target)
    ) {
      event.preventDefault();
      event.stopPropagation();
      this.resolve_conflict(null);
    }
  };

  private record_key(event: KeyboardEvent, recording: Recording): void {
    // Tab leaves recording and moves on from the slot, so the keyboard is
    // never trapped; the browser moves focus after this handler.
    if (event.key === "Tab" && !event.ctrlKey && !event.metaKey && !event.altKey) {
      this.stop_recording(null);
      return;
    }
    // Every other key belongs to the recording, not to the browser or the dialog.
    event.preventDefault();
    event.stopPropagation();
    const { action, index, field } = recording;
    const label = commandLabel(action);
    if (
      event.key === "Escape" &&
      !event.ctrlKey &&
      !event.metaKey &&
      !event.altKey &&
      !event.shiftKey
    ) {
      this.stop_recording(`Stopped recording. ${label} keeps ${keys_list(action, this.bindings)}.`);
      return;
    }
    const read = readKeys(event);
    if (read.kind === "pending") {
      field.textContent = read.label;
      return;
    }
    const refused = refusedKeys(read.shortcut);
    if (refused !== null) {
      field.textContent = "Press keys…";
      this.say(refused);
      return;
    }
    const owner = ownerOf(
      this.bindings,
      read.shortcut,
      index === null ? undefined : { action, index },
    );
    if (owner?.action === action) {
      this.say(`${label} already uses ${keysLabel(read.shortcut)}.`);
      return;
    }
    if (owner !== null) {
      field.textContent = keysLabel(read.shortcut);
      this.ask_conflict({ action, index, shortcut: read.shortcut, owner });
      return;
    }
    this.assign(action, index, read.shortcut, "replace");
  }

  /** Keys pressed in the search box find their command; text-editing keys still edit. */
  private search_key(event: KeyboardEvent): void {
    // The list filters as the user types; Enter must not press Done, the default button.
    if (event.key === "Enter") {
      event.stopPropagation();
      return;
    }
    if (event.key === "Escape" && this.search.value !== "") {
      event.preventDefault();
      event.stopPropagation();
      this.search.value = "";
      this.query = "";
      this.pressed = null;
      this.render();
      return;
    }
    const function_key = /^F\d+$/.test(event.key);
    const mod = event.ctrlKey || event.metaKey;
    if (!mod && !event.altKey && !function_key) return;
    if (mod && !event.altKey && TEXT_EDITING_KEYS.test(event.key.toLowerCase())) return;
    const read = readKeys(event);
    if (read.kind === "pending") return;
    event.preventDefault();
    event.stopPropagation();
    this.pressed = read.shortcut;
    this.query = "";
    this.search.value = keysLabel(read.shortcut);
    this.render();
  }

  private ask_conflict(conflict: Conflict): void {
    this.recording = null;
    this.conflict = conflict;
    const keys = keysLabel(conflict.shortcut);
    const other = commandLabel(conflict.owner.action);
    const locked_owner = this.locked.has(conflict.owner.action);
    this.prompt_text.textContent = locked_owner
      ? `${keys} is assigned to ${other}, which your app keeps fixed.`
      : `${keys} is assigned to ${other}.`;
    const choices: HTMLButtonElement[] = [];
    if (!locked_owner && conflict.index !== null) {
      const swap = button("sheetwrite-button", "Swap");
      swap.dataset.variant = "primary";
      swap.title = `${other} takes ${keysLabel(keysOf(conflict.action, this.bindings)[conflict.index]!)}`;
      swap.addEventListener("click", () => this.resolve_conflict("swap"));
      choices.push(swap);
    }
    if (!locked_owner) {
      const replace = button("sheetwrite-button", "Replace");
      replace.title = `${other} loses ${keys}`;
      replace.addEventListener("click", () => this.resolve_conflict("replace"));
      choices.push(replace);
    }
    const cancel = button("sheetwrite-button", "Cancel");
    cancel.addEventListener("click", () => this.resolve_conflict(null));
    choices.push(cancel);
    this.prompt_buttons.replaceChildren(...choices);
    this.prompt.hidden = false;
    choices[0]!.focus();
  }

  private close_conflict(): Conflict | null {
    const conflict = this.conflict;
    this.conflict = null;
    this.prompt.hidden = true;
    this.prompt_buttons.replaceChildren();
    return conflict;
  }

  private resolve_conflict(resolution: "swap" | "replace" | null): void {
    const conflict = this.close_conflict();
    if (conflict === null) return;
    if (resolution === null) {
      this.render();
      this.focus_slot(`${conflict.action}:${conflict.index ?? "add"}`);
      this.say(
        `${commandLabel(conflict.action)} keeps ${keys_list(conflict.action, this.bindings)}.`,
      );
      return;
    }
    this.assign(conflict.action, conflict.index, conflict.shortcut, resolution, conflict.owner);
  }

  private assign(
    action: KeyboardAction,
    index: number | null,
    shortcut: KeyShortcut,
    resolution: "swap" | "replace",
    owner?: KeySlot,
  ): void {
    const next = assignKeys(this.bindings, action, index, shortcut, resolution);
    const label = commandLabel(action);
    let message = `${label} now uses ${keys_list(action, next)}.`;
    if (owner !== undefined) {
      const other = commandLabel(owner.action);
      message +=
        resolution === "swap"
          ? ` ${other} now uses ${keys_list(owner.action, next)}.`
          : ` ${other} no longer uses ${keysLabel(shortcut)}.`;
    }
    const slot = index ?? keysOf(action, next).length - 1;
    this.commit(next, message, `${action}:${slot}`);
  }

  private remove_key(action: KeyboardAction, index: number): void {
    const keys = [...keysOf(action, this.bindings)];
    const [removed] = keys.splice(index, 1);
    const label = commandLabel(action);
    const focus =
      keys.length === 0 ? `${action}:add` : `${action}:${Math.min(index, keys.length - 1)}`;
    this.commit(
      withKeys(this.bindings, action, keys),
      `${label} no longer uses ${removed === undefined ? "those keys" : keysLabel(removed)}.`,
      focus,
    );
  }

  private reset_action(action: KeyboardAction): void {
    const next: Partial<Record<KeyboardAction, unknown>> = { ...this.bindings };
    delete next[action];
    this.commit(
      normalizeBindings(next as KeyBindings),
      `${commandLabel(action)} is back to Excel's ${keys_list(action, {})}.`,
      `${action}:0`,
    );
  }

  private reset_all(): void {
    const next: Partial<Record<KeyboardAction, unknown>> = {};
    for (const action of this.locked) {
      if (this.bindings[action] !== undefined) next[action] = this.bindings[action];
    }
    const kept = normalizeBindings(next as KeyBindings);
    if (Object.keys(kept).length === Object.keys(this.bindings).length) {
      this.say("Every command already has Excel's keys.");
      return;
    }
    this.commit(kept, "Every command is back to Excel's keys.", null);
  }

  private async import_file(): Promise<void> {
    const file = this.file.files?.[0];
    if (file === undefined) return;
    const text = await file.text();
    this.file.value = "";
    const result = importBindings(text, this.bindings, this.locked, this.host.config());
    if ("error" in result) {
      this.say(result.error);
      return;
    }
    const count = Object.keys(result.bindings).length;
    this.commit(
      result.bindings,
      `Imported ${file.name}: ${count} ${count === 1 ? "command differs" : "commands differ"} from Excel's keys.`,
      null,
    );
  }

  private export_file(): void {
    const name = "keyboard-shortcuts.json";
    const link = element("a", "");
    link.href = `data:application/json;charset=utf-8,${encodeURIComponent(exportBindings(this.bindings))}`;
    link.download = name;
    link.hidden = true;
    this.body.append(link);
    link.click();
    link.remove();
    const count = Object.keys(this.bindings).length;
    this.say(`Exported ${count} changed ${count === 1 ? "command" : "commands"} as ${name}.`);
  }

  /**
   * Apply `next` as one change: the grid takes it at once and the host hears
   * of it once. A conflict the panel did not catch (a host's context-menu
   * shortcut) leaves everything as it was.
   */
  private commit(next: KeyBindings, message: string, focus: string | null, undoable = true): void {
    const config = this.host.config();
    const conflict = conflictIn(config, next);
    if (conflict !== null) {
      this.recording = null;
      this.render();
      this.say(conflict);
      return;
    }
    const previous = this.bindings;
    this.bindings = next;
    this.recording = null;
    this.host.grid.setConfig(withBindings(config, next));
    this.host.changed(next);
    this.undo_to = undoable ? previous : null;
    this.render();
    if (focus !== null) this.focus_slot(focus);
    this.say(message, undoable);
  }

  /**
   * Focus goes back where it came from. A ribbon rebuilt by the change has a
   * new button for the same command, which takes the focus instead.
   */
  private return_focus(): void {
    const opener = this.host.opener;
    if (
      opener instanceof HTMLElement &&
      opener.isConnected &&
      opener !== opener.ownerDocument.body
    ) {
      opener.focus();
      return;
    }
    const command = opener instanceof HTMLElement ? opener.dataset.command : undefined;
    const again =
      command === undefined
        ? undefined
        : [
            ...this.host.dialogs.host.querySelectorAll<HTMLElement>(`[data-command="${command}"]`),
          ].find((candidate) => candidate.closest("[hidden]") === null);
    if (again !== undefined) again.focus();
    else this.host.dialogs.returnFocus();
  }
}
