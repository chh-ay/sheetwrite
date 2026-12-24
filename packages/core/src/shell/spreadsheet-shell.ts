// Composes the leaf pieces (toolbar or ribbon, name box, formula bar, tabs,
// status) around exactly one grid, Google-Sheets style. The shell suppresses
// only the grid's duplicate built-in toolbar/tabs; find, context menu, and
// keyboard policy stay under the caller's `GridConfig` control, and the grid
// host remains the single spreadsheet keyboard/focus authority.

import { h } from "../dom.js";
import { focusInto } from "../focus-exit.js";
import { createGridController, type GridController } from "../grid-controller.js";
import { DEFAULT_THEME } from "../grid.js";
import { preloadSheetTabs, sheetTabsModule } from "../lazy-ui.js";
import { noticeCenterFor } from "../notices.js";
import { assertRibbonConfig, chromePlaceholder } from "../ribbon/ribbon-metrics.js";
import { Scope } from "../scope.js";
import { changesSheetTabs, insertSheet, sheetTabActions } from "../sheet-commands.js";
import type { SheetTabs } from "../sheet-tabs.js";
import type { Selection, SheetId } from "../types/coordinates.js";
import type { CreateGridOptions } from "../types/grid-start.js";
import type {
  CommandFlags,
  Grid,
  GridConfig,
  IconOverrides,
  RibbonConfig,
  ToolbarItem,
} from "../types/grid.js";
import type { Theme } from "../types/render.js";
import type { ChangeEvent } from "../types/transaction.js";
import { seedWidgetTheme } from "../widget-theme.js";
import { createFormulaBar, createNameBox, type ShellPiece } from "./formula-controls.js";
import { createSelectionStatus } from "./selection-status.js";

interface ShellChromeOptions {
  readonly focusGrid: () => void;
  readonly items: readonly ToolbarItem[] | undefined;
  readonly flags: CommandFlags;
  readonly icons: IconOverrides | undefined;
}

/**
 * Mount chrome from its own chunk, so a shell downloads the command model only
 * when it shows chrome, and never at module load. `placeholder`, an empty
 * element with the chrome's classes, holds the chrome's place and height
 * meanwhile, so the grid does not move when it arrives. A chunk that arrives
 * after destroy is dropped. If the chunk fails, `fallback` (when given) takes
 * its place and the error is still reported.
 */
function mount_when_loaded(
  host: HTMLElement,
  placeholder: HTMLElement,
  load: () => Promise<() => ShellPiece>,
  fallback?: () => ShellPiece,
): ShellPiece {
  const lifetime = new Scope();
  host.appendChild(placeholder);
  lifetime.add(() => placeholder.remove());

  void load().then(
    (mount) => {
      if (lifetime.closed) return;

      placeholder.remove();
      const piece = mount();
      lifetime.add(() => piece.destroy());
    },
    (error: unknown) => {
      if (lifetime.closed) return;

      placeholder.remove();
      if (fallback !== undefined) {
        const piece = fallback();
        lifetime.add(() => piece.destroy());
      }
      throw error;
    },
  );

  return {
    element: host,
    destroy: () => lifetime.close(),
  };
}

function mount_toolbar(host: HTMLElement, grid: Grid, chrome: ShellChromeOptions): ShellPiece {
  return mount_when_loaded(host, chromePlaceholder(null, host.clientWidth), async () => {
    const { createToolbar: create_toolbar } = await import("./toolbar-factory.js");
    return () =>
      create_toolbar(host, grid, {
        focusGrid: chrome.focusGrid,
        flags: chrome.flags,
        ...(chrome.items === undefined ? {} : { items: chrome.items }),
        ...(chrome.icons === undefined ? {} : { icons: chrome.icons }),
      });
  });
}

/**
 * Mount the ribbon. The toolbar shows the same commands, so it takes the
 * ribbon's place if the ribbon's chunk fails.
 */
