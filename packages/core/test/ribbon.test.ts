import { afterEach, beforeAll, beforeEach, expect, it, spyOn } from "bun:test";

import { expectSame } from "../../../test/expect-same.js";
import { dashboardsAddon } from "../src/dashboards.js";
import { GridImpl, initSheetwrite } from "../src/grid.js";
import { renderControl } from "../src/ribbon/ribbon-controls.js";
import { chromePlaceholder } from "../src/ribbon/ribbon-metrics.js";
import { RibbonPopup } from "../src/ribbon/ribbon-popup.js";
import { createToolbar } from "../src/shell.js";
import { SheetwriteStore } from "../src/store.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { ConditionalFormatRule, GridConfig, IconOverrides, Workbook } from "../src/types.js";

let restore: () => void;
const grids: GridImpl[] = [];

const RIBBON_MODULE = "../src/ribbon/ribbon.js";

beforeAll(async () => {
  await initSheetwrite();
  // Load the ribbon chunk once, so each grid's own import resolves at once.
  await import(RIBBON_MODULE);
});
beforeEach(() => {
  restore = installCanvasTestStubs();
});
afterEach(() => {
  for (const grid of grids.splice(0)) grid.destroy();
  document.body.replaceChildren();
  restore();
});

/**
 * The grid imports the ribbon lazily. Awaiting the same module after the grid
 * asked for it runs the grid's mount callback first, so no timer is needed.
 */
async function ribbon_mounted(host: HTMLElement): Promise<void> {
  await import(RIBBON_MODULE);
  if (!host.querySelector('.sheetwrite-ribbon[role="region"]')) {
    throw new Error("the ribbon did not mount");
  }
}

async function setup(
  read_only = false,
  icons?: IconOverrides,
  ribbon: GridConfig["ribbon"] = true,
  extra: Omit<GridConfig, "ribbon" | "icons"> = {},
) {
  const workbook: Workbook = {
    activeSheet: "s1",
    sheets: [
      {
        id: "s1",
        name: "Sheet",
        rowCount: 3,
        columns: [
          { key: "a", header: "A", type: "number", width: 100 },
          { key: "b", header: "B", type: "number", width: 100 },
        ],
      },
    ],
  };
  const store = new SheetwriteStore(workbook, {
    rowCount: 3,
    columns: { a: [1, 2, 3], b: [4, 5, 6] },
  });
  const host = document.createElement("div");
  Object.defineProperties(host, { clientWidth: { value: 900 }, clientHeight: { value: 500 } });
  document.body.appendChild(host);
  const config: GridConfig = { ...extra, ribbon, ...(icons === undefined ? {} : { icons }) };
  const grid = new GridImpl(host, { workbook, readOnly: read_only, config }, store);
  grids.push(grid);
  await ribbon_mounted(host);

  const control = <T extends HTMLElement = HTMLButtonElement>(
    label: string,
    scope = ".sheetwrite-ribbon",
  ): T => {
    const element = host.querySelector<T>(`${scope} [aria-label="${label}"]`);
    if (element === null) throw new Error(`no ribbon control "${label}"`);
    return element;
  };
  const open_tab = (name: string): void => {
    const tab = [...host.querySelectorAll<HTMLElement>('.sheetwrite-ribbon [role="tab"]')].find(
      (candidate) => candidate.textContent === name,
    );
    if (tab === undefined) throw new Error(`no ribbon tab "${name}"`);

    tab.click();
  };
  const select = (row: number, col: number, end_row = row) =>
    grid.setSelection({
      kind: "range",
      range: { sheet: "s1", start: { row, col }, end: { row: end_row, col } },
    });
  const cell = (row: number, col: number) => store.getCell({ sheet: "s1", row, col });
  const key = (target: HTMLElement, name: string) =>
    target.dispatchEvent(
      new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true }),
    );
  // Enter or Space on a button: a click whose detail is 0.
  const press = (target: HTMLElement) =>
    target.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 0 }));
  return { grid, host, control, openTab: open_tab, select, cell, key, press };
}

it.each(["full", "compact"] as const)(
  "%s ribbon runs commands and follows selection, history and read-only state",
  async (mode) => {
    const { grid, host, control, select, cell, press } = await setup(false, undefined, { mode });
    select(0, 0);
    const undo = control("Undo", ".sheetwrite-ribbon-group-body");
    const bold = control("Bold");
    // A command runs through the async action feedback, which settles in microtasks.
    const settle = async (): Promise<void> => {
      for (let turn = 0; turn < 8; turn += 1) await Promise.resolve();
    };

    expect(host.querySelector(".sheetwrite-ribbon")?.getAttribute("data-mode")).toBe(mode);
    expect(undo.disabled).toBe(true);
    expect(bold.getAttribute("aria-pressed")).toBe("false");
    press(bold);
    await settle();
    expect(cell(0, 0).style.bold).toBe(true);
    expect(bold.getAttribute("aria-pressed")).toBe("true");
    expect(undo.disabled).toBe(false);
    // A1 is bold and A2 is not: Bold shows mixed, as Excel's does.
    select(0, 0, 1);
    expect(bold.getAttribute("aria-pressed")).toBe("mixed");
    select(0, 0);

    press(undo);
    await settle();
    expect(cell(0, 0).style.bold).not.toBe(true);
    select(1, 0);
    expect(bold.getAttribute("aria-pressed")).toBe("false");
    grid.setReadOnly(true);
    expect(bold.disabled).toBe(true);
    expect(control("Find").disabled).toBe(false);
  },
);

it("switches layout without losing a value-box draft or the active tab", async () => {
  const { host, control, openTab: open_tab, press } = await setup();
  const size = control<HTMLInputElement>("Font Size");
  size.value = "14";
  press(control("Compact ribbon"));

  expect(control<HTMLInputElement>("Font Size").value).toBe("14");
  expect(control("Compact ribbon").getAttribute("aria-pressed")).toBe("true");
  open_tab("View");
  press(control("Compact ribbon"));
  expect(host.querySelector('[role="tab"][aria-selected="true"]')?.textContent).toBe("View");
  expect(control("Compact ribbon").getAttribute("aria-pressed")).toBe("false");
});

it("renders the same commands as the toolbar for the same command flags", async () => {
  const flags = { export: true, italic: false, sort: false };
  const { grid, host, openTab: open_tab } = await setup(false, undefined, { mode: "compact" });
  grid.setConfig({ ribbon: true, ...flags });
  await ribbon_mounted(host);

  const ribbon_commands = new Set<string>();
  for (const tab of ["Home", "Insert", "Page Layout", "Formulas", "Data", "Review", "View"]) {
    open_tab(tab);
    for (const element of host.querySelectorAll<HTMLElement>(".sheetwrite-ribbon [data-command]")) {
      if (!element.hidden) ribbon_commands.add(element.dataset.command ?? "");
    }
  }

  const toolbar_host = document.createElement("div");
  document.body.appendChild(toolbar_host);
  const toolbar = createToolbar(toolbar_host, grid, { flags });
  // Commands the grid cannot run now (Insert Function without host functions) are hidden in both.
  const toolbar_commands = [...toolbar.element.querySelectorAll<HTMLElement>("[data-command]")]
    .filter((element) => !element.hidden)
    .map((element) => element.dataset.command ?? "");
  toolbar.destroy();

  expect(new Set(toolbar_commands)).toEqual(ribbon_commands);
  expect(toolbar_commands).toHaveLength(ribbon_commands.size);
  expect(ribbon_commands.has("exportXlsx")).toBe(true);
  expect(ribbon_commands.has("italic")).toBe(false);
  expect(ribbon_commands.has("sortAsc")).toBe(false);
});

