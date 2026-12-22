// The toolbar: the command registry on one row, with the ribbon's controls,
// glyphs, state and keyboard. Commands that do not fit move, in order, into a
// "More commands" popup, so every command stays reachable at any width.

import { BUILT_IN_COMMANDS, type BuiltInCommandName } from "../built-in-commands.js";
import { h } from "../dom.js";
import type { IconName } from "../icons/icon-names.js";
import { iconContentNode, iconNode } from "../icons/resolve.js";
import { listStep } from "../list-step.js";
import { onQueryCommandsChange } from "../query-commands.js";
import { Scope } from "../scope.js";
import { checkIconStyles, checkStylePart } from "../style-parts.js";
import type {
  CommandFlags,
  Grid,
  GridCommandName,
  IconOverrides,
  ToolbarActionName,
  ToolbarItem,
} from "../types/grid.js";
import {
  commandAvailable,
  commandGroups,
  shownTabs,
  type RibbonAvailability,
  type RibbonControlSpec,
} from "./command-spec.js";
import { createCommandContext, refreshControls } from "./command-surface.js";
import { contentWidth } from "./content-width.js";
import {
  chevron,
  isDisabled,
  renderControl,
  ribbonButton,
  type RibbonCommandStates,
  type RibbonContext,
  type RibbonControlView,
} from "./ribbon-controls.js";
import { registryTabs } from "./ribbon-model.js";
import { RibbonPopup } from "./ribbon-popup.js";

export interface CommandToolbarOptions {
  /** Accessible toolbar name. */
  readonly label: string;
  /** Extra class names for the owner's placement and theme hooks. */
  readonly className: string;
  /** A custom item list; when absent, every command `flags` shows, in ribbon order. */
  readonly items?: readonly ToolbarItem[];
  readonly flags: CommandFlags;
  readonly icons?: IconOverrides;
  /** Where keyboard focus goes back to; defaults to focusing the host. */
  readonly focusGrid?: () => void;
}

/**
 * Toolbar actions whose command sits inside a registry menu or split button.
 * A custom toolbar that names one gets a one-click button that runs the action
 * directly; `command` names the registry command that lends the button its
 * availability. Every other `ToolbarActionName` is the id of a registry command.
 */
interface OneClickAction {
  readonly command: string;
  readonly label: string;
  readonly icon: IconName;
  readonly run: (grid: Grid) => unknown;
}

/** A one-click button for the built-in command `name`, available as `command` is. */
function one_click(command: string, name: BuiltInCommandName, icon: IconName): OneClickAction {
  const { label, run } = BUILT_IN_COMMANDS[name];
  return { command, label, icon, run: (grid) => run(grid.actions) };
}

const ONE_CLICK_ACTIONS: Partial<Record<ToolbarActionName, OneClickAction>> = {
  border: {
    command: "border",
    label: "Border",
    icon: "border",
    run: (grid) => grid.actions.toggleBorder(),
  },
  clearFormat: {
    command: "clear",
    label: "Clear Formats",
    icon: "clearFormat",
    run: (grid) => grid.actions.clearFormat(),
  },
  merge: one_click("mergeAndCenter", "merge", "merge"),
  unmerge: one_click("mergeAndCenter", "unmerge", "unmerge"),
};

type ToolbarEntry =
  | { readonly kind: "separator" }
  | { readonly kind: "command"; readonly spec: RibbonControlSpec; readonly item?: ToolbarItem }
  | {
      readonly kind: "custom";
      readonly item: ToolbarItem;
      readonly onClick: (grid: Grid) => void;
      readonly spec?: RibbonControlSpec;
    };

function registry_command(id: string): RibbonControlSpec | undefined {
  return commandGroups(registryTabs())
    .flat()
    .find((spec) => spec.id === id);
}

function default_entries(flags: CommandFlags): ToolbarEntry[] {
  const entries: ToolbarEntry[] = [];
  for (const group of commandGroups(shownTabs(registryTabs(), flags))) {
    if (entries.length > 0) entries.push({ kind: "separator" });
    for (const spec of group) entries.push({ kind: "command", spec });
  }

  return entries;
}

