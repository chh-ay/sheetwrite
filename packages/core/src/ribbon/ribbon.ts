// Excel-style ribbon: a tab row over one panel of labeled groups, in a full
// or a compact (one row) layout. Both layouts render the same live controls
// from the command registry. It reads only the public Grid API, so the grid's
// built-in chrome and the composable shell mount the same class. Owners place
// the element; the ribbon never positions itself.

import { h } from "../dom.js";
import { dialogHostOf } from "../grid-dialogs.js";
import { listStep } from "../list-step.js";
import { menuRow } from "../menu.js";
import { onQueryCommandsChange } from "../query-commands.js";
import { Scope } from "../scope.js";
import { checkIconStyles, checkStylePart } from "../style-parts.js";
import type { CommandFlags, Grid, IconOverrides, RibbonConfig, RibbonMode } from "../types/grid.js";
import {
  commandAvailable,
  shownTabs,
  tabAvailable,
  type RibbonControlSpec,
  type RibbonGroupSpec,
  type RibbonTabSpec,
} from "./command-spec.js";
import { createCommandContext, refreshControls } from "./command-surface.js";
import { contentWidth } from "./content-width.js";
import type { KeyTipRibbon, KeyTips } from "./key-tips.js";
import {
  buttonLabel,
  chevron,
  iconSlot,
  renderControl,
  ribbonButton,
  twoLineLabel,
  type RibbonCommandStates,
  type RibbonContext,
  type RibbonControlView,
} from "./ribbon-controls.js";
import {
  fitRibbon,
  ribbonFitSteps,
  type RibbonFitGroup,
  type RibbonFitStep,
} from "./ribbon-fit.js";
import { assertRibbonConfig, ribbonIsCompact } from "./ribbon-metrics.js";
import { registryTabs } from "./ribbon-model.js";
import { RibbonPopup } from "./ribbon-popup.js";

/** Pointers no finer than a finger: a touch screen. */
const TOUCH_SCREEN = "(pointer: coarse)";

export interface RibbonMountOptions extends RibbonConfig {
  /**
   * Called when the ribbon's height changes: after it is minimized to its tab
   * row or expanded again, after it switches between full and compact, and
   * when its text size or density changes it.
   */
  readonly onHeightChange: (height: number) => void;
  /** Where keyboard focus goes back to; defaults to focusing the host. */
  readonly focusGrid?: () => void;
  /** Host glyph overrides, as `GridConfig.icons`. */
  readonly icons?: IconOverrides;
  /** `GridConfig` switches that choose commands; defaults show every command but Export and Keyboard Shortcuts. */
  readonly flags?: CommandFlags;
}

interface GroupView {
  readonly spec: RibbonGroupSpec;
  readonly element: HTMLElement;
  readonly body: HTMLElement;
  readonly controls: readonly {
    readonly spec: RibbonControlSpec;
    readonly view: RibbonControlView;
  }[];
}

/** One tab's DOM, built the first time the tab is shown. */
interface PanelView {
  readonly element: HTMLElement;
  readonly groups: ReadonlyMap<string, GroupView>;
  readonly controls: readonly RibbonControlView[];
  readonly fitSteps: readonly RibbonFitStep[];
  /** Shown when even collapsed groups do not fit: the last groups fold into it. */
  readonly more: HTMLButtonElement;
}

let ribbon_serial = 0;

export class Ribbon {
  readonly element: HTMLDivElement;