it("shows the focus cell's size in points and applies typed points as pixels", async () => {
  const { grid, host, control, select, cell, key } = await setup();
  grid.styleRange(
    { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 1, col: 0 } },
    { fontSize: 16 },
  );
  select(0, 0, 1);
  const size = control<HTMLInputElement>("Font Size");
  expect(size.value).toBe("12");

  size.focus();
  size.value = "14";
  key(size, "Enter");

  const fourteen_points = (14 * 96) / 72;
  expect(cell(0, 0).style.fontSize).toBeCloseTo(fourteen_points);
  expect(cell(1, 0).style.fontSize).toBeCloseTo(fourteen_points);
  expect(size.value).toBe("14");
  expectSame(document.activeElement, host);
});

// A cell with no number format of its own shows its column's, not "General".
it("shows the format a cell displays, its column's when it has none of its own", async () => {
  const { grid, host, select } = await setup();
  grid.applyTransaction({
    patches: [{ op: "setColumn", sheet: "s1", col: 1, patch: { numberFormat: "0.00%" } }],
  });
  grid.styleRange(
    { sheet: "s1", start: { row: 1, col: 1 }, end: { row: 1, col: 1 } },
    { numberFormat: "$#,##0.00" },
  );
  const box = () => {
    const input = host.querySelector<HTMLInputElement>('[aria-label="Number Format"]');
    if (input === null) throw new Error("no Number Format box");
    return input.value;
  };

  select(0, 0);
  expect(box()).toBe("General");
  select(0, 1);
  expect(box()).toBe("Percentage");
  select(1, 1);
  expect(box()).toBe("Currency");
});

it.each(["full", "compact"] as const)(
  "%s ribbon keeps a keyboard menu open across a pending layout frame and returns focus",
  async (mode) => {
    const frames: FrameRequestCallback[] = [];
    const request_frame = spyOn(globalThis, "requestAnimationFrame").mockImplementation(
      (callback) => frames.push(callback),
    );
    try {
      const {
        host,
        control,
        select,
        cell,
        key,
        press,
        openTab: open_tab,
      } = await setup(false, undefined, {
        mode,
      });
      select(0, 0);
      open_tab("Insert");
      open_tab("Home");
      const options = control("Borders options");

      press(options);
      // A tab switch can leave a layout frame behind the user's next key.
      for (const frame of frames.splice(0)) frame(0);
      const menu = host.querySelector(".sheetwrite-ribbon-popup");
      expect(menu?.getAttribute("role")).toBe("menu");
      expect(menu?.getAttribute("aria-label")).toBe("Borders");
      expect(document.activeElement?.textContent).toBe("Bottom Border");

      key(document.activeElement as HTMLElement, "ArrowDown");
      expect(document.activeElement?.textContent).toBe("Top Border");
      press(document.activeElement as HTMLElement);

      expect(cell(0, 0).style.border?.top).toBeDefined();
      expect(cell(0, 0).style.border?.bottom).toBeUndefined();
      expect(host.querySelector(".sheetwrite-ribbon-popup")).toBeNull();
      expectSame(document.activeElement, options);

      press(options);
      key(document.activeElement as HTMLElement, "Escape");
      expect(host.querySelector(".sheetwrite-ribbon-popup")).toBeNull();
      expect(options.getAttribute("aria-expanded")).toBe("false");
      expectSame(document.activeElement, options);
    } finally {
      request_frame.mockRestore();
    }
  },
);

/**
 * Emulate WebKit's focus scroll: it scrolls the document to show a focused
 * element, even in a fixed popup, and the scroll moves `trigger`. Every focus
 * that does not prevent the scroll does so. Returns a function that undoes it.
 */
function emulate_focus_scroll(trigger: HTMLElement): () => void {
  let scrolled = 0;
  Object.defineProperty(trigger, "getBoundingClientRect", {
    configurable: true,
    value: () => new DOMRect(40, 500 - scrolled, 28, 24),
  });
  const focus = HTMLElement.prototype.focus;
  HTMLElement.prototype.focus = function (this: HTMLElement, options?: FocusOptions) {
    focus.call(this, options);
    if (options?.preventScroll === true) return;

    scrolled += 24;
    document.dispatchEvent(new Event("scroll"));
  };
  return () => {
    HTMLElement.prototype.focus = focus;
  };
}

it("keeps a keyboard-opened menu open when focus would scroll the page", async () => {
  const { host, control, key } = await setup();
  const options = control("Borders options");
  const restore = emulate_focus_scroll(options);
  try {
    options.focus({ preventScroll: true });
    key(options, "ArrowDown");
    expect(document.activeElement?.textContent).toBe("Bottom Border");

    key(document.activeElement as HTMLElement, "ArrowDown");
    expect(document.activeElement?.textContent).toBe("Top Border");
    expect(host.querySelector(".sheetwrite-ribbon-popup")?.getAttribute("aria-label")).toBe(
      "Borders",
    );
  } finally {
    restore();
  }
});

it("keeps a folded group open while its list opens and closes, then applies the pick", async () => {
  const { host, control, key, select, cell } = await setup();
  select(0, 0);
  const group_button = host.querySelector<HTMLButtonElement>(
    '.sheetwrite-ribbon-group[aria-label="Number"] .sheetwrite-ribbon-group-button',
  );
  if (group_button === null) throw new Error("no Number group button");
  const click = (target: Element) =>
    target.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 1 }));
  const popups = () => [...host.querySelectorAll(".sheetwrite-ribbon-popup")];
  const restore = emulate_focus_scroll(group_button);
  try {
    click(group_button);
    const list_arrow = host.querySelector(
      '.sheetwrite-ribbon-popup [aria-label="Number Format list"]',
    );
    if (list_arrow === null) throw new Error("group popup does not hold the format box");
    click(list_arrow);
    const option = host.querySelector<HTMLElement>('[role="listbox"] [role="option"]');
    if (option === null) throw new Error("the format list did not open");

    // Escape returns focus into the group popup, which stays open.
    key(option, "Escape");
    expect(popups().map((popup) => popup.getAttribute("role"))).toEqual(["group"]);
    expect(popups()[0]?.contains(document.activeElement)).toBe(true);

    click(list_arrow);
    const percentage = [...host.querySelectorAll('[role="option"]')].find(
      (candidate) => candidate.textContent === "Percentage",
    );
    if (percentage === undefined) throw new Error("no Percentage option");
    click(percentage);
    expect(cell(0, 0).style.numberFormat).toBe("0.00%");
    expect(popups()).toHaveLength(0);
    // The group's controls are back in the ribbon, not lost with the popup.
    expect(group_button.parentElement?.contains(control("Number Format list"))).toBe(true);
  } finally {
    restore();
  }
});