function mount_ribbon(
  host: HTMLElement,
  grid: Grid,
  chrome: ShellChromeOptions,
  layout: RibbonConfig,
): ShellPiece {
  return mount_when_loaded(
    host,
    // The ribbon spans its row, so the row's width at mount picks the layout
    // whose height the placeholder takes.
    chromePlaceholder(layout, host.clientWidth),
    async () => {
      const { createRibbon: create_ribbon } = await import("./ribbon-factory.js");
      return () =>
        create_ribbon(host, grid, {
          focusGrid: chrome.focusGrid,
          flags: chrome.flags,
          ...layout,
          ...(chrome.icons === undefined ? {} : { icons: chrome.icons }),
        });
    },
    () => mount_toolbar(host, grid, chrome),
  );
}

/** Options for {@link createSpreadsheetShell}: its grid, toolbar or ribbon, and event callbacks. */
export interface SpreadsheetShellOptions {
  /** Options for the single grid the shell owns, as for `createGrid`. */
  grid: CreateGridOptions;
  /** Toolbar items (default: every command the grid config's flags show, with Export). */
  toolbar?: readonly ToolbarItem[];
  /** Use an Excel-style ribbon instead of the toolbar; an object sets its layout. */
  ribbon?: boolean | RibbonConfig;
  /** Called with each change event of the owned grid. */
  onChange?: (event: ChangeEvent) => void;
  /** Called when the grid's selection changes; `null` when nothing is selected. */
  onSelectionChange?: (selection: Selection | null) => void;
  /** Called once with the grid, after the shell has mounted it. */
  onReady?: (grid: Grid) => void;
}

/** Disposable controller for the framework-neutral spreadsheet shell. */
export interface SpreadsheetShell extends Disposable {
  /** The single grid the shell owns; use it for data, search, and actions. */
  readonly grid: Grid;
  /** The shell's root element (already appended to the mount host). */
  readonly element: HTMLElement;
  /** Merge `theme` over the grid's theme; the shell's own chrome follows it. */
  setTheme(theme: Partial<Theme>): void;
  /** Turn editing off or on for the grid, the formula bar and the sheet tabs. */
  setReadOnly(readOnly: boolean): void;
  /** Reconfigure the grid; the shell keeps its own toolbar/tabs suppressed. */
  setGridConfig(config: GridConfig | undefined): void;
  /** Show the sheet with this stable ID. */
  setActiveSheet(id: SheetId): void;
  /** Remove the shell, its grid and all its DOM; calling it twice is safe; `using` calls it too. */
  destroy(): void;
}

/**
 * The width a tab strip needs to show its scroll arrows, its + and its active
 * tab whole, so its end controls never lie over the tab in use: the strip
 * without its other tabs. The arrows show only while the tabs overflow;
 * hidden, they count at the + button's size, which tabs.css gives them.
 */
function least_tabs_width(strip: HTMLElement): number {
  const list = strip.querySelector<HTMLElement>(".sheetwrite-tablist");
  const active = strip
    .querySelector(".sheetwrite-tab-active")
    ?.closest<HTMLElement>(".sheetwrite-tab-item");
  const previous = strip.querySelector<HTMLElement>(".sheetwrite-tab-scroll-previous");
  const end = strip.querySelector<HTMLElement>(".sheetwrite-tab-end");
  if (!list || !active || !previous || !end) return 0;
  const add_width = strip.querySelector<HTMLElement>(".sheetwrite-tab-add")?.offsetWidth ?? 0;
  const end_gap = Number.parseFloat(getComputedStyle(end).columnGap) || 0;
  const hidden_arrows = previous.hidden ? 2 * add_width + end_gap : 0;
  // The active tab's whole name, not the one an ellipsis shortened to the
  // room the strip has now; otherwise a squeezed tab would keep itself squeezed.
  const label = active.querySelector(".sheetwrite-tab-active")?.firstElementChild;
  const shortened_by = label ? label.scrollWidth - label.clientWidth : 0;
  // The widths read round to whole pixels and tabs are fractional pixels
  // wide, so one pixel more keeps the active tab's name whole.
  return (
    strip.scrollWidth - list.offsetWidth + active.offsetWidth + shortened_by + hidden_arrows + 1
  );
}