  private readonly grid: Grid;
  private readonly options: RibbonMountOptions;
  private readonly context: RibbonContext;
  private readonly popup: RibbonPopup;
  private readonly tabs: HTMLButtonElement[] = [];
  private readonly tab_specs: readonly RibbonTabSpec[];
  private readonly panels: (PanelView | undefined)[] = [];
  private readonly tab_list: HTMLDivElement;
  /** Opens a menu of the tabs that do not fit in the tab row; hidden while they all fit. */
  private readonly more_tabs_button: HTMLButtonElement;
  private readonly minimize_button: HTMLButtonElement;
  private readonly mode_button: HTMLButtonElement;
  /** The compact ribbon's gear, which opens the Keyboard shortcuts panel; only with `keyboardSettings`. */
  private readonly settings_button: HTMLButtonElement | null = null;
  private readonly id: number;
  /** The ribbon's listeners, observer and pending fit frame; `destroy` closes it. */
  private readonly lifetime = new Scope();
  private active_tab = 0;
  private minimized = false;
  private mode: RibbonMode;
  private compact = false;
  private fit_frame = 0;
  private fitted_width = -1;
  /** The active panel's `contentWidth` after its last fit. */
  private fitted_content = -1;
  /** Watches the ribbon, its tabs and its groups (see content-width.ts). */
  private readonly resize_observer: ResizeObserver | null = null;
  /** The height last passed to `onHeightChange`. */
  private reported_height = -1;
  /** Excel's KeyTips, loaded on the first chord (key-tips.ts). */
  private key_tips: Promise<KeyTips> | null = null;
  /** Whether the keys down since the last keydown are the KeyTips chord alone. */
  private key_tip_chord = false;
  /** Where the chord counts: the ribbon's host and the grid's root. */
  private readonly chord_scopes: readonly HTMLElement[];
  /** Whether the KeyTips expanded a minimized ribbon, which collapses again after them. */
  private expanded_for_key_tips = false;
  /** Keys typed after the chord while key-tips.ts loads; null while none is loading. */
  private key_tip_queue: string[] | null = null;
  /** Where the ribbon and its popups mount. */
  private readonly host: HTMLElement;

  constructor(host: HTMLElement, grid: Grid, options: RibbonMountOptions) {
    ribbon_serial += 1;
    this.id = ribbon_serial;
    this.grid = grid;
    this.host = host;
    this.options = options;
    assertRibbonConfig(options);
    this.mode = options.mode ?? "full";
    this.tab_specs = shownTabs(registryTabs(), options.flags ?? {});

    this.popup = new RibbonPopup(host, options.icons);
    this.context = createCommandContext({
      grid,
      popup: this.popup,
      focusGrid: options.focusGrid ?? (() => host.focus()),
      ...(options.icons === undefined ? {} : { icons: options.icons }),
      feedbackScope: "ribbon",
    });

    // A dense token scope: every control inside derives from its inputs.
    this.element = h("div", {
      class: "sheetwrite-scope sheetwrite-ribbon",
      "data-density": "compact",
      role: "region",
      "aria-label": "Ribbon",
    });

    // The tab row holds the tablist and, beside it, the layout buttons: a
    // tablist may own only tabs, or screen readers miscount the tabs. It is a
    // token scope of its own: it sets the header colours as inputs.
    const tab_row = h("div", "sheetwrite-scope sheetwrite-ribbon-tabs");
    this.tab_list = h("div", {
      class: "sheetwrite-ribbon-tablist",
      role: "tablist",
      "aria-label": "Ribbon tabs",
    });
    this.tab_specs.forEach((tab, index) => this.tab_list.appendChild(this.create_tab(tab, index)));

    this.more_tabs_button = ribbonButton("sheetwrite-ribbon-more-tabs");
    this.more_tabs_button.title = "More tabs";
    this.more_tabs_button.setAttribute("aria-label", "More tabs");
    this.more_tabs_button.setAttribute("aria-haspopup", "menu");
    this.more_tabs_button.setAttribute("aria-expanded", "false");
    this.more_tabs_button.hidden = true;
    this.more_tabs_button.appendChild(chevron());
    this.more_tabs_button.addEventListener("click", (event) =>
      this.open_more_tabs(event.detail === 0),
    );

    this.mode_button = ribbonButton("sheetwrite-ribbon-mode");
    this.mode_button.append(buttonLabel("Compact"));
    this.mode_button.setAttribute("aria-label", "Compact ribbon");
    this.mode_button.title = "Switch between the full and compact ribbon";
    this.mode_button.addEventListener("click", () => {
      this.mode = this.compact ? "full" : "compact";
      this.fit();
    });

    // A chevron alone, so the button is a concentric square; it points up
    // while the panel shows.
    this.minimize_button = ribbonButton("sheetwrite-ribbon-minimize");
    this.minimize_button.appendChild(chevron());
    this.minimize_button.addEventListener("click", () => this.set_minimized(!this.minimized));

    // A one-row ribbon has no room for File › Options, so a gear opens the
    // Keyboard shortcuts panel there.
    if (options.flags?.keyboardSettings) {
      const settings = ribbonButton("sheetwrite-ribbon-settings");
      settings.dataset.command = "keyboardShortcuts";
      settings.title = "Settings: keyboard shortcuts";
      settings.setAttribute("aria-label", "Keyboard shortcuts");
      // An icon never stands alone: the gear shows its name beside it.
      settings.append(iconSlot("settings", options.icons), buttonLabel("Shortcuts"));
      settings.addEventListener("click", () => grid.openKeyboardSettings());
      this.settings_button = settings;
    }

    tab_row.append(
      this.tab_list,
      this.more_tabs_button,
      ...(this.settings_button ? [this.settings_button] : []),
    );
    tab_row.append(this.mode_button, this.minimize_button);
    this.element.appendChild(tab_row);
    this.element.addEventListener("keydown", this.on_keydown);
    // The chord counts from the grid too; in the shell the grid is not in `host`.
    const grid_root = dialogHostOf(grid)?.host;
    this.chord_scopes = [...new Set(grid_root === undefined ? [host] : [host, grid_root])];
    for (const scope of this.chord_scopes) {
      scope.addEventListener("keydown", this.on_chord_down, {
        capture: true,
        signal: this.lifetime.signal,
      });
    }
    host.appendChild(this.element);
    checkStylePart(this.element, "ribbon", "The ribbon");
    this.lifetime.add(() => this.element.remove());
    this.lifetime.add(() => this.popup.destroy());
    this.lifetime.add(() => this.arm_chord(false));
    this.lifetime.add(() => void this.key_tips?.then((key_tips) => key_tips.end(false)));

    this.lifetime.add(
      grid.on("command-state-change", (event) => this.refresh((command) => event.states[command])),
    );
    // A query session connects after the grid exists, and its commands appear then.
    this.lifetime.add(
      onQueryCommandsChange(grid, () => this.refresh((command) => grid.getCommandState(command))),
    );
    // Some commands depend on the document, such as Edit Links on its links.
    this.lifetime.add(grid.on("change", () => this.update_availability()));
    // Chart Design shows while a chart is selected.
    this.lifetime.add(grid.on("chart-select", () => this.update_availability()));
    // Absent in some test environments. The ribbon then fits its groups and
    // reports its height only when it changes itself (a tab picked, the layout
    // switched), not on resize.
    if (typeof ResizeObserver === "function") {
      const resize_observer = new ResizeObserver(() => {
        this.report_height();
        this.refit();
      });
      resize_observer.observe(this.element);
      for (const tab of this.tabs) resize_observer.observe(tab);
      this.resize_observer = resize_observer;
      this.lifetime.add(() => resize_observer.disconnect());
    }
    this.lifetime.add(() => cancelAnimationFrame(this.fit_frame));

    this.update_minimize_button();
    this.update_layout();
    this.update_availability();
    this.select_tab(this.opening_tab(), false);
  }