it("keeps a form open when it moves focus to show an error or wrap Tab", async () => {
  const { host, control, openTab: open_tab, select, key, press } = await setup();
  open_tab("Insert");
  select(0, 0);
  const link = control("Link");
  const restore = emulate_focus_scroll(link);
  try {
    press(link);
    const form = host.querySelector<HTMLFormElement>(".sheetwrite-ribbon-popup");
    const field = form?.querySelector("input");
    const ok = form?.querySelector<HTMLButtonElement>('button[type="submit"]');
    if (!form || !field || !ok) throw new Error("the link form did not open");

    field.value = "javascript:alert(1)";
    form.dispatchEvent(new Event("submit", { cancelable: true }));
    expect(form.querySelector('[role="alert"]')?.hasAttribute("hidden")).toBe(false);
    expectSame(document.activeElement, field);

    key(field, "Tab");
    expectSame(document.activeElement, ok);
    key(ok, "Tab");
    expectSame(document.activeElement, field);
    field.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Tab", shiftKey: true, bubbles: true, cancelable: true }),
    );
    expectSame(document.activeElement, ok);
    expectSame(host.querySelector(".sheetwrite-ribbon-popup"), form);
  } finally {
    restore();
  }
});

it("adds a plain http link from the Link form, and still refuses javascript:", async () => {
  const { grid, host, control, openTab: open_tab, select, press } = await setup();
  open_tab("Insert");
  select(0, 0);
  /** Submit `address` in a freshly opened Link form; returns the form. */
  const submit = (address: string): HTMLFormElement => {
    press(control("Link"));
    const form = host.querySelector<HTMLFormElement>(".sheetwrite-ribbon-popup");
    const field = form?.querySelector("input");
    if (!form || !field) throw new Error("the link form did not open");
    field.value = address;
    form.dispatchEvent(new Event("submit", { cancelable: true }));
    return form;
  };

  const refused = submit("javascript:alert(1)");
  expect(refused.querySelector('[role="alert"]')?.hasAttribute("hidden")).toBe(false);
  expect(grid.getHyperlink({ sheet: "s1", row: 0, col: 0 })).toBeNull();
  key_escape(refused);

  submit("http://example.com/legacy");
  expect(grid.getHyperlink({ sheet: "s1", row: 0, col: 0 })?.target).toEqual({
    kind: "external",
    url: "http://example.com/legacy",
  });
});

/** Close an open ribbon popup with Escape. */
function key_escape(popup: HTMLElement): void {
  popup.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
}

it.each([
  ["scroll", document],
  ["resize", window],
] as const)("keeps a menu open for a %s that leaves its trigger in place", async (type, target) => {
  const { host, control, key } = await setup();
  const options = control("Borders options");
  let trigger_top = 500;
  Object.defineProperty(options, "getBoundingClientRect", {
    configurable: true,
    value: () => new DOMRect(40, trigger_top, 28, 24),
  });
  options.focus();
  key(options, "ArrowDown");
  const menu = () => host.querySelector('.sheetwrite-ribbon-popup[aria-label="Borders"]');
  expect(menu()).not.toBeNull();

  // WebKit can deliver the event of a scroll or resize that happened before the menu opened.
  target.dispatchEvent(new Event(type));
  expect(menu()).not.toBeNull();
  expect(document.activeElement?.textContent).toBe("Bottom Border");

  // The trigger moves: the placed menu would be wrong, so it closes.
  trigger_top = 300;
  target.dispatchEvent(new Event(type));
  expect(menu()).toBeNull();
});

it("fills from a palette pick and clears with No Fill", async () => {
  const { host, control, select, cell } = await setup();
  const click = (target: Element) =>
    target.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 1 }));
  const pick = (label: string) => {
    click(control("Fill Color options"));
    const entry = host.querySelector(`.sheetwrite-ribbon-palette [aria-label="${label}"]`);
    if (entry === null) throw new Error(`no palette entry "${label}"`);
    click(entry);
  };

  select(0, 0);
  pick("#c00000");
  expect(cell(0, 0).style.backgroundColor).toBe("#c00000");
  expect(host.querySelector(".sheetwrite-ribbon-popup")).toBeNull();
  // A command ignores a second start while it runs, so let the first pick settle.
  await Promise.resolve();

  pick("No Fill");
  expect(cell(0, 0).style.backgroundColor).toBeUndefined();
});

it("breaks a large label onto at most two lines, only between phrases", async () => {
  const { control, openTab: open_tab } = await setup();
  open_tab("Data");
  const label = (name: string) => control(name).querySelector(".sheetwrite-label")?.textContent;
  // A one-letter word stays with its neighbour; the name and tooltip keep plain spaces.
  expect(label("Sort A to Z")).toBe("Sort\nA to Z");
  expect(control("Sort A to Z").title).toBe("Sort A to Z");
  expect(label("Sort Z to A")).toBe("Sort\nZ to A");
  expect(label("Custom Sort")).toBe("Custom\nSort");
  expect(label("Data Validation")).toBe("Data\nValidation");
  // One word stays whole, and a small button's label stays on one line.
  expect(label("Relationships")).toBe("Relationships");
  expect(label("Sort View A to Z")).toBe("Sort View A to Z");
});

it("names a folded group on at most two lines, never stranding a one-letter word", async () => {
  const { host, openTab: open_tab } = await setup();
  open_tab("Data");
  const folded = (group: string) =>
    host.querySelector(
      `.sheetwrite-ribbon-group[aria-label="${group}"] > .sheetwrite-ribbon-group-button .sheetwrite-label`,
    )?.textContent;
  expect(folded("Get & Transform Data")).toBe("Get & Transform\nData");
  expect(folded("Queries & Connections")).toBe("Queries\n& Connections");
  expect(folded("Sort & Filter")).toBe("Sort\n& Filter");
  expect(folded("Data Tools")).toBe("Data\nTools");
  open_tab("Home");
  expect(folded("Clipboard")).toBe("Clipboard");
  // The line feed is not part of the name.
  const button = host.querySelector<HTMLElement>(
    '.sheetwrite-ribbon-group[aria-label="Clipboard"] > .sheetwrite-ribbon-group-button',
  );
  expect(button?.getAttribute("aria-label")).toBe("Clipboard");
});

it("disables editing controls while read-only but keeps view controls", async () => {
  const { grid, host, select, key, press } = await setup(true);
  select(0, 0);
  const find = (selector: string): HTMLButtonElement => {
    const element = host.querySelector<HTMLButtonElement>(selector);
    if (element === null) throw new Error(`nothing matches ${selector}`);
    return element;
  };
  const tab = (label: string): HTMLButtonElement => {
    const tabs = [...host.querySelectorAll<HTMLButtonElement>('[role="tab"]')];
    const match = tabs.find((candidate) => candidate.textContent === label);
    if (match === undefined) throw new Error(`no ${label} tab`);
    return match;
  };
  // Only the visible tab's panel: Home and View both exist once visited.
  const control = (label: string) =>
    find(`.sheetwrite-ribbon-panel:not([hidden]) [aria-label="${label}"]`);

  expect(control("Bold").disabled).toBe(true);
  expect(control("Paste").disabled).toBe(true);
  expect(control("Find").disabled).toBe(false);

  grid.setReadOnly(false);
  expect(control("Bold").disabled).toBe(false);

  key(tab("Home"), "End");
  expect(tab("View").getAttribute("aria-selected")).toBe("true");
  expectSame(document.activeElement, tab("View"));
  grid.setReadOnly(true);
  press(control("Zoom In"));
  expect(control("Zoom In").disabled).toBe(false);
  expect(find(".sheetwrite-ribbon-panel:not([hidden]) output").textContent).toBe("110%");
  expect(grid.getZoom()).toBeCloseTo(1.1);
});

