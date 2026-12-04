// Excel's KeyTips: the letters a press and release of Alt shows on the ribbon
// (Option on a Mac, as Excel for Mac offers it).
// A tab's letter selects the tab and shows its commands' letters; a command's
// letter runs it, or opens its menu and shows the menu's letters. A letter
// that starts longer KeyTips (A for AT, AM, AB…) keeps only those. Esc steps
// back one level, and a click anywhere ends them.
//
// The ribbon loads this module on the first chord, so a page that never
// presses it carries none of it. The letters are the registry's `keyTip`s
// (ribbon-model.ts), which the ribbon writes as `data-key-tip` on the tabs,
// controls and menu items it renders; this module reads them from there.

/** What KeyTips need from the ribbon. */
export interface KeyTipRibbon {
  readonly element: HTMLElement;
  /** Where the badges mount: the host of the ribbon's popups. */
  readonly host: HTMLElement;
  readonly tabs: readonly HTMLButtonElement[];
  /** Select the tab at `index`, expanding a minimized ribbon, and return its panel. */
  selectTab(index: number): HTMLElement;
  /** The innermost open popup. */
  topPopup(): HTMLElement | undefined;
  closePopups(returnFocus: boolean): void;
  /** Close the innermost popup, focusing its trigger. */
  closeTopPopup(): void;
  focusGrid(): void;
  /** The KeyTips ended: a ribbon they expanded collapses again. */
  ended(): void;
}

type KeyTipLevel =
  | { readonly kind: "tabs" }
  /** A tab's commands, or a menu opened from them. */
  | { readonly kind: "commands" | "menu"; readonly panel: HTMLElement };

interface KeyTipTarget {
  readonly element: HTMLElement;
  readonly tip: string;
}

/** Badges sit this far into a menu row, over its icon, as Excel's do. */
const MENU_INSET_PX = 4;

/** Whether `element` is laid out: a collapsed group or More hides its controls. */
const laid_out = (element: HTMLElement): boolean => element.getClientRects().length > 0;

export class KeyTips {
  private readonly ribbon: KeyTipRibbon;
  /** A fixed layer at the viewport's origin that holds the badges. */
  private readonly layer: HTMLDivElement;
  private level: KeyTipLevel | null = null;
  private targets: KeyTipTarget[] = [];
  /** Letters typed toward a longer KeyTip. */
  private typed = "";
  /** The listeners of one showing; `end` removes them. */
  private session: AbortController | null = null;

  constructor(ribbon: KeyTipRibbon) {
    this.ribbon = ribbon;
    this.layer = document.createElement("div");
    this.layer.className = "sheetwrite-key-tips";
    this.layer.setAttribute("aria-hidden", "true");
  }

  get active(): boolean {
    return this.level !== null;
  }

  /** Show the tab letters, with focus on the selected tab, as Excel's Alt does. */
  start(): void {
    if (this.active) return;
    this.session = new AbortController();
    const signal = this.session.signal;
    document.addEventListener("keydown", this.on_keydown, { capture: true, signal });
    // The click still reaches what it lands on.
    document.addEventListener("pointerdown", () => this.end(false), { capture: true, signal });
    window.addEventListener("blur", () => this.end(false), { signal });
    window.addEventListener("resize", () => this.end(false), { signal });
    this.ribbon.closePopups(false);
    this.show_tabs();
  }

  /** Remove the badges; with `focus_grid`, the grid takes focus back. */
  end(focus_grid: boolean): void {
    if (!this.active) return;
    this.level = null;
    this.typed = "";
    this.targets = [];
    this.session?.abort();
    this.session = null;
    this.layer.replaceChildren();
    this.layer.remove();
    this.ribbon.ended();
    if (focus_grid) this.ribbon.focusGrid();
  }

  private show_tabs(): void {
    const tabs = this.ribbon.tabs;
    tabs.find((tab) => tab.getAttribute("aria-selected") === "true")?.focus();
    this.show({ kind: "tabs" }, tabs);
  }

  private show(level: KeyTipLevel, elements: Iterable<HTMLElement>): void {
    this.level = level;
    this.typed = "";
    this.targets = [];
    // Last in the host, so it covers a menu opened since: they share a layer.
    this.ribbon.host.appendChild(this.layer);
    for (const element of elements) {
      const tip = element.dataset.keyTip;
      // Unavailable commands and tabs are hidden; collapsed commands are not,
      // and a group's button counts only while the group is collapsed.
      const idle_group =
        element.classList.contains("sheetwrite-ribbon-group-button") && !laid_out(element);
      if (tip !== undefined && element.closest("[hidden]") === null && !idle_group) {
        this.targets.push({ element, tip });
      }
    }
    this.render();
  }