  /**
   * Height the owner reserves above the grid: the ribbon's own box, which
   * ribbon.css sizes from the chrome's control height.
   */
  get height(): number {
    return this.element.getBoundingClientRect().height;
  }

  destroy(): void {
    this.lifetime.close();
  }

  private create_tab(spec: RibbonTabSpec, index: number): HTMLButtonElement {
    const tab = ribbonButton("sheetwrite-ribbon-tab");
    tab.id = `sheetwrite-ribbon-${this.id}-tab-${index}`;
    tab.append(buttonLabel(spec.label));
    tab.dataset.keyTip = spec.keyTip;
    if (spec.shortLabel !== undefined) {
      // The row may show the short name; the tab keeps its full name for assistive tech.
      tab.dataset.label = spec.label;
      tab.dataset.short = spec.shortLabel;
      tab.setAttribute("aria-label", spec.label);
    }
    // A contextual tab (contextual-tabs.ts) names itself in the accent colour, as Excel's do.
    if (spec.contextual !== undefined) tab.dataset.contextual = "";
    tab.setAttribute("role", "tab");
    tab.addEventListener("click", () => {
      if (this.minimized) this.set_minimized(false);
      this.select_tab(index, false);
    });
    // Excel's shortcut for hiding the panel: double-click any tab.
    tab.addEventListener("dblclick", () => this.set_minimized(!this.minimized));
    this.tabs.push(tab);
    return tab;
  }