it("zooms with one readout that resets to 100% and is disabled there", async () => {
  const { grid, host, control, openTab: open_tab, press } = await setup();
  open_tab("View");

  const scope = ".sheetwrite-ribbon-panel:not([hidden])";
  const group = (): HTMLElement => {
    const element = host.querySelector<HTMLElement>(`${scope} .sheetwrite-ribbon-zoom`);
    if (element === null) throw new Error("no zoom group");

    return element;
  };

  // The step buttons show icons only, so the percent is the group's only text.
  expect(group().textContent).toBe("100%");
  expect(control("100%, zoom to 100%", scope).disabled).toBe(true);

  press(control("Zoom In", scope));
  press(control("Zoom In", scope));
  expect(group().textContent).toBe("120%");
  expect(control("120%, zoom to 100%", scope).disabled).toBe(false);

  press(control("120%, zoom to 100%", scope));
  expect(grid.getZoom()).toBe(1);
  expect(group().textContent).toBe("100%");
  expect(control("100%, zoom to 100%", scope).disabled).toBe(true);
});

it("opens on Home when the File tab shows, as Excel does", async () => {
  const { host } = await setup(false, undefined, true, { keyboardSettings: true });
  const tabs = [...host.querySelectorAll<HTMLElement>('.sheetwrite-ribbon [role="tab"]')];
  const file = tabs.find((tab) => tab.textContent === "File");
  const home = tabs.find((tab) => tab.textContent === "Home");
  if (file === undefined || home === undefined) throw new Error("no File or Home tab");
  expect(file.hidden).toBe(false);
  // Identity checks: a failing toBe on DOM nodes prints whole elements, which is slow.
  expectSame(tabs[0], file);

  const selected = host.querySelector('.sheetwrite-ribbon [role="tab"][aria-selected="true"]');
  expect(selected?.textContent).toBe("Home");
  expectSame(selected, home);
  const panel = host.querySelector(".sheetwrite-ribbon-panel:not([hidden])");
  expect(panel?.getAttribute("aria-labelledby")).toBe(home.id);
  expect(home.tabIndex).toBe(0);
  expect(file.tabIndex).toBe(-1);
});

it("places an add-on's group in its tab, after the group it follows, and in the toolbar", async () => {
  await initSheetwrite({ addons: [dashboardsAddon()] });
  const { grid, host, openTab: open_tab } = await setup();
  open_tab("Insert");

  const groups = [
    ...host.querySelectorAll<HTMLElement>(
      ".sheetwrite-ribbon-panel:not([hidden]) .sheetwrite-ribbon-group",
    ),
  ].map((group) => group.getAttribute("aria-label"));
  expect(groups.slice(groups.indexOf("Charts"), groups.indexOf("Charts") + 3)).toEqual([
    "Charts",
    "Dashboard",
    "Filters",
  ]);
  const toolbar = createToolbar(document.body.appendChild(document.createElement("div")), grid);
  expect(toolbar.element.querySelector('[data-command="newDashboard"]')).not.toBeNull();
  toolbar.destroy();
});

it("gives the grid the panel's height back when minimized", async () => {
  const { host, key } = await setup();
  const ribbon = host.querySelector<HTMLElement>('.sheetwrite-ribbon[role="region"]');
  const home = host.querySelector<HTMLElement>('[role="tab"]');
  if (ribbon === null || home === null) throw new Error("grid not mounted");
  expect(ribbon.dataset.minimized).toBeUndefined();

  // ribbon.css drops a minimized ribbon to its tab row; the grid reads that height.
  home.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
  expect(ribbon.dataset.minimized).toBe("true");
  expect(host.querySelector(".sheetwrite-ribbon-panel:not([hidden])")).toBeNull();

  home.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
  expect(ribbon.dataset.minimized).toBe("false");
  expect(host.querySelector(".sheetwrite-ribbon-panel:not([hidden])")).not.toBeNull();

  home.focus();
  key(home, "Escape");
  expectSame(document.activeElement, host);
});

it("moves the tabs that do not fit into a More tabs menu instead of cutting one off", async () => {
  const { host, openTab: open_tab, press } = await setup();
  const list = host.querySelector<HTMLElement>('.sheetwrite-ribbon [role="tablist"]');
  const more = host.querySelector<HTMLButtonElement>('.sheetwrite-ribbon [aria-label="More tabs"]');
  if (list === null || more === null) throw new Error("ribbon not mounted");
  const tabs = [...list.querySelectorAll<HTMLElement>('[role="tab"]')].filter((tab) => !tab.hidden);
  const names = (elements: readonly HTMLElement[]) => elements.map((tab) => tab.textContent);
  const in_row = () => tabs.filter((tab) => tab.dataset.overflow === undefined);
  // Every tab is 60 px wide, and the row has room for three.
  let room = 180;
  Object.defineProperties(list, {
    clientWidth: { configurable: true, get: () => room },
    scrollWidth: { configurable: true, get: () => in_row().length * 60 },
  });
  expect(tabs.length).toBeGreaterThan(3);

  open_tab(tabs[0]!.textContent ?? "");
  expect(names(in_row())).toEqual(names(tabs.slice(0, 3)));
  expect(more.hidden).toBe(false);

  press(more);
  const items = [
    ...host.querySelectorAll<HTMLElement>(
      '[role="menu"][aria-label="More tabs"] [role="menuitem"]',
    ),
  ];
  expect(names(items)).toEqual(names(tabs.slice(3)));
  // Picking the last tab selects it and keeps it in the row, in tab order.
  const last = tabs.at(-1)!;
  press(items.at(-1)!);
  expect(last.getAttribute("aria-selected")).toBe("true");
  expectSame(document.activeElement, last);
  expect(names(in_row())).toEqual(names([...tabs.slice(0, 2), last]));
  expect(host.querySelector('[role="menu"][aria-label="More tabs"]')).toBeNull();

  // With room for every tab, the menu button goes away.
  room = 1_000;
  open_tab(tabs[0]!.textContent ?? "");
  expect(names(in_row())).toEqual(names(tabs));
  expect(more.hidden).toBe(true);
});