/** On the shell while tabs that show with its first frame load; shell.css hides the shell meanwhile. */
const SHELL_TABS_LOADING_CLASS = "sheetwrite-shell-tabs-loading";

/** Force the duplicate built-in chrome off while preserving everything else. */
function shell_grid_config(config: GridConfig | undefined): GridConfig {
  return { ...(config ?? {}), toolbar: false, tabs: false };
}

/**
 * Mount a complete spreadsheet shell into `host`. It has a toolbar row, a
 * formula row (name box + formula bar), the grid, and a bottom row with sheet
 * tabs and a selection status. The host must have a real size; the shell
 * fills it. It starts the engine as `createGrid` does, and the cells show
 * before the promise resolves.
 *
 * @param host - Element the shell is appended to and fills; give it a size.
 * @param options - Options for the grid the shell creates, the toolbar or
 *   ribbon, and event callbacks.
 */
export async function createSpreadsheetShell(
  host: HTMLElement,
  options: SpreadsheetShellOptions,
): Promise<SpreadsheetShell> {
  assertRibbonConfig(options.ribbon);

  const toolbar_row = h("div", "sheetwrite-shell-row sheetwrite-shell-toolbar-row");
  const formula_row = h("div", "sheetwrite-shell-row sheetwrite-shell-formula-row");
  const grid_host = h("div", {
    class: "sheetwrite-shell-grid",
    "aria-label": "Spreadsheet grid",
  });
  // A dense token scope, as the grid's own tab bar is: the sheet tabs and the
  // status derive from the inputs tabs.css sets on it.
  const bottom_row = h("div", {
    class: "sheetwrite-scope sheetwrite-shell-row sheetwrite-shell-bottom-row",
    "data-density": "compact",
  });
  const root = h("div", "sheetwrite-shell", toolbar_row, formula_row, grid_host, bottom_row);
  host.appendChild(root);
  // Disposers run in reverse: grid listeners, then the pieces, the grid, and the root last.
  const lifetime = new Scope();
  lifetime.add(() => root.remove());

  // Seed the widget CSS custom properties on the shell root so chrome outside
  // the grid host (toolbar/formula/bottom rows) themes identically.
  let base_theme: Theme = { ...DEFAULT_THEME, ...options.grid.theme };
  seedWidgetTheme(root, base_theme);

  // Holds the toolbar's place while the cells show already, so they don't move when it comes.
  const { ribbon } = options;
  const toolbar_place = chromePlaceholder(
    ribbon ? (typeof ribbon === "object" ? ribbon : {}) : null,
    toolbar_row.clientWidth,
  );
  toolbar_row.append(toolbar_place);

  // The shell shows its tabs with the first cells, so their code comes with the engine.
  if (options.grid.config?.tabs !== false) void preloadSheetTabs();

  let controller: GridController;
  try {
    controller = await createGridController(
      grid_host,
      { ...options.grid, config: shell_grid_config(options.grid.config) },
      {
        onGridChange: (event) => options.onChange?.(event),
        onSelectionChange: (selection) => options.onSelectionChange?.(selection),
      },
    );
  } catch (error) {
    lifetime.close();
    throw error;
  }
  toolbar_place.remove();
  lifetime.add(() => controller.destroy());
  const grid = controller.grid;
  try {
    options.onReady?.(grid);
  } catch (error) {
    lifetime.close();
    throw error;
  }
  // The shell always shows its tabs, as Excel does, even for one sheet:
  // `initSheetwrite` started their code with the engine. Should it still be
  // loading, shell.css keeps the shell hidden until the tabs are up, so its
  // cells never show without them.
  let is_first_frame_held = false;
  if (!sheetTabsModule.loaded && options.grid.config?.tabs !== false) {
    is_first_frame_held = true;
    root.classList.add(SHELL_TABS_LOADING_CLASS);
    // `load_tabs` below waits on this same load and reports its failure.
    void sheetTabsModule.load();
  }
  const release_first_frame = (): void => {
    if (!is_first_frame_held) return;
    is_first_frame_held = false;
    root.classList.remove(SHELL_TABS_LOADING_CLASS);
  };

  // The shell's own chrome honours the grid's glyph overrides and command
  // flags, like the grid's built-in chrome. The shell toolbar shows Export
  // unless the config turns it off; the ribbon shows it only when the config
  // turns it on.
  const grid_config = options.grid.config ?? {};
  const chrome: ShellChromeOptions = {
    focusGrid: () => grid_host.focus(),
    items: options.toolbar,
    flags: { export: true, ...grid_config },
    icons: grid_config.icons,
  };
  const focus_grid = chrome.focusGrid;

  const toolbar = options.ribbon
    ? mount_ribbon(
        toolbar_row,
        grid,
        { ...chrome, flags: grid_config },
        typeof options.ribbon === "object" ? options.ribbon : {},
      )
    : mount_toolbar(toolbar_row, grid, chrome);
  lifetime.add(() => toolbar.destroy());
  const name_box = createNameBox(formula_row, grid, { focusGrid: focus_grid });
  lifetime.add(() => name_box.destroy());
  const formula_bar = createFormulaBar(formula_row, grid, { focusGrid: focus_grid });
  lifetime.add(() => formula_bar.destroy());
  let read_only = options.grid.readOnly ?? false;
  formula_bar.setReadOnly(read_only);

  let tabs_enabled = options.grid.config?.tabs !== false;
  let tab_host: HTMLDivElement | null = null;
  let tabs: SheetTabs | null = null;
  lifetime.add(() => tabs?.destroy());
  // The tab strip's own width and its least width set its floor beside the
  // status (shell.css). Measured once a frame at most, after the tabs change
  // or the strip is resized.
  let measure_frame = 0;
  const measure_tabs = (): void => {
    measure_frame = 0;
    if (!tab_host) return;
    tab_host.style.setProperty("--sheetwrite-shell-tabs-width", `${tab_host.scrollWidth}px`);
    tab_host.style.setProperty("--sheetwrite-shell-tabs-least", `${least_tabs_width(tab_host)}px`);
  };
  const schedule_measure = (): void => {
    if (measure_frame === 0) measure_frame = requestAnimationFrame(measure_tabs);
  };
  lifetime.add(() => {
    if (measure_frame !== 0) cancelAnimationFrame(measure_frame);
  });
  const tabs_resized =
    typeof ResizeObserver === "undefined" ? null : new ResizeObserver(schedule_measure);
  lifetime.add(() => tabs_resized?.disconnect());
  /** Mount the tabs once their code is here; until then the strip keeps its height (shell.css). */
  const load_tabs = (): void => {
    sheetTabsModule.load().then(
      () => {
        // Tabs already up stay as they are, so an open tab menu stays open.
        if (!lifetime.closed && !tabs) refresh_tabs();
        release_first_frame();
      },
      (error: unknown) => {
        release_first_frame();
        reportError(error);
      },
    );
  };
  const create_tabs = (): void => {
    if (!tabs_enabled || tabs) return;
    if (!tab_host) {
      tab_host = h("div", "sheetwrite-shell-tabs");
      bottom_row.prepend(tab_host);
      tabs_resized?.observe(tab_host);
    }
    const tab_code = sheetTabsModule.loaded;
    if (!tab_code) {
      load_tabs();
      return;
    }
    const tab_actions = sheetTabActions(grid, () => tabs);
    tabs = new tab_code.SheetTabs(tab_host, {
      onActivate: (id) => grid.setActiveSheet(id),
      focusSheet: focus_grid,
      onAdd: (index) => insertSheet(grid, index),
      onRemove: (id) => tab_actions.remove(id),
      onRename: (id, name) => grid.renameSheet(id, name),
      onMove: (id, to_index) => grid.moveSheet(id, to_index),
      onCommand: (command, id) => tab_actions.command(command, id),
      onHide: (id) => grid.setSheetVisibility(id, "hidden"),
      onUnhide: (id) => grid.setSheetVisibility(id, "visible"),
      icons: () => chrome.icons,
    });
    tabs.setReadOnly(read_only);
  };
  const refresh_tabs = (): void => {
    if (!tabs_enabled) {
      tabs?.destroy();
      tabs = null;
      tab_host?.remove();
      tab_host = null;
      return;
    }
    create_tabs();
    tabs?.update(grid.store.getWorkbook().sheets, grid.getActiveSheet());
    schedule_measure();
  };
  refresh_tabs();

  const status = createSelectionStatus(bottom_row, grid);
  lifetime.add(() => status.destroy());
  // Work shows its progress where Excel shows Calculating, unless the host asked for the pill.
  const notices = noticeCenterFor(grid);
  if (notices && options.grid.progress !== "prominent") {
    notices.setStatusSlot(status.element);
    lifetime.add(() => notices.setStatusSlot(null));
  }

  // F6 and Shift+F6 move between the shell's parts, as Excel's F6 moves
  // between the parts of its window: the ribbon or toolbar, the formula bar,
  // the sheet, its notices while they show (as Office's F6 reaches its message
  // bar), the sheet tabs and the status bar. Tab moves between cells
  // inside the sheet, so F6 is also the sheet's way out. The status bar takes
  // the focus only this way.
  status.element.tabIndex = -1;
  const region_key = (event: KeyboardEvent): void => {
    if (event.key !== "F6" || event.ctrlKey || event.metaKey || event.altKey) return;
    // The cell editor, the find bar and the grid's dialogs keep their keys.
    const target = event.target;
    const notice_region = notices?.region ?? null;
    if (
      target instanceof Node &&
      target !== grid_host &&
      grid_host.contains(target) &&
      notice_region?.contains(target) !== true
    ) {
      return;
    }
    const regions = [
      toolbar_row,
      formula_bar.element,
      grid_host,
      notice_region,
      tab_host,
      status.element,
    ].filter((region): region is HTMLElement => region !== null);
    // The notices lie inside the grid's element: the innermost region holding the focus counts.
    const at = regions.findLastIndex((region) => region.contains(document.activeElement));
    const step = event.shiftKey ? -1 : 1;
    const from = at === -1 ? regions.indexOf(grid_host) : at;
    for (let offset = 1; offset < regions.length; offset++) {
      const index = (((from + step * offset) % regions.length) + regions.length) % regions.length;
      const region = regions[index];
      if (region === undefined) continue;
      if (region === status.element) {
        region.focus();
        break;
      }
      if (focusInto(region === formula_bar.element ? formula_bar.field : region)) break;
    }
    event.preventDefault();
    event.stopPropagation();
  };
  root.addEventListener("keydown", region_key, true);
  lifetime.add(() => root.removeEventListener("keydown", region_key, true));
  lifetime.add(grid.on("active-sheet", () => refresh_tabs()));
  // A tab update closes an open tab menu; a collaborator's cell edit must not.
  lifetime.add(
    grid.on("change", (event) => {
      if (event.transaction.patches.some(changesSheetTabs)) refresh_tabs();
    }),
  );

  const shell: Omit<SpreadsheetShell, typeof Symbol.dispose> = {
    grid,
    element: root,

    setTheme(theme: Partial<Theme>) {
      base_theme = { ...base_theme, ...theme };
      seedWidgetTheme(root, base_theme);
      controller.setTheme(theme);
    },

    setReadOnly(next_read_only: boolean) {
      read_only = next_read_only;
      controller.setReadOnly(next_read_only);
      formula_bar.setReadOnly(next_read_only);
      tabs?.setReadOnly(next_read_only);
    },

    setGridConfig(config: GridConfig | undefined) {
      tabs_enabled = config?.tabs !== false;
      controller.setConfig(shell_grid_config(config));
      refresh_tabs();
    },

    setActiveSheet(id: SheetId) {
      grid.setActiveSheet(id);
    },

    destroy: () => lifetime.close(),
  };
  // Not enumerable, like a class method: where an engine predates `Symbol.dispose`,
  // the key is the string "undefined", and it stays out of `Object.keys(shell)`.
  return Object.defineProperty(shell, Symbol.dispose, { value: shell.destroy }) as SpreadsheetShell;
}