  private select_tab(index: number, focus: boolean): void {
    this.popup.closeAll(false);
    this.active_tab = index;
    this.tabs.forEach((tab, tab_index) => {
      const selected = tab_index === index;
      tab.setAttribute("aria-selected", String(selected));
      // Roving tabindex: Tab reaches the tab row once, arrows move within it.
      tab.tabIndex = selected ? 0 : -1;
    });

    const panel = this.panel_at(index);
    for (const [panel_index, view] of this.panels.entries()) {
      if (view !== undefined) view.element.hidden = panel_index !== index || this.minimized;
    }
    this.refresh_panel(panel, (command) => this.grid.getCommandState(command));
    this.fitted_width = -1;
    // A following key can open a menu before the next animation frame.
    this.fit();
    // After the fit, which shows the selected tab if it was in the More tabs menu.
    if (focus) this.tabs[index]?.focus();
  }

  /** Build a tab's panel on first use; most sessions never open most tabs. */
  private panel_at(index: number): PanelView {
    const existing = this.panels[index];
    if (existing !== undefined) return existing;

    const spec = this.tab_specs[index];
    if (spec === undefined) throw new RangeError(`No ribbon tab ${index}`);
    const element = h("div", {
      class: "sheetwrite-ribbon-panel",
      id: `sheetwrite-ribbon-${this.id}-panel-${index}`,
      role: "tabpanel",
      "aria-labelledby": `sheetwrite-ribbon-${this.id}-tab-${index}`,
    });
    this.tabs[index]?.setAttribute("aria-controls", element.id);

    const groups = new Map<string, GroupView>();
    const controls: RibbonControlView[] = [];
    // More takes its letter last, so the groups keep the first letters of their names.
    const group_tips = collapsed_key_tips([...spec.groups.map((group) => group.label), "More"]);
    const more_tip = group_tips.pop();
    spec.groups.forEach((group, group_index) => {
      const view = this.create_group(group, controls, group_tips[group_index]);
      groups.set(group.id, view);
      element.appendChild(view.element);
      this.resize_observer?.observe(view.element);
    });
    for (const group of groups.values()) this.show_available(group);

    const reduce_order: RibbonFitGroup[] = [];
    for (const id of spec.reduceOrder) {
      const group = groups.get(id);
      if (group !== undefined) reduce_order.push({ id, shrinks: group.spec.layout === "flow" });
    }

    const more = ribbonButton();
    more.classList.add("sheetwrite-ribbon-group-button", "sheetwrite-ribbon-more-groups");
    more.setAttribute("aria-label", "More groups");
    more.setAttribute("aria-haspopup", "true");
    more.setAttribute("aria-expanded", "false");
    more.hidden = true;
    more.append(buttonLabel("More"), chevron());
    if (more_tip !== undefined) more.dataset.keyTip = more_tip;
    element.appendChild(more);

    const panel = { element, groups, controls, fitSteps: ribbonFitSteps(reduce_order), more };
    more.addEventListener("click", (event) => this.open_more_groups(panel, event.detail === 0));
    this.panels[index] = panel;
    this.element.appendChild(element);
    checkIconStyles(element, "The ribbon");
    return panel;
  }

  private create_group(
    spec: RibbonGroupSpec,
    controls: RibbonControlView[],
    key_tip: string | undefined,
  ): GroupView {
    const group_controls: { spec: RibbonControlSpec; view: RibbonControlView }[] = [];
    const element = h("div", {
      class: "sheetwrite-ribbon-group",
      "data-size": "large",
      role: "group",
      "aria-label": spec.label,
    });

    const body = h("div", {
      class: "sheetwrite-ribbon-group-body",
      "data-layout": spec.layout,
    });
    const rows = spec.layout === "rows" ? spec.rows : [spec.controls];
    for (const row of rows) {
      const line = spec.layout === "rows" ? h("div", "sheetwrite-ribbon-row") : body;
      if (line !== body) body.append(line);
      for (const control of row) {
        const view = renderControl(control, this.context);
        controls.push(view);
        group_controls.push({ spec: control, view });
        line.appendChild(view.element);
      }
    }

    // Shown only while collapsed: opens the whole group in a popup.
    const collapsed = ribbonButton();
    collapsed.classList.add("sheetwrite-ribbon-group-button");
    collapsed.dataset.large = "";
    // The shown name may break over two lines; the accessible name stays whole.
    collapsed.setAttribute("aria-label", spec.label);
    collapsed.setAttribute("aria-haspopup", "true");
    collapsed.setAttribute("aria-expanded", "false");
    if (key_tip !== undefined) collapsed.dataset.keyTip = key_tip;
    // At most two lines in the full ribbon; the compact ribbon shows one.
    collapsed.append(
      iconSlot(spec.icon, this.options.icons),
      buttonLabel(twoLineLabel(spec.label)),
      chevron(),
    );
    collapsed.addEventListener("click", (event) =>
      this.open_collapsed(collapsed, body, spec, event.detail === 0),
    );

    const label = h(
      "div",
      { class: "sheetwrite-ribbon-group-label", "aria-hidden": "true" },
      spec.label,
    );
    element.append(body, collapsed, label);
    return { spec, element, body, controls: group_controls };
  }