it("holds a compact ribbon's place before its chunk mounts, so the grid never moves", async () => {
  const workbook: Workbook = {
    activeSheet: "s1",
    sheets: [
      {
        id: "s1",
        name: "Sheet",
        rowCount: 1,
        columns: [{ key: "a", header: "A", type: "number", width: 100 }],
      },
    ],
  };
  const host = document.createElement("div");
  Object.defineProperties(host, { clientWidth: { value: 900 }, clientHeight: { value: 500 } });
  document.body.appendChild(host);
  const config: GridConfig = { ribbon: { mode: "compact" } };
  const grid = new GridImpl(host, { workbook, config }, new SheetwriteStore(workbook));
  grids.push(grid);

  // In the first frame an empty stand-in takes the compact ribbon's height
  // from ribbon.css; the ribbon replaces it once mounted.
  const placeholder = host.querySelector<HTMLElement>(".sheetwrite-chrome-placeholder");
  expect(placeholder?.dataset.chrome).toBe("ribbon");
  expect(placeholder?.dataset.mode).toBe("compact");
  expect(placeholder?.getAttribute("aria-hidden")).toBe("true");
  await ribbon_mounted(host);
  expect(placeholder?.isConnected).toBe(false);
  expect(host.querySelector(".sheetwrite-chrome-placeholder")).toBeNull();
  expect(host.querySelector(".sheetwrite-ribbon")?.getAttribute("data-mode")).toBe("compact");
});

it("holds the ribbon's place in the layout its mode and the host width pick", () => {
  const mode = (config: Parameters<typeof chromePlaceholder>[0], width: number) =>
    chromePlaceholder(config, width).dataset.mode;
  expect(mode({}, 300)).toBe("full");
  expect(mode({ mode: "compact" }, 1_600)).toBe("compact");
  expect(mode({ mode: "auto" }, 767)).toBe("compact");
  expect(mode({ mode: "auto" }, 768)).toBe("full");
  expect(mode({ mode: "auto", compactWidth: 1_000 }, 900)).toBe("compact");
  expect(chromePlaceholder(null, 300).dataset.chrome).toBe("toolbar");
});

it("replaces a glyph in every ribbon control that shows it, by glyph name", async () => {
  const custom = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  custom.setAttribute("data-icon", "custom-bold");
  const {
    host,
    control,
    openTab: open_tab,
    select,
    press,
  } = await setup(false, {
    bold: custom,
    hideRows: "HR",
  });

  // A node override is cloned into its button; untouched glyphs stay sheet crops.
  expect(control("Bold").querySelector("svg[data-icon=custom-bold]")).not.toBeNull();
  expect(control("Italic").querySelector(".sheetwrite-icon[data-icon=italic]")).not.toBeNull();

  // Hide Rows is a ribbon-only command: the Format menu item and the Data tab
  // button both take the override, and neither keeps the sheet glyph.
  // Edit commands are disabled until a cell is selected, as in the other menu tests.
  select(0, 0);
  press(control("Format"));
  const menu_item = [
    ...host.querySelectorAll<HTMLElement>('.sheetwrite-ribbon-popup [role="menuitem"]'),
  ].find((item) => item.textContent?.includes("Hide Rows"));
  expect(menu_item?.querySelector(".sheetwrite-icon-slot")?.textContent).toBe("HR");
  open_tab("Data");
  const hide_rows = control("Hide Rows");
  expect(hide_rows.querySelector(".sheetwrite-icon-slot")?.textContent).toBe("HR");
  expect(hide_rows.querySelector(".sheetwrite-icon")).toBeNull();
});

it("offers Excel's cell dialogs in the Cells menus", async () => {
  const { host, control, select, press } = await setup();
  select(0, 0);
  const offered = (["Insert", "Delete", "Format"] as const).map((menu) => {
    // Home › Cells; the Insert tab shares the name "Insert".
    press(control(menu, ".sheetwrite-ribbon-group-body"));
    const label = `${menu} Cells…`;
    return [
      ...host.querySelectorAll<HTMLElement>('.sheetwrite-ribbon-popup [role="menuitem"]'),
    ].some((candidate) => candidate.textContent?.includes(label));
  });
  expect(offered).toEqual([true, true, true]);
});

it("keeps an Escape pressed in a field the focus moved to after a popup opened", () => {
  const popup_host = document.createElement("div");
  const trigger = document.createElement("button");
  const elsewhere = document.createElement("input");
  document.body.append(popup_host, trigger, elsewhere);
  const popup = new RibbonPopup(popup_host);
  try {
    // A tap opens the popup and leaves the focus where it was, on the trigger here.
    trigger.focus();
    popup.open(trigger, document.createElement("div"), {
      label: "More",
      role: "menu",
      focus: false,
    });
    const heard: string[] = [];
    elsewhere.addEventListener("keydown", (event) => heard.push(event.key));
    const escape = (target: HTMLElement) =>
      target.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }),
      );

    // Another grid's formula bar, focused since, keeps its Escape.
    elsewhere.focus();
    escape(elsewhere);
    expect(heard).toEqual(["Escape"]);
    expect(popup.isOpen(trigger)).toBe(true);

    // From where the popup opened, Escape closes it.
    trigger.focus();
    escape(trigger);
    expect(popup.isOpen(trigger)).toBe(false);
  } finally {
    popup.destroy();
  }
});

it("shows a failed placement command in its form instead of rejecting", async () => {
  const { grid } = await setup();
  const popup_host = document.createElement("div");
  document.body.appendChild(popup_host);
  const submitted = Promise.withResolvers<string | null>();
  const view = renderControl(
    {
      kind: "placement",
      id: "pivotTable",
      label: "PivotTable",
      icon: "clear",
      unavailable: () => null,
      submit: () => submitted.promise,
    },
    {
      grid,
      popup: new RibbonPopup(popup_host),
      focus: () => {
        throw new Error("a placement form never reads the focus style");
      },
      focusGrid: () => {},
      run: (_key, command) => command(),
    },
  );
  popup_host.appendChild(view.element);
  if (!(view.element instanceof HTMLButtonElement)) throw new Error("expected a trigger button");
  view.element.click();
  const form = popup_host.querySelector("form");
  if (form === null) throw new Error("the placement form did not open");

  form.dispatchEvent(new Event("submit", { cancelable: true }));
  submitted.reject(new Error("the panel chunk failed to load"));
  // The submit handler awaits the rejected promise, then runs its catch.
  for (let turn = 0; turn < 4; turn++) await Promise.resolve();

  const error = form.querySelector<HTMLElement>(".sheetwrite-ribbon-form-error");
  expect(error?.hidden).toBe(false);
  expect(error?.textContent).toContain("the panel chunk failed to load");
});

it("steps a number field by Excel's step with its spin buttons and Up and Down, its unit after the box", async () => {
  const { grid } = await setup();
  const popup_host = document.createElement("div");
  document.body.appendChild(popup_host);
  let inches = 0.26;
  const view = renderControl(
    {
      kind: "field",
      id: "slicerButtonHeight",
      label: "Height",
      chars: 6,
      availability: "view",
      spin: { step: 0.01, unit: '"' },
      read: () => inches.toFixed(2),
      apply: (_grid, text) => {
        inches = Number(text);
        return null;
      },
    },
    {
      grid,
      popup: new RibbonPopup(popup_host),
      focus: () => ({}) as never,
      focusGrid: () => {},
      run: (_key, command) => command(),
    },
  );
  popup_host.appendChild(view.element);
  view.refresh({ state: () => ({ disabled: false }) as never, focus: {} as never });
  const input = view.element.querySelector("input");
  if (input === null) throw new Error("no box");
  // The unit shows after the box, not in its text.
  expect(input.value).toBe("0.26");
  expect(view.element.querySelector(".sheetwrite-ribbon-field-unit")?.textContent).toBe('"');
  view.element.querySelector<HTMLButtonElement>('[aria-label="Increase Height"]')?.click();
  expect([inches, input.value]).toEqual([0.27, "0.27"]);
  input.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true }));
  input.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true }));
  expect([inches, input.value]).toEqual([0.25, "0.25"]);
  popup_host.remove();
});