function custom_entries(items: readonly ToolbarItem[]): ToolbarEntry[] {
  const entries: ToolbarEntry[] = [];
  const placed = new Set<string>();
  for (const item of items) {
    if (item.action === "separator") {
      entries.push({ kind: "separator" });
      continue;
    }

    const one_click = item.action === undefined ? undefined : ONE_CLICK_ACTIONS[item.action];
    const spec =
      item.action === undefined ? undefined : registry_command(one_click?.command ?? item.action);
    const on_click = item.onClick ?? one_click?.run;
    if (on_click !== undefined) {
      // A one-click action keeps its own name and glyph unless the item overrides them.
      const named =
        one_click === undefined ? item : { ...item, title: item.title ?? one_click.label };
      const shown =
        spec !== undefined && one_click !== undefined && spec.kind !== "zoom"
          ? { ...spec, icon: one_click.icon }
          : spec;
      entries.push(
        shown === undefined
          ? { kind: "custom", item: named, onClick: on_click }
          : { kind: "custom", item: named, onClick: on_click, spec: shown },
      );
      continue;
    }

    if (spec === undefined || placed.has(spec.id)) continue;
    placed.add(spec.id);
    entries.push({ kind: "command", spec, item });
  }

  return entries;
}

/** Item `title` and `icon` replace the command's label and glyph in this toolbar only. */
function with_item_overrides(
  spec: RibbonControlSpec,
  item: ToolbarItem | undefined,
  context: RibbonContext,
): [RibbonControlSpec, RibbonContext] {
  if (item === undefined || spec.kind === "zoom") return [spec, context];

  const labelled = item.title === undefined ? spec : { ...spec, label: item.title };
  if (item.icon === undefined || !("icon" in spec)) return [labelled, context];

  return [labelled, { ...context, icons: { ...context.icons, [spec.icon]: item.icon } }];
}

/** A host callback button, in the same look as the commands around it. */
function render_custom(
  entry: Extract<ToolbarEntry, { kind: "custom" }>,
  context: RibbonContext,
): RibbonControlView {
  const { item, onClick: on_click, spec } = entry;
  const label = item.title ?? (spec !== undefined && "label" in spec ? spec.label : "");
  const button = ribbonButton();
  button.dataset.command = item.action ?? spec?.id ?? "custom";
  if (label !== "") {
    button.title = label;
    button.setAttribute("aria-label", label);
  }

  const glyph = h("span", "sheetwrite-icon-slot");
  if (item.icon !== undefined) glyph.appendChild(iconContentNode(item.icon));
  else if (spec !== undefined && "icon" in spec)
    glyph.appendChild(iconNode(spec.icon, context.icons));
  button.appendChild(glyph);

  button.addEventListener("click", () =>
    context.run(`custom:${label || spec?.id || "item"}`, () => on_click(context.grid), button),
  );

  const availability: RibbonAvailability =
    spec !== undefined && "availability" in spec ? spec.availability : "view";
  return {
    element: button,
    refresh({ state }) {
      // A pending callback keeps its button disabled until the feedback settles.
      button.disabled =
        isDisabled(availability, state) || button.getAttribute("aria-busy") === "true";
    },
  };
}

function separator(): HTMLElement {
  return h("span", {
    class: "sheetwrite-separator",
    role: "separator",
    "aria-orientation": "vertical",
  });
}

export class CommandToolbar {
  readonly element: HTMLDivElement;

  private readonly grid: Grid;
  private readonly popup: RibbonPopup;
  private readonly context: RibbonContext;
  private readonly row: HTMLDivElement;
  private readonly more: HTMLButtonElement;
  private readonly items: HTMLElement[] = [];
  private readonly controls: RibbonControlView[] = [];
  /** Commands with an `available` check, by their row element. */
  private readonly gated = new Map<HTMLElement, RibbonControlSpec>();
  /** Row elements of gated commands the grid cannot run now; fit keeps them hidden. */
  private readonly unavailable = new Set<HTMLElement>();
  /** The toolbar's listeners, observer and pending fit frame; `destroy` closes it. */
  private readonly lifetime = new Scope();
  /** Index of the first item moved to the overflow; `items.length` when all fit. */
  private overflow_start: number;
  private fit_frame = 0;
  private fitted_width = -1;
  /** The row's `contentWidth` after the last fit. */
  private fitted_content = -1;