  /** Lend the group's live controls to a popup, then put them back. */
  private open_collapsed(
    trigger: HTMLButtonElement,
    body: HTMLElement,
    spec: RibbonGroupSpec,
    keyboard: boolean,
  ): void {
    if (this.popup.isOpen(trigger)) {
      this.popup.closeFrom(trigger, keyboard);
      return;
    }
    const surface = h("div", "sheetwrite-ribbon-group-popup", body);
    this.popup.open(trigger, surface, {
      role: "group",
      label: spec.label,
      focus: keyboard,
      sheet: spec.label,
      onClose: () => trigger.before(body),
    });
  }

  private refresh(states: RibbonCommandStates): void {
    this.update_availability();
    const panel = this.panels[this.active_tab];
    if (panel !== undefined && !this.minimized) this.refresh_panel(panel, states);
  }

  /**
   * Hide the commands the grid cannot run now (see `available`), and the
   * groups and tabs they leave empty. A tab that disappears while selected
   * hands the selection to the first tab still shown.
   */
  private update_availability(): void {
    let changed = false;
    this.tab_specs.forEach((spec, index) => {
      const tab = this.tabs[index];
      const hidden = !tabAvailable(spec, this.grid);
      if (tab === undefined || tab.hidden === hidden) return;
      tab.hidden = hidden;
      changed = true;
    });
    for (const panel of this.panels) {
      for (const group of panel?.groups.values() ?? [])
        changed = this.show_available(group) || changed;
    }
    if (!changed) return;

    if (this.tabs[this.active_tab]?.hidden === true) this.select_tab(this.opening_tab(), false);
    this.fitted_width = -1;
    this.schedule_fit();
  }

  /** Show a group's available controls, and the group while it has any; true on change. */
  private show_available(group: GroupView): boolean {
    let changed = false;
    let shown = 0;
    for (const { spec, view } of group.controls) {
      const hidden = !commandAvailable(spec, this.grid);
      if (!hidden) shown += 1;
      if (view.element.hidden === hidden) continue;
      view.element.hidden = hidden;
      changed = true;
    }
    const hidden = shown === 0;
    if (group.element.hidden !== hidden) {
      group.element.hidden = hidden;
      changed = true;
    }
    return changed;
  }

  /** Home while it shows, as in Excel, where File comes first but the ribbon opens on Home; else the first tab shown. */
  private opening_tab(): number {
    const shown = (index: number) => this.tabs[index]?.hidden === false;
    const home = this.tab_specs.findIndex(
      (spec, index) => spec.opensFirst === true && shown(index),
    );
    if (home !== -1) return home;
    return Math.max(
      0,
      this.tabs.findIndex((tab) => !tab.hidden),
    );
  }

  private refresh_panel(panel: PanelView, state: RibbonCommandStates): void {
    refreshControls(panel.controls, this.grid, state);
  }

  private set_minimized(minimized: boolean): void {
    if (minimized === this.minimized) return;
    this.minimized = minimized;
    this.element.dataset.minimized = String(minimized);
    this.update_minimize_button();
    this.select_tab(this.active_tab, false);
    this.report_height();
  }

  private update_minimize_button(): void {
    const label = this.minimized ? "Pin the ribbon" : "Collapse the ribbon";
    this.minimize_button.title = label;
    this.minimize_button.setAttribute("aria-label", label);
    this.minimize_button.setAttribute("aria-expanded", String(!this.minimized));
  }

  /** Resize bursts arrive many times a frame; fit at most once per frame. */
  private schedule_fit(): void {
    if (this.fit_frame !== 0 || this.lifetime.closed) return;
    this.fit_frame = requestAnimationFrame(() => {
      this.fit_frame = 0;
      this.fit();
    });
  }