/** What the Conditional Formatting rows use of a ribbon test grid. */
interface MenuHarness {
  readonly host: HTMLElement;
  readonly grid: GridImpl;
  readonly control: (label: string) => HTMLButtonElement;
  readonly press: (target: HTMLElement) => boolean;
}

/** Home › Conditional Formatting's rows, and the active sheet's rules. */
function conditional_formatting({ host, grid, control, press }: MenuHarness): {
  open: () => void;
  row: (label: string) => HTMLElement;
  rules: () => readonly ConditionalFormatRule[];
} {
  return {
    open: () => press(control("Conditional Formatting")),
    row: (label) => {
      const row = [
        ...host.querySelectorAll<HTMLElement>('.sheetwrite-ribbon-popup [role="menuitem"]'),
      ].find((candidate) => candidate.textContent === label);
      if (row === undefined) throw new Error(`no menu row "${label}"`);
      return row;
    },
    rules: () =>
      grid.store.getWorkbook().sheets.find((sheet) => sheet.id === "s1")?.conditionalFormats ?? [],
  };
}

const area = (r0: number, c0: number, r1 = r0, c1 = c0) => ({
  sheet: "s1",
  start: { row: r0, col: c0 },
  end: { row: r1, col: c1 },
});

it("applies Excel's conditional-format presets from submenus, and clears rules from the selected cells", async () => {
  const harness = await setup();
  const { host, select, press, key } = harness;
  const menu = conditional_formatting(harness);
  select(0, 0, 2);
  menu.open();
  const data_bars = menu.row("Data Bars");
  expect(data_bars.getAttribute("aria-haspopup")).toBe("menu");
  // ArrowRight opens the submenu beside its row, with focus on its first row.
  data_bars.focus();
  key(data_bars, "ArrowRight");
  expect(data_bars.getAttribute("aria-expanded")).toBe("true");
  expect(document.activeElement?.textContent).toBe("Blue Data Bar (Gradient Fill)");
  // ArrowLeft goes back to the row; the submenu closes.
  key(document.activeElement as HTMLElement, "ArrowLeft");
  expect(document.activeElement).toBe(data_bars);
  expect(data_bars.getAttribute("aria-expanded")).toBe("false");

  press(data_bars);
  press(menu.row("Blue Data Bar (Gradient Fill)"));
  expect(host.querySelector(".sheetwrite-ribbon-popup")).toBeNull();
  expect(menu.rules()).toEqual([
    {
      range: area(0, 0, 2, 0),
      when: {
        kind: "dataBar",
        min: { type: "autoMin" },
        max: { type: "autoMax" },
        color: "#638EC6",
        borderColor: "#638EC6",
      },
      style: {},
    },
  ]);

  // Verified in Excel 16.0.20625: Solid Fill over the same cells replaces the
  // gradient data bar instead of adding a second one.
  menu.open();
  press(menu.row("Data Bars"));
  press(menu.row("Blue Data Bar (Solid Fill)"));
  expect(menu.rules().map((rule) => rule.when)).toEqual([
    {
      kind: "dataBar",
      min: { type: "autoMin" },
      max: { type: "autoMax" },
      color: "#638EC6",
      gradient: false,
    },
  ]);

  // A new rule comes first, as Excel puts it at the top of Manage Rules.
  menu.open();
  press(menu.row("Color Scales"));
  press(menu.row("Green - Yellow - Red Color Scale"));
  expect(menu.rules().map((rule) => rule.when.kind)).toEqual(["colorScale", "dataBar"]);
  expect(menu.rules()[0]?.when).toEqual({
    kind: "colorScale",
    points: [
      { type: "min", color: "#F8696B" },
      { type: "percentile", value: 50, color: "#FFEB84" },
      { type: "max", color: "#63BE7B" },
    ],
  });

  // Clearing A2 leaves each rule over A1 and A3, as one rule. Verified in
  // Excel 16.0.20625: a data bar or colour scale lists a first area of one
  // cell last, so Applies to reads A3,A1.
  select(1, 0);
  menu.open();
  press(menu.row("Clear Rules"));
  press(menu.row("Clear Rules from Selected Cells"));
  expect(menu.rules().map((rule) => [rule.range, rule.ranges])).toEqual([
    [area(2, 0), [area(0, 0)]],
    [area(2, 0), [area(0, 0)]],
  ]);

  menu.open();
  press(menu.row("Clear Rules"));
  press(menu.row("Clear Rules from Entire Sheet"));
  expect(menu.rules()).toEqual([]);
});

it("adds a Highlight Cells rule from Excel's dialog, its typed formula written for the rule's top-left cell", async () => {
  const harness = await setup();
  const { host, grid, press } = harness;
  const menu = conditional_formatting(harness);
  // A1:A3 with A3 active: Excel reads a typed reference from the active cell.
  grid.setSelection({
    kind: "range",
    range: area(0, 0, 2, 0),
    active: { sheet: "s1", row: 2, col: 0 },
  });
  menu.open();
  press(menu.row("Highlight Cells Rules"));
  press(menu.row("Greater Than…"));
  const dialog = await highlight_dialog(host, "Greater Than");
  const value = dialog.querySelector<HTMLInputElement>("input");
  if (value === null) throw new Error("no value box");
  const ok = [...dialog.querySelectorAll("button")].find((button) => button.textContent === "OK");
  // A cleared box keeps the dialog open with Excel's message.
  value.value = "";
  ok?.click();
  expect(dialog.isConnected).toBe(true);
  expect(dialog.querySelector(".sheetwrite-dialog-error")?.textContent).toBe("Enter a value.");

  value.value = "=B3";
  ok?.click();
  for (let turn = 0; turn < 8; turn += 1) await Promise.resolve();
  expect(dialog.isConnected).toBe(false);
  expect(menu.rules()).toEqual([
    {
      range: area(0, 0, 2, 0),
      when: { kind: "compare", operator: "greaterThan", value: "=B1" },
      style: { backgroundColor: "#FFC7CE", color: "#9C0006" },
    },
  ]);
});