  constructor(host: HTMLElement, grid: Grid, options: CommandToolbarOptions) {
    this.grid = grid;
    this.popup = new RibbonPopup(host);
    this.context = createCommandContext({
      grid,
      popup: this.popup,
      focusGrid: options.focusGrid ?? (() => host.focus()),
      ...(options.icons === undefined ? {} : { icons: options.icons }),
      feedbackScope: "toolbar",
    });

    // A dense token scope: every control inside derives from its inputs.
    this.element = h("div", {
      class: `sheetwrite-scope sheetwrite-command-toolbar ${options.className}`,
      "data-density": "compact",
      role: "toolbar",
      "aria-label": options.label,
    });

    this.row = h("div", "sheetwrite-command-toolbar-row");
    const entries =
      options.items === undefined ? default_entries(options.flags) : custom_entries(options.items);
    for (const entry of entries) this.row.appendChild(this.render_entry(entry));
    this.overflow_start = this.items.length;

    this.more = ribbonButton("sheetwrite-ribbon-button sheetwrite-command-toolbar-more");
    this.more.title = "More commands";
    this.more.setAttribute("aria-label", "More commands");
    this.more.setAttribute("aria-haspopup", "true");
    this.more.setAttribute("aria-expanded", "false");
    this.more.hidden = true;
    this.more.appendChild(chevron());
    this.more.addEventListener("click", (event) => this.open_overflow(event.detail === 0));

    this.element.append(this.row, this.more);
    this.element.addEventListener("keydown", this.on_keydown);
    host.appendChild(this.element);
    checkStylePart(this.element, "ribbon", "The toolbar");
    checkIconStyles(this.element, "The toolbar");
    this.lifetime.add(() => this.element.remove());
    this.lifetime.add(() => this.popup.destroy());

    this.refresh((command) => grid.getCommandState(command));
    this.lifetime.add(
      grid.on("command-state-change", (event) =>
        this.refresh((command: GridCommandName) => event.states[command]),
      ),
    );
    // A query session connects after the grid exists, and its commands appear then.
    this.lifetime.add(
      onQueryCommandsChange(grid, () => this.refresh((command) => grid.getCommandState(command))),
    );
    // Some commands depend on the document, such as Edit Links on its links.
    this.lifetime.add(
      grid.on("change", () => this.refresh((command) => grid.getCommandState(command))),
    );
    // Absent in some test environments. The row then fits only at mount and
    // when command availability changes, not on resize. It watches the items
    // too: their widths can change at the same row width (see
    // content-width.ts). A fit would close an open popup, which may have items
    // on loan, so a change seen while one is open waits for it to close.
    if (typeof ResizeObserver === "function") {
      const refit = (): void => {
        if (contentWidth(this.row) !== this.fitted_content) {
          if (this.popup.top() === undefined) this.fitted_width = -1;
          else this.popup.whenAllClosed(refit);
        }
        this.schedule_fit();
      };
      const resize_observer = new ResizeObserver(refit);
      resize_observer.observe(this.element);
      for (const item of this.items) resize_observer.observe(item);
      this.lifetime.add(() => resize_observer.disconnect());
    }
    this.lifetime.add(() => cancelAnimationFrame(this.fit_frame));
    this.schedule_fit();
  }

  destroy(): void {
    this.lifetime.close();
  }

  private render_entry(entry: ToolbarEntry): HTMLElement {
    let element: HTMLElement;
    if (entry.kind === "separator") {
      element = separator();
    } else {
      const view =
        entry.kind === "custom"
          ? render_custom(entry, this.context)
          : renderControl(...with_item_overrides(entry.spec, entry.item, this.context));
      this.controls.push(view);
      element = view.element;
      if (entry.kind === "command" && entry.spec.available !== undefined) {
        this.gated.set(element, entry.spec);
      }
    }

    this.items.push(element);
    return element;
  }

  private refresh(state: RibbonCommandStates): void {
    let changed = false;
    for (const [element, spec] of this.gated) {
      const hidden = !commandAvailable(spec, this.grid);
      if (this.unavailable.has(element) === hidden) continue;
      // Hidden at once, so an unavailable command never shows for a frame;
      // the fit below places a newly available one.
      if (hidden) {
        this.unavailable.add(element);
        element.hidden = true;
      } else {
        this.unavailable.delete(element);
      }
      changed = true;
    }
    // Fit now rather than on the next frame, so the row the browser paints
    // first has no separator an unavailable command leaves behind.
    if (changed) {
      this.fitted_width = -1;
      this.fit();
    }

    refreshControls(this.controls, this.grid, state);
  }

  /** Resize bursts arrive many times a frame; fit at most once per frame. */
  private schedule_fit(): void {
    if (this.fit_frame !== 0 || this.lifetime.closed) return;

    this.fit_frame = requestAnimationFrame(() => {
      this.fit_frame = 0;
      this.fit();
    });
  }