  /**
   * Fit after a resize: the groups again too when their widths changed at the
   * same panel width (see content-width.ts). The tabs fit on every fit. A fit
   * would close an open popup, which may have groups' commands on loan, so a
   * change seen while one is open waits for it to close.
   */
  private refit(): void {
    const panel = this.panels[this.active_tab];
    if (panel !== undefined && contentWidth(panel.element) !== this.fitted_content) {
      if (this.popup.top() === undefined) this.fitted_width = -1;
      else this.popup.whenAllClosed(() => this.refit());
    }
    this.schedule_fit();
  }

  /**
   * Move the tabs that do not fit, last first, into the More tabs menu, so no
   * tab label is cut off. The selected tab always stays in the row with its
   * whole name where it can: when it alone does not fit, as Page Layout on a
   * phone, the Shortcuts gear gives way, since File › Options has the same
   * command; when it still does not fit, it shows its short name (Table for
   * Table Design), as Excel does on a phone.
   */
  private fit_tabs(): void {
    const list = this.tab_list;
    const name = (tab: HTMLButtonElement, label: string | undefined): void => {
      const text = tab.querySelector(".sheetwrite-label");
      if (text !== null && label !== undefined && text.textContent !== label)
        text.textContent = label;
    };
    for (const tab of this.tabs) {
      delete tab.dataset.overflow;
      name(tab, tab.dataset.label);
    }
    // scrollWidth and clientWidth round to whole pixels: an excess of one
    // pixel may be a fit or a tab poking out by a fraction, so the exact
    // edges decide it.
    const overflows = (): boolean => {
      const excess = list.scrollWidth - list.clientWidth;
      if (excess <= 0) return false;
      if (excess > 1) return true;
      const box = list.getBoundingClientRect();
      return [...list.children].some((child) => {
        const rect = child.getBoundingClientRect();
        return rect.width > 0 && (rect.left < box.left - 0.5 || rect.right > box.right + 0.5);
      });
    };
    this.more_tabs_button.hidden = !overflows();
    for (let index = this.tabs.length - 1; index >= 0 && overflows(); index -= 1) {
      const tab = this.tabs[index];
      if (tab !== undefined && index !== this.active_tab && !tab.hidden) tab.dataset.overflow = "";
    }
    if (this.settings_button !== null && !this.settings_button.hidden && overflows()) {
      this.settings_button.hidden = true;
    }
    const active = this.tabs[this.active_tab];
    if (active !== undefined && overflows()) name(active, active.dataset.short);
  }

  /** List the tabs that did not fit; picking one selects it, which brings it into the row. */
  private open_more_tabs(keyboard: boolean): void {
    const trigger = this.more_tabs_button;
    if (this.popup.isOpen(trigger)) {
      this.popup.closeFrom(trigger, keyboard);
      return;
    }
    const menu = h("div");
    this.tabs.forEach((tab, index) => {
      if (tab.hidden || tab.dataset.overflow === undefined) return;
      const item = menuRow("button", { label: tab.textContent ?? "" });
      item.addEventListener("mousedown", (event) => event.preventDefault());
      item.addEventListener("click", (event) => {
        this.popup.closeAll(false);
        if (this.minimized) this.set_minimized(false);
        this.select_tab(index, event.detail === 0);
      });
      menu.appendChild(item);
    });
    this.popup.open(trigger, menu, { role: "menu", label: "More tabs", focus: keyboard });
  }

  private update_layout(): void {
    const compact = ribbonIsCompact(this.element.clientWidth, this.mode, this.options.compactWidth);
    this.mode_button.setAttribute("aria-pressed", String(compact));
    if (this.settings_button !== null) this.settings_button.hidden = !compact;
    this.element.dataset.mode = compact ? "compact" : "full";
    if (compact === this.compact) return;

    this.popup.closeAll(false);
    this.compact = compact;
    this.fitted_width = -1;
    this.report_height();
    this.schedule_fit();
  }

  private report_height(): void {
    const height = this.height;
    if (height === this.reported_height) return;
    this.reported_height = height;
    this.options.onHeightChange(height);
  }

