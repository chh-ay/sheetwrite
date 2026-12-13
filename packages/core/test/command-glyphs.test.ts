// AGENTS.md, "Command glyphs": every command the toolbar, the ribbon, the
// context menu, the sheet tab menu and the AutoFilter dropdown shows draws
// its own glyph from the command icon sheet, so no label jumps left or right.

import { afterEach, describe, expect, it } from "bun:test";

import { AutoFilterMenu } from "../src/autofilter-menu.js";
import { ContextMenu } from "../src/context-menu.js";
import { DEFAULT_THEME } from "../src/grid.js";
import { commandGroups } from "../src/ribbon/command-spec.js";
import { registryTabs } from "../src/ribbon/ribbon-model.js";
import { SheetTabs } from "../src/sheet-tabs.js";
import type { Grid, GridActions, SheetLifecycleResult } from "../src/types.js";

// The rows that show no glyph on purpose. Keep this list short: a command
// with a label needs a glyph.
//
// Formulas › Insert Function lists the host's functions by name, as Excel's
// function list does: names to pick, not commands.
const RIBBON_MENUS_WITHOUT_GLYPHS = new Set(["insertFunction"]);
// Excel's cell menu draws no glyph on Pick From Drop-down List….
const CONTEXT_MENU_ROWS_WITHOUT_GLYPHS = new Set(["pickFromList"]);
// Excel draws no glyph on the AutoFilter's Number, Text or Date Filters row,
// the one row of its top menu that opens a submenu, nor on the conditions in it.
const AUTOFILTER_ROWS_WITHOUT_GLYPHS = '[aria-haspopup="menu"]';

afterEach(() => {
  document.body.replaceChildren();
});

function mounted_host(): HTMLDivElement {
  const host = document.createElement("div");
  document.body.appendChild(host);
  return host;
}

/** The names of the rows whose icon slot holds no glyph from the sheet. */
function rows_without_glyph(rows: Iterable<HTMLElement>): string[] {
  return [...rows]
    .filter((row) => row.querySelector(".sheetwrite-icon-slot > .sheetwrite-icon") === null)
    .map((row) => row.getAttribute("aria-label") ?? row.textContent ?? "");
}

function applied(sheet: string): SheetLifecycleResult {
  return { status: "applied", epoch: 1, transaction: { patches: [] }, sheet };
}

describe("command glyphs", () => {
  it("gives every item of a ribbon menu a glyph, so the toolbar's and the ribbon's menus line up", () => {
    // Buttons, menu faces, colour, form and placement commands type their glyph
    // as required; a menu's items are where one can be left out.
    const missing: string[] = [];
    for (const spec of commandGroups(registryTabs()).flat()) {
      if (spec.kind !== "menu" || RIBBON_MENUS_WITHOUT_GLYPHS.has(spec.id)) continue;
      if (typeof spec.items === "function") {
        missing.push(`${spec.label} (items built at run time)`);
        continue;
      }
      for (const item of spec.items) {
        if (item.icon === undefined) missing.push(`${spec.label} › ${item.label}`);
      }
    }

    expect(missing).toEqual([]);
  });

  it("gives every row of the built-in context menu and its submenus a glyph", () => {
    const host = mounted_host();
    // A cell with a note, so Edit Note and Delete Note show, and with a link,
    // so Open Hyperlink shows, after a paste that can go to the shown rows only.
    const grid = {
      getNote: () => "Check the Q3 total",
      getActiveSheetCell: () => ({ sheet: "s1", row: 0, col: 0 }),
      getHyperlink: () => ({ id: "l1" }),
      getCommandState: () => ({ disabled: true }),
      canPasteVisibleRows: () => true,
      // A cell outside every pivot, so the cell menu opens, not the PivotTable menu.
      getPivots: () => [],
    } as unknown as Grid;
    const menu = new ContextMenu(host, {}, DEFAULT_THEME, {} as GridActions, grid);
    menu.open({ cell: { sheet: "s1", row: 0, col: 0 }, clientX: 10, clientY: 10 });

    const missing = new Set<string>();
    const check_open_menus = (): void => {
      const rows = [...host.querySelectorAll<HTMLElement>('[role="menuitem"]')].filter(
        (row) => !CONTEXT_MENU_ROWS_WITHOUT_GLYPHS.has(row.dataset.contextMenuItem ?? ""),
      );
      for (const name of rows_without_glyph(rows)) missing.add(name);
    };
    check_open_menus();
    for (const parent of host.querySelectorAll<HTMLElement>('[aria-haspopup="menu"]')) {
      parent.click();
      check_open_menus();
    }
    menu.destroy();

    expect([...missing]).toEqual([]);
  });

  it("gives every row of the sheet tab menu, and the Unhide button, a glyph", () => {
    const host = mounted_host();
    const tabs = new SheetTabs(host, {
      onActivate: () => {},
      onAdd: () => applied("a"),
      onRemove: applied,
      onRename: applied,
      onCommand: () => {},
      onHide: applied,
      onUnhide: applied,
    });
    tabs.update(
      [
        { id: "a", name: "Sales" },
        { id: "b", name: "Summary" },
        { id: "c", name: "Archive", visibility: "hidden" },
      ],
      "a",
    );
    const options = host.querySelector<HTMLButtonElement>('[aria-label="Options for Sales sheet"]');
    if (options === null) throw new Error("the Sales tab has no options button");
    options.click();
    const menu = host.querySelector<HTMLElement>(".sheetwrite-tab-menu");
    const unhide = host.querySelector<HTMLElement>(".sheetwrite-tab-unhide > button");
    if (menu === null || unhide === null)
      throw new Error("the sheet menu or Unhide did not render");

    expect(
      rows_without_glyph([...menu.querySelectorAll<HTMLElement>('[role="menuitem"]'), unhide]),
    ).toEqual([]);
    tabs.destroy();
  });

  it("gives the AutoFilter dropdown's sort and clear commands a glyph", () => {
    const host = mounted_host();
    const menu = new AutoFilterMenu(host, DEFAULT_THEME);
    menu.open({
      anchor: { left: 10, top: 10, bottom: 30 },
      header: "Shipped",
      kind: "date",
      values: [46_023, 46_054],
      counts: [1, 1],
      kept: null,
      rows: 2,
      total: 2,
      filter: undefined,
      format: String,
      isDate: () => true,
      parse: Number,
      canSort: true,
      sort: () => {},
      apply: () => {},
      closed: () => {},
    });
    const rows = host.querySelectorAll<HTMLElement>(
      `.sheetwrite-autofilter-main > .sheetwrite-row:not(${AUTOFILTER_ROWS_WITHOUT_GLYPHS})`,
    );

    expect(rows_without_glyph(rows)).toEqual([]);
    menu.destroy();
  });
});