  /** Hide trailing items until the row fits; the More button then lists them. */
  private fit(): void {
    const width = this.element.clientWidth;
    // ResizeObserver can deliver another fit after the overflow has opened.
    // Its borrowed controls must stay in the popup when the width is unchanged.
    if (width === this.fitted_width) return;
    this.fitted_width = width;
    this.popup.closeAll(false);
    this.show_available();
    this.more.hidden = true;

    // Every item is measured before any is hidden: a read after each change
    // would lay the page out once per item.
    const boxes = this.items.map((item) => item.getBoundingClientRect());
    this.overflow_start = this.first_overflowing(boxes);
    if (this.overflow_start < this.items.length) {
      // The More button takes room from the row, so the row is read again with it.
      this.more.hidden = false;
      this.overflow_start = this.first_overflowing(boxes);
      this.hide_overflow();
    }

    // As `contentWidth` reads it later: the summed widths of the items shown.
    this.fitted_content = 0;
    for (const [index, box] of boxes.entries()) {
      if (this.items[index]?.hidden === false) this.fitted_content += box.width;
    }
  }

  /**
   * Index of the first item that ends past the row's width; `items.length`
   * when all fit. The items keep their size and start at the row's start, so
   * hiding the ones after an item does not move it. An item's end is its
   * distance from the first one's start, in either direction of writing. A
   * scaled or zoomed host scales the boxes but not `clientWidth`, so the ends
   * are taken back to the row's own pixels.
   */
  private first_overflowing(boxes: readonly DOMRectReadOnly[]): number {
    const room = this.row.clientWidth;
    const scale = this.row.getBoundingClientRect().width / this.row.offsetWidth;
    let first: DOMRectReadOnly | null = null;
    for (const [index, box] of boxes.entries()) {
      if (box.width === 0) continue;

      first ??= box;
      const end = Math.max(first.right, box.right) - Math.min(first.left, box.left);
      // `clientWidth` is a whole number, so a part of a pixel past it still fits.
      if (Math.round(end / scale) > room) return index;
    }

    return boxes.length;
  }

  /** Hide the items from `overflow_start` on. */
  private hide_overflow(): void {
    for (const item of this.items.slice(this.overflow_start)) item.hidden = true;

    // A separator never ends the visible row; skip unavailable commands to find it.
    let end = this.overflow_start - 1;
    while (end >= 0 && this.items[end]?.hidden === true) end -= 1;
    const last = this.items[end];
    if (last?.getAttribute("role") === "separator") last.hidden = true;
  }

  /**
   * Show every item but the unavailable commands, and drop the separators
   * they leave without a command on both sides.
   */
  private show_available(): void {
    let separator: HTMLElement | null = null;
    let command_shown = false;
    for (const item of this.items) {
      item.hidden = this.unavailable.has(item);
      if (item.hidden) continue;

      if (item.getAttribute("role") !== "separator") {
        separator = null;
        command_shown = true;
      } else if (!command_shown || separator !== null) {
        item.hidden = true;
      } else {
        separator = item;
      }
    }
    if (separator !== null) separator.hidden = true;
  }

  /** Lend the hidden items' live controls to a popup, then put them back. */
  private open_overflow(keyboard: boolean): void {
    if (this.popup.isOpen(this.more)) {
      this.popup.closeFrom(this.more, keyboard);
      return;
    }

    const lent = this.items
      .slice(this.overflow_start)
      .filter((item) => item.getAttribute("role") !== "separator" && !this.unavailable.has(item));
    const surface = h("div", "sheetwrite-command-toolbar-overflow");
    for (const item of lent) {
      item.hidden = false;
      surface.appendChild(item);
    }

    this.popup.open(this.more, surface, {
      role: "group",
      label: "More commands",
      focus: keyboard,
      onClose: () => {
        // Hidden items are a suffix of the row, so appending restores the order.
        for (const item of this.items.slice(this.overflow_start)) {
          item.hidden = true;
          this.row.appendChild(item);
        }
      },
    });
  }

  private readonly on_keydown = (event: KeyboardEvent): void => {
    // Plain keys stop here and Ctrl/Cmd shortcuts reach the grid, as in
    // `Ribbon.on_keydown`.
    if (!event.ctrlKey && !event.metaKey) event.stopPropagation();
    if (event.key === "Escape") {
      event.preventDefault();
      this.context.focusGrid();
      return;
    }

    // Text boxes keep arrows and Home/End for the caret.
    const focused = document.activeElement;
    if (focused instanceof HTMLInputElement || !(focused instanceof HTMLElement)) return;

    const stops = [...this.element.querySelectorAll<HTMLElement>("button, input")].filter(
      (stop) =>
        stop.closest("[hidden]") === null && !stop.matches(":disabled") && stop.tabIndex !== -1,
    );
    const current = stops.indexOf(focused);
    if (current === -1) return;

    const next = listStep(event.key, current, stops.length, {
      wrap: false,
      orientation: "horizontal",
    });
    if (next === null) return;

    event.preventDefault();
    stops[next]?.focus();
  };
}