  private fit(): void {
    this.update_layout();
    // The settings button shows only in the compact layout, so fit the tabs after it.
    this.fit_tabs();
    const panel = this.panels[this.active_tab];
    if (panel === undefined || this.minimized) return;
    const width = panel.element.clientWidth;
    if (width === this.fitted_width) return;
    this.fitted_width = width;

    // Sizes are about to change, and a collapsed group's body may be on loan.
    this.popup.closeAll(false);
    for (const group of panel.groups.values()) {
      group.element.dataset.size = this.compact ? "medium" : "large";
      delete group.element.dataset.overflow;
    }
    panel.more.hidden = true;
    fitRibbon(
      panel.fitSteps,
      (step) => {
        const group = panel.groups.get(step.id);
        if (group !== undefined) group.element.dataset.size = step.size;
      },
      () => panel.element.scrollWidth <= panel.element.clientWidth,
    );
    this.fold_into_more(panel);
    this.fitted_content = contentWidth(panel.element);
  }

  /**
   * When even every group collapsed does not fit, fold the last groups into
   * the panel's labelled "More" button, so no group or label is cut at an edge.
   */
  private fold_into_more(panel: PanelView): void {
    const fits = () => panel.element.scrollWidth <= panel.element.clientWidth;
    if (fits()) return;
    panel.more.hidden = false;
    const shown = [...panel.groups.values()].filter((group) => !group.element.hidden);
    for (let index = shown.length - 1; index > 0 && !fits(); index--) {
      const group = shown[index];
      if (group !== undefined) group.element.dataset.overflow = "";
    }
    panel.element.scrollLeft = 0;
  }

  /** The groups folded into More, each under its name, with their labelled commands. */
  private open_more_groups(panel: PanelView, keyboard: boolean): void {
    const trigger = panel.more;
    if (this.popup.isOpen(trigger)) {
      this.popup.closeFrom(trigger, keyboard);
      return;
    }
    const folded = [...panel.groups.values()].filter(
      (group) => group.element.dataset.overflow !== undefined,
    );
    const surface = h("div", "sheetwrite-ribbon-group-popup sheetwrite-ribbon-more-popup");
    for (const group of folded) {
      surface.append(
        h(
          "div",
          {
            class: "sheetwrite-ribbon-more-section",
            role: "group",
            "aria-label": group.spec.label,
          },
          h("div", { class: "sheetwrite-heading", "aria-hidden": "true" }, group.spec.label),
          group.body,
        ),
      );
    }
    this.popup.open(trigger, surface, {
      role: "group",
      label: "More groups",
      focus: keyboard,
      // On a phone, fields show under the tab's name: "Slicer", "Table Design".
      sheet: this.tab_specs[this.active_tab]?.label ?? "More groups",
      onClose: () => {
        for (const group of folded) group.element.prepend(group.body);
      },
    });
  }

  private readonly on_keydown = (event: KeyboardEvent): void => {
    // The ribbon sits inside the grid host, whose handler treats Enter, Space
    // and arrows as cell navigation. Keep plain keys here; Ctrl/Cmd shortcuts
    // (undo, copy) still reach the grid, as they do from Excel's ribbon.
    if (!event.ctrlKey && !event.metaKey) event.stopPropagation();
    if (event.key === "Escape") {
      event.preventDefault();
      this.context.focusGrid();
      return;
    }
    const index = this.tabs.findIndex((tab) => tab === event.target);
    if (index === -1) return;
    // Arrows and Home/End move among the tabs shown now, wrapping at the ends.
    const shown = this.tabs.flatMap((tab, tab_index) => (tab.hidden ? [] : [tab_index]));
    const step = listStep(event.key, shown.indexOf(index), shown.length, {
      wrap: true,
      orientation: "horizontal",
    });
    const next = step === null ? undefined : shown[step];
    if (next === undefined) return;
    event.preventDefault();
    this.select_tab(next, true);
  };

  /**
   * Excel's KeyTips chord: Alt pressed and released alone, which is Option on
   * a Mac, as Excel for Mac offers it. A key between the press and the release
   * makes a shortcut (Alt+Enter, Alt+Down), which keeps its meaning. Text
   * fields, the cell editor among them, keep the chord.
   */
  private readonly on_chord_down = (event: KeyboardEvent): void => {
    const alt = event.key === "Alt";
    if (event.repeat && alt) return;
    const queue = this.key_tip_queue;
    if (queue !== null && event.key.length === 1 && !event.ctrlKey && !event.metaKey) {
      // Typed before key-tips.ts loaded: the KeyTips take it once they show.
      event.preventDefault();
      event.stopImmediatePropagation();
      queue.push(event.key);
      return;
    }
    this.arm_chord(
      alt && !event.ctrlKey && !event.shiftKey && !event.metaKey && !is_text_field(event.target),
    );
  };