it("previews a rule on the sheet while its dialog is open: Cancel clears it, OK keeps it as one undo step", async () => {
  const harness = await setup();
  const { host, grid, press, select } = harness;
  const menu = conditional_formatting(harness);
  const fill_at = (row: number): string | undefined => {
    const view = grid.store.getVisibleWindow("s1", { start: row, end: row + 1 }, [0]);
    const id = view.styleIds[0];
    return id === undefined ? undefined : view.styles[id]?.backgroundColor;
  };
  const greater_than = async (typed: string): Promise<HTMLDialogElement> => {
    menu.open();
    press(menu.row("Highlight Cells Rules"));
    press(menu.row("Greater Than…"));
    const dialog = await highlight_dialog(host, "Greater Than");
    const value = dialog.querySelector<HTMLInputElement>("input");
    if (value === null) throw new Error("no value box");
    value.value = typed;
    value.dispatchEvent(new Event("input", { bubbles: true }));
    return dialog;
  };
  // A1:A3 holds 1, 2 and 3.
  select(0, 0, 2);

  const cancelled = await greater_than("1");
  expect([fill_at(0), fill_at(1), fill_at(2)]).toEqual([undefined, "#FFC7CE", "#FFC7CE"]);
  expect(menu.rules()).toEqual([]);
  dialog_button(cancelled, "Cancel").click();
  for (let turn = 0; turn < 8; turn += 1) await Promise.resolve();
  expect([fill_at(1), fill_at(2)]).toEqual([undefined, undefined]);

  const accepted = await greater_than("2");
  expect([fill_at(1), fill_at(2)]).toEqual([undefined, "#FFC7CE"]);
  dialog_button(accepted, "OK").click();
  for (let turn = 0; turn < 8; turn += 1) await Promise.resolve();
  expect(menu.rules().map((rule) => rule.when)).toEqual([
    { kind: "compare", operator: "greaterThan", value: 2 },
  ]);
  expect(fill_at(2)).toBe("#FFC7CE");
  grid.undo();
  expect(menu.rules()).toEqual([]);
  expect(fill_at(2)).toBeUndefined();
});

it("opens Greater Than, Less Than, Between and Equal To on values from the selection, so the rule shows at once", async () => {
  const harness = await setup();
  const { host, press, select } = harness;
  const menu = conditional_formatting(harness);
  const opened = async (row: string, title: string): Promise<HTMLDialogElement> => {
    menu.open();
    press(menu.row("Highlight Cells Rules"));
    press(menu.row(row));
    return highlight_dialog(host, title);
  };
  const boxes = (dialog: HTMLDialogElement): string[] =>
    [...dialog.querySelectorAll<HTMLInputElement>("input")].map((box) => box.value);
  // A1:A3 holds 1, 2 and 3, with A1 active: Greater Than, Less Than and Equal
  // To open on the midpoint of the lowest and highest numbers, Between on the
  // points a quarter and three quarters of the way, and Text that Contains
  // empty, as the active cell holds no text (each as Excel 16.0.20625 does).
  select(0, 0, 2);
  const expected: readonly (readonly [string, string, readonly string[]])[] = [
    ["Greater Than…", "Greater Than", ["2"]],
    ["Less Than…", "Less Than", ["2"]],
    ["Between…", "Between", ["1.5", "2.5"]],
    ["Equal To…", "Equal To", ["2"]],
    ["Text that Contains…", "Text That Contains", [""]],
  ];
  for (const [row, title, values] of expected) {
    const dialog = await opened(row, title);
    expect(boxes(dialog)).toEqual([...values]);
    dialog_button(dialog, "Cancel").click();
    for (let turn = 0; turn < 8; turn += 1) await Promise.resolve();
  }
});

it("drills a submenu in place of its menu, with Back, on a touch screen", async () => {
  const harness = await setup();
  const { host, press } = harness;
  const menu = conditional_formatting(harness);
  const touch = spyOn(globalThis, "matchMedia").mockImplementation(
    (query: string) => ({ matches: query.includes("coarse"), media: query }) as MediaQueryList,
  );
  try {
    menu.open();
    press(menu.row("Top/Bottom Rules"));
    const popups = [...host.querySelectorAll<HTMLElement>(".sheetwrite-ribbon-popup")];
    expect(popups.map((popup) => popup.getAttribute("aria-label"))).toEqual([
      "Conditional Formatting",
      "Top/Bottom Rules",
    ]);
    expect(popups[0]?.style.visibility).toBe("hidden");
    expect(popups[1]?.querySelector(".sheetwrite-ribbon-back")).not.toBeNull();
    // Focus skips Back: the next press acts on the list.
    expect(document.activeElement?.textContent).toBe("Top 10 Items…");
  } finally {
    touch.mockRestore();
  }
});

/**
 * The rule dialogs load on first use, with the grid's dialog code: wait for
 * those chunks and the dialog they open.
 */
async function rule_dialogs_loaded(): Promise<void> {
  await Promise.all([
    import("../src/conditional-rules-dialog.js"),
    import("../src/dialog.js"),
    import("../src/dialog-fields.js"),
  ]);
  for (let turn = 0; turn < 12; turn += 1) await Promise.resolve();
}

/**
 * A Highlight Cells Rules dialog, once it opens: it loads on first use, with
 * the grid's dialog code, after it reads the selection's numbers.
 */
async function highlight_dialog(host: HTMLElement, title: string): Promise<HTMLDialogElement> {
  await Promise.all([
    import("../src/conditional-format-dialog.js"),
    import("../src/dialog.js"),
    import("../src/selection-summary.js"),
  ]);
  const open = () =>
    [...host.querySelectorAll("dialog")].find(
      (dialog) =>
        dialog.open && dialog.querySelector(".sheetwrite-dialog-title")?.textContent === title,
    );
  for (let turn = 0; turn < 100 && open() === undefined; turn += 1) await Promise.resolve();
  return top_dialog(host, title);
}

function top_dialog(host: HTMLElement, title: string): HTMLDialogElement {
  const dialog = [...host.querySelectorAll("dialog")].at(-1);
  const heading = dialog?.querySelector(".sheetwrite-dialog-title")?.textContent;
  if (dialog === undefined || heading !== title) throw new Error(`"${title}" is not open`);
  return dialog;
}

function dialog_button(dialog: HTMLElement, label: string): HTMLButtonElement {
  const button = [...dialog.querySelectorAll("button")].find(
    (candidate) => candidate.textContent === label,
  );
  if (button === undefined) throw new Error(`no "${label}" button`);
  return button;
}

it("adds a rule from New Rule…, nesting Format Cells, its formula written for the rule's top-left cell", async () => {
  const harness = await setup();
  const { host, grid, press } = harness;
  const menu = conditional_formatting(harness);
  grid.setSelection({
    kind: "range",
    range: area(0, 0, 2, 0),
    active: { sheet: "s1", row: 2, col: 0 },
  });
  menu.open();
  press(menu.row("New Rule…"));
  await rule_dialogs_loaded();
  const dialog = top_dialog(host, "New Formatting Rule");
  const formula_type = [...dialog.querySelectorAll<HTMLElement>('[role="option"]')].find(
    (option) => option.textContent === "Use a formula to determine which cells to format",
  );
  formula_type?.click();
  const formula = dialog.querySelector<HTMLInputElement>('input[aria-label="Formula"]');
  if (formula === null) throw new Error("no formula box");

  // Format… opens Format Cells over the rule dialog, which stays open.
  dialog_button(dialog, "Format…").click();
  await import("../src/format-cells.js");
  for (let turn = 0; turn < 12; turn += 1) await Promise.resolve();
  const format = top_dialog(host, "Format Cells");
  dialog_button(format, "Cancel").click();
  expect(format.isConnected).toBe(false);
  expect(dialog.isConnected).toBe(true);

  dialog_button(dialog, "OK").click();
  expect(dialog.querySelector(".sheetwrite-dialog-error")?.textContent).toBe(
    "Enter a formula that starts with =.",
  );
  formula.value = "=A3>1";
  dialog_button(dialog, "OK").click();
  for (let turn = 0; turn < 8; turn += 1) await Promise.resolve();
  expect(dialog.isConnected).toBe(false);
  expect(menu.rules()).toEqual([
    { range: area(0, 0, 2, 0), when: { kind: "formula", source: "=A1>1" }, style: {} },
  ]);

  // Data Bars › More Rules… opens on the Data Bar format style.
  menu.open();
  press(menu.row("Data Bars"));
  press(menu.row("More Rules…"));
  await rule_dialogs_loaded();
  const more = top_dialog(host, "New Formatting Rule");
  expect(more.querySelector('[aria-label="Format Style"]')?.textContent).toContain("Data Bar");
  dialog_button(more, "Cancel").click();
});