  /** A badge on each laid-out target whose KeyTip starts with the typed letters. */
  private render(): void {
    const origin = this.layer.getBoundingClientRect();
    const badges: HTMLElement[] = [];
    for (const { element, tip } of this.targets) {
      if (!tip.startsWith(this.typed) || !laid_out(element)) continue;
      const box = element.getBoundingClientRect();
      const badge = document.createElement("span");
      badge.className = "sheetwrite-key-tip";
      badge.textContent = tip;
      // Under the middle of a tab or command; over the start of a menu row.
      const row = element.getAttribute("role") === "menuitem";
      const left = row ? box.left + MENU_INSET_PX : box.left + box.width / 2;
      const top = row ? box.top + box.height / 2 : box.bottom;
      badge.style.left = `${left - origin.left}px`;
      badge.style.top = `${top - origin.top}px`;
      if (row) badge.dataset.side = "start";
      badges.push(badge);
    }
    this.layer.replaceChildren(...badges);
  }

  private readonly on_keydown = (event: KeyboardEvent): void => {
    // The chord itself: the ribbon ends the KeyTips on its release.
    if (event.key === "Alt" || event.key === "Control" || event.key === "Shift") return;
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopImmediatePropagation();
      this.back();
      return;
    }
    const letter =
      event.key.length === 1 &&
      event.key !== " " &&
      !event.ctrlKey &&
      !event.metaKey &&
      !event.altKey;
    // Arrows, Tab, Enter and Space keep their ribbon meaning without the badges.
    if (!letter) {
      this.end(false);
      return;
    }
    event.preventDefault();
    event.stopImmediatePropagation();
    this.type(event.key);
  };

  /** A key typed while the KeyTips show; also the keys typed while this module loaded. */
  type(key: string): void {
    const typed = this.typed + key.toUpperCase();
    const matches = this.targets.filter((target) => target.tip.startsWith(typed));
    // As in Excel, a letter no KeyTip has does nothing.
    if (matches.length === 0) return;
    const exact = matches.find((target) => target.tip === typed);
    if (exact === undefined) {
      this.typed = typed;
      this.render();
      return;
    }
    this.activate(exact.element);
  }

  /** Esc: drop typed letters, close the innermost popup, leave the tab, then end. */
  private back(): void {
    const level = this.level;
    if (this.typed !== "") {
      this.typed = "";
      this.render();
    } else if (level?.kind === "menu") {
      this.ribbon.closeTopPopup();
      // A menu opened from a collapsed group steps back to the group.
      const outer = this.ribbon.topPopup();
      if (outer?.querySelector("[data-key-tip]")) this.show_menu(outer, level.panel);
      else this.show_commands(level.panel);
    } else if (level?.kind === "commands") {
      this.show_tabs();
    } else {
      this.end(true);
    }
  }

  private show_commands(panel: HTMLElement): void {
    this.show({ kind: "commands", panel }, panel.querySelectorAll<HTMLElement>("[data-key-tip]"));
  }

  private show_menu(surface: HTMLElement, panel: HTMLElement): void {
    this.show({ kind: "menu", panel }, surface.querySelectorAll<HTMLElement>("[data-key-tip]"));
  }

  private activate(element: HTMLElement): void {
    const level = this.level;
    if (level === null) return;
    if (level.kind === "tabs") {
      const index = this.ribbon.tabs.findIndex((tab) => tab === element);
      this.show_commands(this.ribbon.selectTab(index));
      return;
    }

    if (level.kind === "commands" && !laid_out(element)) this.reveal(element, level.panel);
    const opened_before = this.ribbon.topPopup();
    const input = element.querySelector("input");
    if (input !== null) {
      // A value box (Font, Font Size, Number Format) takes the typing, as in Excel.
      this.end(false);
      input.focus();
      input.select();
      return;
    }
    // A split button's letter opens its menu, as Excel's Paste and Borders do.
    const arrow = element.querySelector<HTMLElement>(":scope > .sheetwrite-ribbon-split-arrow");
    // A click without a pointer, as Enter makes: a menu opens with focus inside.
    (arrow ?? element).click();

    const opened = this.ribbon.topPopup();
    if (
      opened !== undefined &&
      opened !== opened_before &&
      opened.querySelector("[data-key-tip]")
    ) {
      this.show_menu(opened, level.panel);
      return;
    }
    // The command ran, or opened a palette or form that keeps the focus. Focus
    // the command left in the ribbon goes back to the grid, as in Excel.
    const focused = document.activeElement;
    this.end(
      focused === null || focused === document.body || this.ribbon.element.contains(focused),
    );
  }

  /** Open the collapsed group or the More list that holds `element`. */
  private reveal(element: HTMLElement, panel: HTMLElement): void {
    const group = element.closest<HTMLElement>(".sheetwrite-ribbon-group");
    if (group === null) return;
    const opener =
      group.dataset.overflow === undefined
        ? group.querySelector<HTMLElement>(":scope > .sheetwrite-ribbon-group-button")
        : panel.querySelector<HTMLElement>(":scope > .sheetwrite-ribbon-more-groups");
    opener?.click();
  }
}