  private readonly on_chord_up = (event: KeyboardEvent): void => {
    if (event.key !== "Alt") return;
    this.arm_chord(false);
    // Firefox shows its menu bar on Alt's release.
    event.preventDefault();
    this.toggle_key_tips();
  };

  /**
   * The keyup listener is there only while the chord is down, so the grid's
   * other keys pay for one listener, not two.
   */
  private arm_chord(armed: boolean): void {
    if (armed === this.key_tip_chord) return;
    this.key_tip_chord = armed;
    for (const scope of this.chord_scopes) {
      if (armed) scope.addEventListener("keyup", this.on_chord_up, true);
      else scope.removeEventListener("keyup", this.on_chord_up, true);
    }
  }

  private toggle_key_tips(): void {
    // A touch screen has no keyboard to type KeyTips with.
    if (matchMedia(TOUCH_SCREEN).matches) return;
    const queue: string[] = [];
    this.key_tip_queue = queue;
    this.key_tips ??= import("./key-tips.js").then(
      ({ KeyTips: KeyTipsClass }) => new KeyTipsClass(this.key_tip_ribbon()),
      (error: unknown) => {
        // Letters go back to the grid, and the next chord tries the chunk again.
        this.key_tip_queue = null;
        this.key_tips = null;
        throw error;
      },
    );
    void this.key_tips.then((key_tips) => {
      if (this.key_tip_queue === queue) this.key_tip_queue = null;
      if (this.lifetime.closed) return;
      if (key_tips.active) {
        key_tips.end(true);
        return;
      }
      key_tips.start();
      for (const key of queue) key_tips.type(key);
    });
  }

  private key_tip_ribbon(): KeyTipRibbon {
    return {
      element: this.element,
      host: this.host,
      tabs: this.tabs,
      selectTab: (index) => {
        // The commands' letters need the panel: a minimized ribbon opens until the KeyTips end.
        if (this.minimized) {
          this.expanded_for_key_tips = true;
          this.set_minimized(false);
        }
        this.select_tab(index, true);
        return this.panel_at(index).element;
      },
      topPopup: () => this.popup.top(),
      closePopups: (return_focus) => this.popup.closeAll(return_focus),
      closeTopPopup: () => this.popup.closeTop(true),
      focusGrid: () => this.context.focusGrid(),
      ended: () => {
        if (!this.expanded_for_key_tips) return;
        this.expanded_for_key_tips = false;
        // A value box the KeyTips focused (Font) keeps the ribbon open.
        if (!this.element.contains(document.activeElement)) this.set_minimized(true);
      },
    };
  }
}

function is_text_field(target: EventTarget | null): boolean {
  return (
    target instanceof HTMLInputElement ||
    target instanceof HTMLTextAreaElement ||
    (target instanceof HTMLElement && target.isContentEditable)
  );
}

/**
 * The letters Excel 16.0.20625 gives collapsed groups, after Z (the
 * `ribbon-key-tips` Excel check): Clipboard is ZL and Cells ZC, not their
 * first free letters.
 */
const COLLAPSED_GROUP_LETTERS: Readonly<Record<string, string>> = {
  Clipboard: "L",
  Font: "F",
  Alignment: "A",
  Number: "N",
  Cells: "C",
};

/**
 * KeyTips for a tab's collapsed group buttons, in order: Z and the group's
 * letter in Excel, else the first letter of the name that no other group
 * took (ZS for Styles), so typing it opens the group and shows its
 * commands' letters.
 */
function collapsed_key_tips(labels: readonly string[]): string[] {
  const used = new Set(labels.flatMap((label) => COLLAPSED_GROUP_LETTERS[label] ?? []));
  return labels.map((label) => {
    const recorded = COLLAPSED_GROUP_LETTERS[label];
    if (recorded !== undefined) return `Z${recorded}`;
    const letter = [...label.toUpperCase()].find(
      (character) => character >= "A" && character <= "Z" && !used.has(character),
    );
    if (letter === undefined) return "Z";
    used.add(letter);
    return `Z${letter}`;
  });
}