it("manages rules as Excel's Rules Manager: order, Applies to, Stop If True, delete, then OK", async () => {
  const harness = await setup();
  const { host, grid, press, select } = harness;
  const menu = conditional_formatting(harness);
  grid.setConditionalFormats([
    { range: area(0, 0, 2, 0), when: { kind: "greaterThan", value: 2 }, style: { bold: true } },
    { range: area(0, 1), when: { kind: "formula", source: "=B1>4" }, style: { italic: true } },
    { range: area(2, 1), when: { kind: "duplicates" }, style: {} },
  ]);
  select(0, 0);
  menu.open();
  press(menu.row("Manage Rules…"));
  await rule_dialogs_loaded();
  const dialog = top_dialog(host, "Conditional Formatting Rules Manager");
  const rows = () => [...dialog.querySelectorAll<HTMLElement>('[role="row"]')].slice(1);
  const rule_names = () =>
    rows().map((line) => line.querySelector('[role="gridcell"]')?.textContent);
  // Current Selection shows only the rules on A1.
  expect(rule_names()).toEqual(["Cell Value > 2"]);
  const scope = dialog.querySelector<HTMLButtonElement & { value: string }>(
    '[aria-label="Show formatting rules for"]',
  );
  if (scope === null) throw new Error("no scope list");
  scope.value = "sheet";
  scope.dispatchEvent(new Event("change", { bubbles: true }));
  // As in Excel, a formula shows written for the active cell: B1's =B1>4 reads =A1>4 from A1.
  expect(rule_names()).toEqual(["Cell Value > 2", "Formula: =A1>4", "Duplicate Values"]);

  rows()[1]?.click();
  dialog_button(dialog, "Move Up").click();
  expect(rule_names()).toEqual(["Formula: =A1>4", "Cell Value > 2", "Duplicate Values"]);
  rows()[2]?.click();
  dialog_button(dialog, "Delete Rule").click();
  const applies = rows()[1]?.querySelector<HTMLInputElement>('input[aria-label="Applies to"]');
  expect(applies?.value).toBe("=$A$1:$A$3");
  if (applies) {
    applies.value = "=$A$1,$A$3";
    applies.dispatchEvent(new Event("change", { bubbles: true }));
  }
  const stop = rows()[1]?.querySelector<HTMLInputElement>('input[aria-label="Stop If True"]');
  stop?.click();

  dialog_button(dialog, "OK").click();
  for (let turn = 0; turn < 8; turn += 1) await Promise.resolve();
  expect(dialog.isConnected).toBe(false);
  expect(menu.rules()).toEqual([
    { range: area(0, 1), when: { kind: "formula", source: "=B1>4" }, style: { italic: true } },
    {
      range: area(0, 0),
      ranges: [area(2, 0)],
      when: { kind: "greaterThan", value: 2 },
      style: { bold: true },
      stopIfTrue: true,
    },
  ]);
});

it("keeps every rule type as it is through Edit Formatting Rule and OK, and duplicates a rule after itself", async () => {
  const harness = await setup();
  const { host, grid, press, select } = harness;
  const menu = conditional_formatting(harness);
  const predicates: ConditionalFormatRule["when"][] = [
    {
      kind: "colorScale",
      points: [
        { type: "min", color: "#F8696B" },
        { type: "percentile", value: 50, color: "#FFEB84" },
        { type: "max", color: "#63BE7B" },
      ],
    },
    {
      kind: "dataBar",
      min: { type: "autoMin" },
      max: { type: "number", value: 9 },
      color: "#638EC6",
      gradient: false,
      direction: "rightToLeft",
      showValue: false,
    },
    {
      kind: "iconSet",
      icons: "3Arrows",
      thresholds: [
        { type: "percent", value: 0 },
        { type: "percent", value: 33 },
        { type: "number", value: 5, operator: ">" },
      ],
      reverse: true,
    },
    { kind: "compare", operator: "between", min: 1, max: "=$B$1" },
    { kind: "compare", operator: "notEqual", value: '="x"' },
    { kind: "text", operator: "beginsWith", text: "N" },
    { kind: "contains", text: "late" },
    { kind: "date", period: "lastWeek" },
    { kind: "equal", value: null },
    { kind: "noBlanks" },
    { kind: "errors" },
    { kind: "top", rank: 3, percent: true, bottom: true },
    { kind: "average", below: true, stdDev: 2 },
    { kind: "unique" },
    { kind: "formula", source: "=$A1>2" },
  ];
  const rules: ConditionalFormatRule[] = predicates.map((when) => ({
    range: area(0, 0, 2, 0),
    when,
    style:
      when.kind === "colorScale" || when.kind === "dataBar" || when.kind === "iconSet"
        ? {}
        : { bold: true },
  }));
  grid.setConditionalFormats(rules);
  select(0, 0);
  menu.open();
  press(menu.row("Manage Rules…"));
  await rule_dialogs_loaded();
  const manager = top_dialog(host, "Conditional Formatting Rules Manager");
  const rows = () => [...manager.querySelectorAll<HTMLElement>('[role="row"]')].slice(1);
  for (let index = 0; index < rules.length; index += 1) {
    rows()[index]?.click();
    dialog_button(manager, "Edit Rule…").click();
    for (let turn = 0; turn < 4; turn += 1) await Promise.resolve();
    const editor = top_dialog(host, "Edit Formatting Rule");
    dialog_button(editor, "OK").click();
    for (let turn = 0; turn < 4; turn += 1) await Promise.resolve();
    expect(editor.isConnected).toBe(false);
  }
  rows()[0]?.click();
  dialog_button(manager, "Duplicate Rule").click();
  expect(rows()).toHaveLength(rules.length + 1);
  dialog_button(manager, "Move Down").click();
  dialog_button(manager, "Apply").click();
  expect(manager.isConnected).toBe(true);
  // The copy follows the first rule and is selected; Move Down takes it past the data bar.
  expect(menu.rules()).toEqual([...rules.slice(0, 2), ...rules.slice(0, 1), ...rules.slice(2)]);
  dialog_button(manager, "Cancel").click();
});
