import type { Locator, Page } from "@playwright/test";

import type { Grid } from "../../packages/core/src/types.js";
import { expect, nextFrames, spreadsheetShowcaseReady, test } from "./fixtures.js";

declare global {
  interface Window {
    __sheetwriteSpreadsheetGrid?: Grid;
    __sheetwriteAnalysisGrid?: Grid;
  }
}

/** A touch screen's target, the default of --sheetwrite-target-coarse. */
const TOUCH_TARGET = 44;
/** How far apart, in CSS pixels, two edges or centres may be and still line up. */
const ALIGNMENT_TOLERANCE = 1;
/** The most a showcase's step block is taller than its step and its extra controls: its padding. */
const MAX_BLOCK_PADDING = 24;

interface Target {
  readonly name: string;
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
}

/** The shown elements that match `selector`, with their boxes. */
function targets(page: Page, selector: string): Promise<Target[]> {
  return page.evaluate((query) => {
    return [...document.querySelectorAll<HTMLElement>(query)].flatMap((element) => {
      const box = element.getBoundingClientRect();
      if (box.width === 0 || box.height === 0) return [];
      const name =
        element.getAttribute("aria-label") ?? element.textContent?.trim() ?? element.className;
      return [{ name, x: box.x, y: box.y, width: box.width, height: box.height }];
    });
  }, selector);
}

/**
 * The shown elements that match `selector`, each with the area a finger
 * reaches rather than the box it paints: a control may paint a smaller box
 * and reach the rest of its target with a transparent positioned `::before`
 * or `::after` (a check, whose `::before` draws its mark), so the area is the
 * element's box joined with those pseudo-elements'. A side of the area
 * counts only where the browser's hit test, a pixel in from that edge,
 * finds the element: a target that a neighbour covers or a scroller clips is
 * as small as what still reaches it. (The hit test snaps below a pixel, so it
 * checks reach and the boxes give the size.) Each element is scrolled to the
 * middle of its scroller while it is measured; every scroller then goes back
 * to where it was. An object on the grid (a slicer, timeline or chart) moves
 * with the grid's own scroll, not the page's, so `scroll: false` measures it
 * where it is.
 */
function hit_areas(page: Page, selector: string, { scroll = true } = {}): Promise<Target[]> {
  return page.evaluate(
    ([query, scroll_to]) => {
      const scrollers = [...document.querySelectorAll("*")].map(
        (scroller) => [scroller, scroller.scrollTop, scroller.scrollLeft] as const,
      );
      const areas = [...document.querySelectorAll<HTMLElement>(query)].flatMap((element) => {
        if (element.getBoundingClientRect().width === 0) return [];
        if (scroll_to) element.scrollIntoView({ block: "center", inline: "center" });
        const box = element.getBoundingClientRect();
        let { left, top, right, bottom } = box;
        for (const pseudo of ["::before", "::after"]) {
          const part = getComputedStyle(element, pseudo);
          if (part.content === "none" || part.position !== "absolute") continue;
          // A positioned pseudo-element is placed against the padding box.
          const style = getComputedStyle(element);
          left = Math.min(
            left,
            box.left + parseFloat(style.borderLeftWidth) + parseFloat(part.left),
          );
          top = Math.min(top, box.top + parseFloat(style.borderTopWidth) + parseFloat(part.top));
          right = Math.max(
            right,
            box.right - parseFloat(style.borderRightWidth) - parseFloat(part.right),
          );
          bottom = Math.max(
            bottom,
            box.bottom - parseFloat(style.borderBottomWidth) - parseFloat(part.bottom),
          );
        }
        const reaches = (x: number, y: number) => {
          const hit = document.elementFromPoint(x, y);
          return hit !== null && element.contains(hit);
        };
        const middle_x = box.x + box.width / 2;
        const middle_y = box.y + box.height / 2;
        const across = reaches(left + 1, middle_y) && reaches(right - 1, middle_y);
        const down = reaches(middle_x, top + 1) && reaches(middle_x, bottom - 1);
        const name =
          element.getAttribute("aria-label") ?? element.textContent?.trim() ?? element.className;
        return [
          {
            name,
            x: left,
            y: top,
            width: across ? right - left : 0,
            height: down ? bottom - top : 0,
          },
        ];
      });
      for (const [scroller, top, left] of scrollers) scroller.scrollTo(left, top);
      return areas;
    },
    [selector, scroll] as const,
  );
}

/**
 * The shown elements that match `selector`, each its box joined with its
 * positioned `::before` and `::after`, where it is now. Unlike hit_areas,
 * nothing scrolls, so the areas can be compared with one another for overlap.
 */
function reach_boxes(page: Page, selector: string): Promise<Target[]> {
  return page.evaluate((query) => {
    return [...document.querySelectorAll<HTMLElement>(query)].flatMap((element) => {
      const box = element.getBoundingClientRect();
      if (box.width === 0 || box.height === 0) return [];
      let { left, top, right, bottom } = box;
      for (const pseudo of ["::before", "::after"]) {
        const part = getComputedStyle(element, pseudo);
        if (part.content === "none" || part.position !== "absolute") continue;
        const style = getComputedStyle(element);
        left = Math.min(left, box.left + parseFloat(style.borderLeftWidth) + parseFloat(part.left));
        top = Math.min(top, box.top + parseFloat(style.borderTopWidth) + parseFloat(part.top));
        right = Math.max(
          right,
          box.right - parseFloat(style.borderRightWidth) - parseFloat(part.right),
        );
        bottom = Math.max(
          bottom,
          box.bottom - parseFloat(style.borderBottomWidth) - parseFloat(part.bottom),
        );
      }
      const name =
        element.getAttribute("aria-label") ?? element.textContent?.trim() ?? element.className;
      return [{ name, x: left, y: top, width: right - left, height: bottom - top }];
    });
  }, selector);
}

/** Targets narrower or shorter than 24 px, by name and size. */
function too_small(list: readonly Target[]): string[] {
  return list
    .filter((target) => target.width < 24 || target.height < 24)
    .map((target) => `${target.name} ${target.width}x${target.height}`);
}

/** Targets narrower or shorter than a touch screen's 44 px, by name and size. */
function too_small_for_touch(list: readonly Target[]): string[] {
  return list
    .filter((target) => target.width < TOUCH_TARGET || target.height < TOUCH_TARGET)
    .map((target) => `${target.name} ${target.width}x${target.height}`);
}

/** Pairs of targets whose boxes share more than a hairline. */
function overlapping(list: readonly Target[]): string[] {
  const pairs: string[] = [];
  list.forEach((a, index) => {
    for (const b of list.slice(index + 1)) {
      const width = Math.min(a.x + a.width, b.x + b.width) - Math.max(a.x, b.x);
      const height = Math.min(a.y + a.height, b.y + b.height) - Math.max(a.y, b.y);
      if (width > 0.5 && height > 0.5) pairs.push(`${a.name} / ${b.name}`);
    }
  });
  return pairs;
}

/** Every tab the strip shows lies wholly inside it, so no label is cut. */
async function expect_whole_tabs(tab_list: Locator): Promise<void> {
  const list = await tab_list.boundingBox();
  if (list === null) throw new Error("The ribbon tab list is hidden");
  for (const tab of await tab_list.getByRole("tab").all()) {
    const box = await tab.boundingBox();
    if (box === null) throw new Error("A shown ribbon tab has no box");
    expect(box.x).toBeGreaterThanOrEqual(list.x - 0.5);
    expect(box.x + box.width).toBeLessThanOrEqual(list.x + list.width + 0.5);
  }
}

/** A dialog's action buttons fill a grid of equal cells, every row as full. */
async function expect_even_actions(dialog: Locator): Promise<void> {
  const boxes = await dialog
    .locator(".sheetwrite-dialog-actions > .sheetwrite-button")
    .evaluateAll((buttons) =>
      buttons.map((button) => {
        const box = button.getBoundingClientRect();
        return { top: Math.round(box.top), width: box.width };
      }),
    );
  expect(boxes.length).toBeGreaterThan(2);
  const widths = boxes.map((box) => box.width);
  expect(Math.max(...widths) - Math.min(...widths)).toBeLessThan(1);
  const per_row = new Map<number, number>();
  for (const box of boxes) per_row.set(box.top, (per_row.get(box.top) ?? 0) + 1);
  expect(new Set(per_row.values()).size).toBe(1);
}

test("at 390 px the ribbon shows whole tabs and lists the rest under More tabs @portability", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/showcases/data-tools/#sort");
  const ribbon = page.getByRole("region", { name: "Ribbon" });
  const tab_list = ribbon.getByRole("tablist", { name: "Ribbon tabs" });
  await expect(tab_list).toBeVisible({ timeout: 30_000 });
  await tab_list.scrollIntoViewIfNeeded();
  await expect_whole_tabs(tab_list);

  const data = tab_list.getByRole("tab", { name: "Data", exact: true });
  if (!(await data.isVisible())) {
    await ribbon.getByRole("button", { name: "More tabs" }).click();
    await page
      .getByRole("menu", { name: "More tabs" })
      .getByRole("menuitem", { name: "Data", exact: true })
      .click();
  }
  await expect(data).toBeVisible();
  await expect(data).toHaveAttribute("aria-selected", "true");
  await expect_whole_tabs(tab_list);
  await expect(ribbon.getByRole("button", { name: /^Sort/ }).first()).toBeVisible();
});

test("on a desktop the ribbon's split arrows and its font, size and number boxes and their list buttons are at least 24 px", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1_440, height: 900 });
  await page.goto("/showcases/spreadsheet/");
  await spreadsheetShowcaseReady(page);
  const arrows = await targets(page, ".sheetwrite-ribbon .sheetwrite-ribbon-split-arrow");
  const boxes = await targets(page, ".sheetwrite-ribbon input[role=combobox]");
  const lists = await targets(page, ".sheetwrite-ribbon-combo > .sheetwrite-icon-slot");
  expect(arrows.length).toBeGreaterThan(0);
  expect(boxes.map((target) => target.name)).toEqual(["Font", "Font Size", "Number Format"]);
  expect(lists).toHaveLength(3);
  expect(too_small([...arrows, ...lists])).toEqual([]);
  expect(boxes.filter((target) => target.height < 24)).toEqual([]);
});

test.describe("on a touch screen", () => {
  test.use({ hasTouch: true, isMobile: true, viewport: { width: 390, height: 844 } });

  test("a button left in the hover state paints its resting style, since a touch screen cannot hover", async ({
    page,
  }) => {
    await page.goto("/showcases/spreadsheet/");
    await spreadsheetShowcaseReady(page);
    expect(await page.evaluate(() => matchMedia("(hover: none)").matches)).toBe(true);

    // A phone leaves `:hover` on a button after a tap, until the next tap elsewhere.
    // Touch emulation does not, so the pointer is put on the button to get that state.
    const add_sheet = page.getByRole("button", { name: "Add sheet", exact: true });
    await add_sheet.scrollIntoViewIfNeeded();
    const painted = () => add_sheet.evaluate((button) => getComputedStyle(button).backgroundColor);
    const resting = await painted();
    await add_sheet.hover();
    await nextFrames(page);
    expect(await add_sheet.evaluate((button) => button.matches(":hover"))).toBe(true);
    expect(await painted()).toBe(resting);
  });

  test("a tap anywhere on a row number or column letter selects it, beside the freeze bars too @portability", async ({
    page,
  }) => {
    await page.goto("/showcases/spreadsheet/");
    await spreadsheetShowcaseReady(page);
    await expect(page.locator(".sheetwrite-freeze-grip").first()).toBeAttached();
    const scroller = page.locator(".sheetwrite-scroller").first();
    await scroller.evaluate((element) => element.scrollIntoView({ block: "center" }));

    const taps = async (): Promise<string[]> => {
      const box = await scroller.boundingBox();
      if (box === null) throw new Error("The grid must have a scroller");
      const headers = await page.evaluate(
        ([left, top, width, height]) => {
          const grid = window.__sheetwriteSpreadsheetGrid;
          const edges = (from: number, to: number, line: (at: number) => number | undefined) => {
            const found = new Map<number, number[]>();
            for (let at = Math.ceil(from); at < to; at++) {
              const index = line(at);
              if (index !== undefined) found.set(index, [...(found.get(index) ?? []), at]);
            }
            return [...found];
          };
          return {
            rows: edges(top, top + height, (y) => grid?.getCellAtPoint(left + width / 2, y)?.row),
            columns: edges(
              left,
              left + width,
              (x) => grid?.getCellAtPoint(x, top + height / 2)?.col,
            ),
          };
        },
        [box.x, box.y, box.width, box.height] as const,
      );
      const missed: string[] = [];
      const tap = async (x: number, y: number, kind: "row" | "column", index: number) => {
        await page.evaluate(() => {
          const grid = window.__sheetwriteSpreadsheetGrid;
          const sheet = grid?.getActiveSheet();
          if (sheet) grid?.setSelection({ kind: "cell", addr: { sheet, row: 6, col: 1 } });
        });
        await page.touchscreen.tap(x, y);
        const selection = await page.evaluate(() =>
          window.__sheetwriteSpreadsheetGrid?.getSelection(),
        );
        const got =
          selection?.kind === "row"
            ? selection.row
            : selection?.kind === "column"
              ? selection.col
              : null;
        if (selection?.kind !== kind || got !== index) missed.push(`${kind} ${index} at ${x},${y}`);
      };
      for (const [row, ys] of headers.rows.slice(0, 4))
        for (const y of [ys[4], ys[Math.floor(ys.length / 2)], ys.at(-5)])
          if (y !== undefined) await tap(box.x + 16, y, "row", row);
      for (const [column, xs] of headers.columns.slice(0, 2))
        for (const x of [xs[Math.floor(xs.length / 2)], xs.at(-5)])
          if (x !== undefined && xs.length > 40) await tap(x, box.y + 8, "column", column);
      return missed;
    };

    expect(await taps()).toEqual([]);
    await page.evaluate(() => window.__sheetwriteSpreadsheetGrid?.setFrozen(1, 0));
    await nextFrames(page);
    expect(await taps()).toEqual([]);
  });

  test("ribbon tab row targets reach 44 px, sheet tab controls 24 px, and none overlap", async ({
    page,
  }) => {
    await page.goto("/showcases/spreadsheet/");
    await spreadsheetShowcaseReady(page);
    expect(await page.evaluate(() => matchMedia("(pointer: coarse)").matches)).toBe(true);

    // The tab row's controls paint less than a tab; a tap still reaches 44 px.
    const tab_row = await hit_areas(page, ".sheetwrite-ribbon-tabs button");
    expect(tab_row.map((target) => target.name)).toContain("Collapse the ribbon");
    expect(too_small_for_touch(tab_row)).toEqual([]);
    expect(overlapping(tab_row)).toEqual([]);

    // At 390 px the Clipboard group folds into one button that opens it.
    const ribbon = page.getByRole("region", { name: "Ribbon" });
    if (!(await ribbon.getByRole("button", { name: "Paste options" }).isVisible())) {
      await ribbon
        .getByRole("group", { name: "Clipboard", exact: true })
        .getByRole("button", { name: "Clipboard", exact: true })
        .click();
    }
    const paste = await targets(page, '[aria-label="Paste options"]');
    expect(paste).toHaveLength(1);
    expect(paste.filter((target) => target.width < 44 || target.height < 44)).toEqual([]);

    // The active tab's options button sits in the tab's own right padding.
    const sheet_tabs = await targets(
      page,
      ".sheetwrite-tab:not(.sheetwrite-tab-active), .sheetwrite-tab-add, .sheetwrite-tab-options-button",
    );
    const active = await targets(page, ".sheetwrite-tab-active");
    expect(sheet_tabs.map((target) => target.name)).toContain("Add sheet");
    expect(too_small([...sheet_tabs, ...active])).toEqual([]);
    // When the tabs don't fit, the strip scrolls and Add sheet stays at its
    // right edge, over the tab scrolled under it: a tap there reaches Add sheet.
    expect(overlapping(sheet_tabs.filter((target) => target.name !== "Add sheet"))).toEqual([]);
    await page.keyboard.press("Escape");
    await page.locator(".sheetwrite-tab-add").scrollIntoViewIfNeeded();
    const add_on_top = await page.evaluate(() => {
      const add = document.querySelector(".sheetwrite-tab-add");
      const box = add?.getBoundingClientRect();
      const hit = box && document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2);
      return add !== null && hit !== null && hit !== undefined && add.contains(hit);
    });
    expect(add_on_top).toBe(true);
  });

  test("Escape, or a tap outside, closes the ribbon's More popup that a tap opened", async ({
    page,
  }) => {
    await page.goto("/showcases/spreadsheet/");
    await spreadsheetShowcaseReady(page);
    const grid = page.locator(".sheetwrite").first();
    const button = page
      .getByRole("region", { name: "Ribbon" })
      .getByRole("button", { name: "More groups" });
    const more = page.getByRole("group", { name: "More groups" });

    // A tap opens the popup and leaves the focus in the grid, where Escape lands.
    await grid.focus();
    await button.tap();
    await expect(more).toBeVisible();
    await expect(grid).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(more).toBeHidden();

    await button.tap();
    await expect(more).toBeVisible();
    await page.getByRole("combobox", { name: "Cell reference" }).first().tap();
    await expect(more).toBeHidden();
  });

  test("Keyboard shortcuts' key chips and their remove buttons, and a panel's OK, are 44 px targets", async ({
    page,
  }) => {
    await page.goto("/showcases/spreadsheet/");
    await spreadsheetShowcaseReady(page);
    await page.evaluate(() => window.__sheetwriteSpreadsheetGrid?.openKeyboardSettings());
    const shortcuts = page.getByRole("dialog", { name: /Keyboard shortcuts/ });
    await expect(shortcuts).toBeVisible();
    // The chip paints a compact pill; a tap half a target above or below
    // its middle, or beside its remove icon, still reaches the button.
    const reach = await shortcuts
      .locator(".sheetwrite-keys-chip")
      .first()
      .evaluate((chip) => {
        const half = 21;
        const change = chip.querySelector(".sheetwrite-keys-change");
        const remove = chip.querySelector(".sheetwrite-keys-remove");
        if (!change || !remove) throw new Error("a key chip without its buttons");
        const hits = (target: Element, x: number, y: number) =>
          target.contains(document.elementFromPoint(x, y));
        const box = chip.getBoundingClientRect();
        const keys = change.getBoundingClientRect();
        const icon = remove.getBoundingClientRect();
        const middle_y = box.y + box.height / 2;
        // Away from the chip's rounded ends, whose curve the target follows.
        const keys_x = keys.x + keys.width / 2;
        const icon_x = icon.x + icon.width / 2;
        return {
          change: hits(change, keys_x, middle_y - half) && hits(change, keys_x, middle_y + half),
          remove:
            hits(remove, icon_x, middle_y - half) &&
            hits(remove, icon_x, middle_y + half) &&
            hits(remove, icon_x + half, middle_y),
        };
      });
    expect(reach).toEqual({ change: true, remove: true });
    await page.keyboard.press("Escape");

    // A panel button with a short label is a whole target wide too.
    await page.goto("/showcases/analysis/");
    await expect
      .poll(() => page.evaluate(() => Boolean(window.__sheetwriteAnalysisGrid)), {
        timeout: 30_000,
      })
      .toBe(true);
    await page.getByRole("tab", { name: "Summary sheet", exact: true }).tap();
    await page.evaluate(() => {
      const grid = window.__sheetwriteAnalysisGrid;
      grid?.setSelection({ kind: "cell", addr: { sheet: "summary", row: 2, col: 1 } });
      grid?.actions.showPivotFields();
    });
    const panel = page.locator(".sheetwrite-panel-host:not([hidden])");
    await panel
      .getByRole("button", { name: / in Rows actions$/ })
      .first()
      .tap();
    await page.getByRole("menuitem", { name: "Field Settings…", exact: true }).tap();
    await expect(panel.getByRole("button", { name: "OK", exact: true })).toBeVisible();
    const ok = await hit_areas(page, ".sheetwrite-panel-host:not([hidden]) button[type=submit]");
    expect(ok.length).toBeGreaterThan(0);
    expect(too_small_for_touch(ok)).toEqual([]);
  });

  test("the ribbon's More popup stays on the screen, and Font Color opens from it", async ({
    page,
  }) => {
    await page.goto("/showcases/spreadsheet/");
    await spreadsheetShowcaseReady(page);
    await page
      .getByRole("region", { name: "Ribbon" })
      .getByRole("button", { name: "More groups" })
      .click();
    const more = page.getByRole("group", { name: "More groups" });
    await expect(more).toBeVisible();
    // Not clicked by force: a button off the screen cannot be tapped.
    await more.getByRole("button", { name: "Font Color options" }).click({ timeout: 5_000 });
    const palette = page.locator('.sheetwrite-ribbon-popup[aria-label="Font Color"]');
    await expect(palette).toBeVisible();
    const screen = await page.evaluate(() => ({
      width: document.documentElement.clientWidth,
      height: document.documentElement.clientHeight,
    }));
    for (const popup of [more, palette]) {
      const box = await popup.boundingBox();
      if (box === null) throw new Error("An open ribbon popup has no box");
      expect(box.x).toBeGreaterThanOrEqual(0);
      expect(box.y).toBeGreaterThanOrEqual(0);
      expect(box.x + box.width).toBeLessThanOrEqual(screen.width);
      expect(box.y + box.height).toBeLessThanOrEqual(screen.height);
    }
  });

  test("the ribbon's More popup lays each group's controls in rows that leave no room unused, with font name and size on one row", async ({
    page,
  }) => {
    await page.goto("/showcases/spreadsheet/");
    await spreadsheetShowcaseReady(page);
    const ribbon = page.getByRole("region", { name: "Ribbon" });
    const more = page.getByRole("group", { name: "More groups" });
    for (const tab_name of ["Home", "Insert", "Data"]) {
      const tab = ribbon.getByRole("tab", { name: tab_name, exact: true });
      if (await tab.isVisible()) await tab.tap();
      else {
        await ribbon.getByRole("button", { name: "More tabs" }).tap();
        await page.getByRole("menuitem", { name: tab_name, exact: true }).tap();
      }
      await ribbon.getByRole("button", { name: "More groups" }).tap();
      await expect(more).toBeVisible();
      const layout = await more.evaluate((popup, target) => {
        const loose: string[] = [];
        const small: string[] = [];
        for (const section of popup.querySelectorAll(".sheetwrite-ribbon-more-section")) {
          const body = section.querySelector(".sheetwrite-ribbon-group-body");
          if (!body) throw new Error("a More section without its group's controls");
          const body_right = body.getBoundingClientRect().right;
          // A split button or a box counts once, as its whole.
          const items = [
            ...body.querySelectorAll(".sheetwrite-split, .sheetwrite-ribbon-combo, button"),
          ].filter(
            (control) =>
              control.getBoundingClientRect().width > 0 &&
              !control.parentElement?.closest(".sheetwrite-split, .sheetwrite-ribbon-combo"),
          );
          const rows: DOMRect[][] = [];
          for (const control of items) {
            const box = control.getBoundingClientRect();
            const name = control.getAttribute("aria-label") ?? control.textContent?.trim();
            if (box.width < target || box.height < target)
              small.push(`${name} ${box.width}x${box.height}`);
            const last = rows.at(-1);
            if (last !== undefined && Math.abs((last[0]?.top ?? 0) - box.top) < 1) last.push(box);
            else rows.push([box]);
          }
          // A row ends early only when the next row's first control would not fit after it.
          for (const [index, row] of rows.entries()) {
            const next = rows[index + 1]?.[0];
            const row_right = Math.max(...row.map((box) => box.right));
            if (next !== undefined && row_right + next.width <= body_right)
              loose.push(`${section.getAttribute("aria-label")} row ${index + 1}`);
          }
        }
        const font = popup.querySelector('[data-command="fontFamily"]')?.getBoundingClientRect();
        const size = popup.querySelector('[data-command="fontSize"]')?.getBoundingClientRect();
        return {
          loose,
          small,
          font_and_size_share_a_row: font === undefined || font.top === size?.top,
        };
      }, TOUCH_TARGET);
      expect(layout, tab_name).toEqual({ loose: [], small: [], font_and_size_share_a_row: true });
      await page.keyboard.press("Escape");
      await expect(more).toBeHidden();
    }
  });

  test("the find bar stacks its full-width field over one row of buttons, and dialog tabs, selects, fields and the cell editor reach 44 px", async ({
    page,
  }) => {
    await page.goto("/showcases/spreadsheet/");
    await spreadsheetShowcaseReady(page);
    const grid = page.getByRole("group", { name: "Spreadsheet grid" });
    await grid.focus();
    await grid.press("ControlOrMeta+f");
    const search = page.locator(".sheetwrite-find-input");
    await search.fill("a");
    await search.press("Enter");
    await expect(page.locator(".sheetwrite-find-count")).toHaveText(/ of /);
    await page.locator(".sheetwrite-find-replace-toggle").click();
    await expect(page.locator(".sheetwrite-find-replace-input")).toBeVisible();
    const find = await page.evaluate(() => {
      const rect = (selector: string) => document.querySelector(selector)?.getBoundingClientRect();
      const field = rect(".sheetwrite-find-field");
      const count = rect(".sheetwrite-find-count");
      const replace = rect(".sheetwrite-find-replace-input");
      const buttons = [
        ...document.querySelectorAll(".sheetwrite-find-row > .sheetwrite-find-actions > *"),
      ].map((button) => button.getBoundingClientRect());
      const content = document.querySelector(".sheetwrite-find")?.clientWidth;
      if (!field || !count || !replace || content === undefined) return null;
      return {
        fieldShare: field.width / content,
        countOut: count.right - field.right,
        replaceUnderField: replace.top >= field.bottom && Math.abs(replace.width - field.width) < 1,
        buttonRows: new Set(buttons.map((button) => Math.round(button.top))).size,
        buttonsUnderReplace: buttons.every((button) => button.top >= replace.bottom),
        buttonCount: buttons.length,
      };
    });
    if (find === null) throw new Error("The find bar has no field, count or replace field");
    // The field spans the bar, less its padding.
    expect(find.fieldShare).toBeGreaterThan(0.9);
    expect(find.countOut).toBeLessThanOrEqual(0);
    expect(find.replaceUnderField).toBe(true);
    expect(find.buttonCount).toBe(6);
    expect(find.buttonRows).toBe(1);
    expect(find.buttonsUnderReplace).toBe(true);
    const find_targets = await targets(
      page,
      ".sheetwrite-find-input, .sheetwrite-find-row > .sheetwrite-find-actions > *",
    );
    expect(find_targets.filter((target) => target.height < 44 || target.width < 44)).toEqual([]);
    expect(overlapping(find_targets)).toEqual([]);
    await page.keyboard.press("Escape");

    await grid.focus();
    await grid.press("ControlOrMeta+1");
    const format_cells = page.getByRole("dialog", { name: "Format Cells" });
    // Every tab's lists, buttons, presets, swatches and fields, not only its
    // tabs and selects, and the Font and Border colour pickers open. A tap
    // must reach 44 px; a button may paint a smaller box inside that.
    const small: string[] = [];
    const scan = async (state: string): Promise<void> => {
      const dialog_targets = await hit_areas(
        page,
        "[role=dialog] :is([role=tab], [role=option], [role=radio], button, select, input:not([type=checkbox]))",
      );
      small.push(...too_small_for_touch(dialog_targets).map((target) => `${state}: ${target}`));
    };
    for (const tab of ["Number", "Alignment", "Font", "Border", "Fill"]) {
      const panel = format_cells.getByRole("tabpanel", { name: tab });
      await format_cells.getByRole("tab", { name: tab }).click();
      await scan(tab);
      if (tab === "Font" || tab === "Border") {
        await panel.locator(".sheetwrite-color-button").click();
        const popover = panel.locator(".sheetwrite-color-popover");
        await expect(popover).toBeVisible();
        // The palette lies in the dialog's flow, and opens whole in view:
        // Standard Colors and More Colors… show with the swatches, without
        // a swipe.
        const hidden = await popover.evaluate((element) => {
          const body = element.closest(".sheetwrite-dialog-body");
          if (!body) throw new Error("The palette is outside the dialog body");
          const view = body.getBoundingClientRect();
          const box = element.getBoundingClientRect();
          return Math.max(view.top - box.top, box.bottom - view.bottom, 0);
        });
        expect(hidden).toBeLessThan(1);
        await scan(`${tab} Color`);
        expect(overlapping(await reach_boxes(page, "[role=dialog] [role=radio]"))).toEqual([]);
        await page.keyboard.press("Escape");
        await expect(popover).toBeHidden();
      }
      if (tab === "Fill") {
        const swatches = await reach_boxes(page, "[role=dialog] [role=radio]");
        expect(swatches).not.toEqual([]);
        expect(overlapping(swatches)).toEqual([]);
      }
    }
    expect(small).toEqual([]);
    await page.keyboard.press("Escape");
    await expect(format_cells).toBeHidden();

    await grid.press("F2");
    await nextFrames(page);
    const editor = await targets(page, ".sheetwrite-editor");
    expect(editor).toHaveLength(1);
    expect(editor.filter((target) => target.height < 44)).toEqual([]);
    await page.keyboard.press("Escape");
  });

  test("the Rules Manager and Sort set their actions in an even grid, and the rules' header keeps to one line, every control a 44 px target", async ({
    page,
  }) => {
    await page.goto("/showcases/spreadsheet/");
    await spreadsheetShowcaseReady(page);
    await page.evaluate(() => {
      const grid = window.__sheetwriteSpreadsheetGrid;
      if (!grid) throw new Error("The spreadsheet showcase has not published its grid");
      const sheet = grid.getActiveSheet();
      const columns = (first: number, last = first) => ({
        sheet,
        start: { row: 1, col: first },
        end: { row: 40, col: last },
      });
      grid.setConditionalFormats([
        {
          range: columns(1),
          ranges: [columns(3), columns(5, 6)],
          when: { kind: "greaterThan", value: 100 },
          style: { font: { bold: true } },
        },
        {
          range: columns(2),
          when: { kind: "lessThan", value: 0 },
          style: { font: { italic: true } },
        },
      ]);
      grid.setSelection({ kind: "range", range: columns(1, 4) });
    });
    // A check or radio counts by the label around it; a lone one, such as
    // Stop If True, by its own area.
    const controls = [
      "[role=dialog] :is(button, select, input:not([type=checkbox], [type=radio]), [role=combobox])",
      "[role=dialog] :is(input[type=checkbox], input[type=radio]):not(label *)",
      "[role=dialog] label:has(input[type=checkbox], input[type=radio])",
    ].join(", ");

    await page
      .getByRole("region", { name: "Ribbon" })
      .getByRole("button", { name: "More groups" })
      .click();
    await page
      .getByRole("group", { name: "More groups" })
      .getByRole("button", { name: "Conditional Formatting", exact: true })
      .click();
    await page.getByRole("menuitem", { name: "Manage Rules…" }).click();
    const manager = page.getByRole("dialog", { name: "Conditional Formatting Rules Manager" });
    await expect(manager.getByRole("gridcell").first()).toBeVisible();
    await expect_even_actions(manager);
    const header_tops = await manager.getByRole("columnheader").evaluateAll((headers) =>
      headers
        .map((header) => header.getBoundingClientRect())
        .filter((box) => box.width > 1)
        .map((box) => Math.round(box.top)),
    );
    expect(new Set(header_tops).size).toBe(1);
    expect(too_small_for_touch(await hit_areas(page, controls))).toEqual([]);
    // The rows are compact; the selected one expands to its Applies to
    // field, a whole target as well.
    const first_rule = manager.getByRole("row").nth(1);
    await first_rule.click();
    const applies = first_rule.getByRole("textbox", { name: "Applies to" });
    await expect(applies).toBeVisible();
    await expect
      .poll(async () => (await applies.boundingBox())?.height ?? 0)
      .toBeGreaterThanOrEqual(44);
    // Measured once the row has finished growing.
    await expect.poll(async () => too_small_for_touch(await hit_areas(page, controls))).toEqual([]);
    // New Rule's colour boxes, under a colour scale, are whole targets too.
    await manager.getByRole("button", { name: "New Rule…" }).click();
    const editor = page.getByRole("dialog", { name: "New Formatting Rule" });
    await editor.getByRole("option", { name: "Format all cells based on their values" }).click();
    await expect(editor.locator(".sheetwrite-rule-color").first()).toBeVisible();
    expect(too_small_for_touch(await hit_areas(page, ".sheetwrite-rule-color"))).toEqual([]);
    await page.keyboard.press("Escape");
    await expect(editor).toBeHidden();
    await page.keyboard.press("Escape");
    await expect(manager).toBeHidden();

    await page.evaluate(() => window.__sheetwriteSpreadsheetGrid?.actions.customSort());
    const sort = page.getByRole("dialog", { name: "Sort" });
    await expect(sort).toBeVisible();
    await expect_even_actions(sort);
    expect(too_small_for_touch(await hit_areas(page, controls))).toEqual([]);
  });

  test("the AutoFilter dropdown stays on the screen with OK in view, and a filter dialog's buttons are 44 px targets", async ({
    page,
  }) => {
    await page.goto("/showcases/spreadsheet/");
    await spreadsheetShowcaseReady(page);
    const grid = page.getByRole("group", { name: "Spreadsheet grid" });
    await grid.focus();
    await grid.press("ControlOrMeta+Shift+L");
    const button = page.locator(".sheetwrite-autofilter-button").first();
    await expect(button).toBeVisible();
    await button.scrollIntoViewIfNeeded();
    await nextFrames(page);
    const box = await button.boundingBox();
    if (box === null) throw new Error("No filter button for the first column");
    await page.touchscreen.tap(box.x + box.width / 2, box.y + box.height / 2);
    const dropdown = page.getByRole("dialog", { name: "Filter Date" });
    await expect(dropdown).toBeVisible();
    const height = await page.evaluate(() => document.documentElement.clientHeight);
    for (const part of [dropdown, dropdown.getByRole("button", { name: /^OK/ })]) {
      const shown = await part.boundingBox();
      if (shown === null) throw new Error("The open dropdown has no box");
      expect(shown.y).toBeGreaterThanOrEqual(0);
      expect(shown.y + shown.height).toBeLessThanOrEqual(height);
    }
    // A filter dialog's short OK is still a whole target.
    await dropdown.getByRole("button", { name: "Date Filters" }).click();
    await page.getByRole("menuitem", { name: "Equals…" }).click();
    const footer = ".sheetwrite-autofilter-footer > .sheetwrite-button";
    await expect(page.locator(footer).filter({ visible: true }).first()).toBeVisible();
    expect(too_small_for_touch(await hit_areas(page, footer))).toEqual([]);
  });

  test("a context submenu opens in the menu's place under a Back row, and Back, Left and Escape return", async ({
    page,
  }) => {
    await page.goto("/showcases/spreadsheet/");
    await spreadsheetShowcaseReady(page);
    const scroller = page.locator(".sheetwrite-scroller").first();
    await scroller.scrollIntoViewIfNeeded();
    const box = await scroller.boundingBox();
    if (box === null) throw new Error("Missing grid scroller");
    await page.mouse.click(box.x + 120, box.y + 120, { button: "right" });
    const menu = page.locator(".sheetwrite-context-menu:not(.sheetwrite-context-menu-sub)");
    const submenu = page.locator(".sheetwrite-context-menu-sub");
    const insert = menu.getByRole("menuitem", { name: "Insert", exact: true });
    const back = submenu.getByRole("menuitem", { name: "Back", exact: true });

    // A fly-out would cover Insert, Delete and Clear Contents: the submenu
    // takes the menu's place instead, with Back as its first row.
    await insert.tap();
    await expect(back).toBeVisible();
    await expect(menu).toBeHidden();
    await expect(submenu.getByRole("menuitem").first()).toHaveText("Back");
    await expect(submenu.getByRole("menuitem", { name: "Cells…" })).toBeFocused();
    const screen = await page.evaluate(() => ({
      width: document.documentElement.clientWidth,
      height: document.documentElement.clientHeight,
    }));
    const shown = await submenu.boundingBox();
    if (shown === null) throw new Error("The open submenu has no box");
    expect(shown.x).toBeGreaterThanOrEqual(0);
    expect(shown.y).toBeGreaterThanOrEqual(0);
    expect(shown.x + shown.width).toBeLessThanOrEqual(screen.width);
    expect(shown.y + shown.height).toBeLessThanOrEqual(screen.height);

    await back.tap();
    await expect(submenu).toHaveCount(0);
    await expect(insert).toBeFocused();

    // The keys work as on a desktop: Right opens, Left and Escape go back.
    for (const key of ["ArrowLeft", "Escape"]) {
      await page.keyboard.press("ArrowRight");
      await expect(back).toBeVisible();
      await expect(menu).toBeHidden();
      await page.keyboard.press(key);
      await expect(submenu).toHaveCount(0);
      await expect(insert).toBeFocused();
    }
  });

  test("the sheet tab menu and its Tab Color palette open under the ⋯ button, no wider than their rows, with 44 px swatches", async ({
    page,
  }) => {
    await page.goto("/showcases/spreadsheet/");
    await spreadsheetShowcaseReady(page);
    const trigger = page.locator(".sheetwrite-tab-options-button").first();
    await trigger.scrollIntoViewIfNeeded();
    await trigger.tap();
    const menu = page.getByRole("menu", { name: / sheet options$/ });
    await expect(menu).toBeVisible();
    await menu.getByRole("menuitem", { name: /^Tab color for / }).tap();
    const palette = page.getByRole("menu", { name: "Tab color", exact: true });
    await expect(palette).toBeVisible();

    const placed = await palette.evaluate((surface) => {
      const button = document.querySelector(".sheetwrite-tab-options-button");
      const swatches = [...surface.querySelectorAll("button")].map((swatch) =>
        swatch.getBoundingClientRect(),
      );
      if (!button || swatches.length === 0) return null;
      const box = surface.getBoundingClientRect();
      const padding = Number.parseFloat(getComputedStyle(surface).paddingRight);
      return {
        leftOfButton: box.left - button.getBoundingClientRect().left,
        spareRight: box.right - padding - Math.max(...swatches.map((swatch) => swatch.right)),
        smallSwatches: swatches.filter((swatch) => swatch.width < 44 || swatch.height < 44).length,
        onScreen:
          box.left >= 0 &&
          box.top >= 0 &&
          box.right <= document.documentElement.clientWidth &&
          box.bottom <= document.documentElement.clientHeight,
      };
    });
    if (placed === null) throw new Error("No ⋯ button or swatches");
    expect(Math.abs(placed.leftOfButton)).toBeLessThan(1);
    // The border only: no empty band beside the swatches.
    expect(placed.spareRight).toBeLessThanOrEqual(2);
    expect(placed.onScreen).toBe(true);
    expect(placed.smallSwatches).toBe(0);
  });

  test("the showcase's try bar never covers the grid's name box as the page scrolls", async ({
    page,
  }) => {
    await page.goto("/showcases/spreadsheet/");
    await spreadsheetShowcaseReady(page);
    const name_box = page.getByRole("combobox", { name: "Cell reference" });
    // Scroll the name box to just under the site header, where a sticky bar would sit.
    await name_box.evaluate((box) => {
      const header = document.querySelector("header")?.getBoundingClientRect().bottom ?? 0;
      window.scrollBy(0, box.getBoundingClientRect().top - header - 8);
    });
    await nextFrames(page);
    const covered = await page.evaluate(() => {
      const box = document.querySelector('[aria-label="Cell reference"]')?.getBoundingClientRect();
      const bar = document.querySelector(".sw-showcase__try")?.getBoundingClientRect();
      if (!box || !bar) return null;
      return Math.min(box.bottom, bar.bottom) - Math.max(box.top, bar.top);
    });
    if (covered === null) throw new Error("No name box or try bar on the page");
    expect(covered).toBeLessThanOrEqual(0);
  });

  test("a showcase's steps are one compact block under the app: the step that shows, under a row with its pager of 44 px buttons", async ({
    page,
  }) => {
    await page.goto("/showcases/collaboration/");
    const bar = page.locator(".sw-showcase__try").first();
    // Every step, shown or not: the block shows one of them.
    const steps = bar.locator("li");
    const previous = bar.getByRole("button", { name: "Previous step" });
    const next = bar.getByRole("button", { name: "Next step" });
    await expect(next).toBeEnabled({ timeout: 30_000 });
    await bar.scrollIntoViewIfNeeded();

    // The block's geometry on a phone: which steps show, how far the pager's
    // centre is from the centre of the row it heads (with "Try it"), whether
    // it covers any of the step, and the height the block has beyond its row
    // and the step it shows (its padding, and no more).
    const block = () =>
      bar.evaluate((element) => {
        const shown = [...element.querySelectorAll("li")].flatMap((step, index) =>
          step.getClientRects().length > 0 ? [{ index, step }] : [],
        );
        const [only] = shown;
        const pager = element.querySelector(".sw-showcase__try-pager")?.getBoundingClientRect();
        const row = element.querySelector(".sw-showcase__try-title")?.getBoundingClientRect();
        const app = element.parentElement?.querySelector("canvas")?.getBoundingClientRect();
        if (!only || !pager || !row || !app) throw new Error("A block without its parts");
        const box = element.getBoundingClientRect();
        const step = only.step.getBoundingClientRect();
        const extra = element.querySelector(".sw-showcase__try-extra")?.getBoundingClientRect();
        return {
          steps: shown.map((entry) => entry.index + 1),
          pagerOffRow: Math.abs(pager.top + pager.height / 2 - (row.top + row.height / 2)),
          pagerOverStep: pager.bottom > step.top + 1,
          pagerPastEdge: Math.max(0, pager.right - box.right),
          spare: box.height - row.height - step.height - (extra?.height ?? 0),
          underApp: box.top >= app.bottom - 1,
        };
      });
    const count = await steps.count();
    expect(count).toBeGreaterThan(1);
    await expect(bar.getByText(`1 of ${count}`)).toBeVisible();
    await expect(previous).toBeDisabled();
    for (const step of [1, 2]) {
      if (step > 1) {
        await next.tap();
        await expect(bar.getByText(`${step} of ${count}`)).toBeVisible();
      }
      const measured = await block();
      expect(measured.steps).toEqual([step]);
      expect(measured.pagerOffRow).toBeLessThanOrEqual(ALIGNMENT_TOLERANCE);
      expect(measured.pagerOverStep).toBe(false);
      expect(measured.pagerPastEdge).toBe(0);
      expect(measured.spare).toBeLessThanOrEqual(MAX_BLOCK_PADDING);
      expect(measured.underApp).toBe(true);
    }
    await expect(previous).toBeEnabled();
    for (const button of [previous, next]) {
      const box = await button.boundingBox();
      expect(Math.min(box?.width ?? 0, box?.height ?? 0)).toBeGreaterThanOrEqual(TOUCH_TARGET);
    }

    // The pager reaches the last step and stops there.
    for (let step = 3; step <= count; step++) await next.tap();
    await expect(bar.getByText(`${count} of ${count}`)).toBeVisible();
    await expect(next).toBeDisabled();
  });

  test("New Note opens beside its cell, inside the screen, named for the cell", async ({
    page,
  }) => {
    await page.goto("/showcases/spreadsheet/");
    await spreadsheetShowcaseReady(page);
    await page.locator(".sheetwrite-scroller").first().scrollIntoViewIfNeeded();
    // B2, found through the grid's hit-testing, then its note editor.
    const cell = await page.evaluate(() => {
      const grid = window.__sheetwriteSpreadsheetGrid;
      const scroller = document.querySelector(".sheetwrite-scroller");
      if (!grid || !scroller)
        throw new Error("The spreadsheet showcase has not published its grid");
      const box = scroller.getBoundingClientRect();
      const xs: number[] = [];
      const ys: number[] = [];
      for (let y = Math.ceil(box.top); y < box.bottom; y++) {
        for (let x = Math.ceil(box.left); x < box.right; x += 2) {
          const hit = grid.getCellAtPoint(x, y);
          if (hit?.row !== 1 || hit.col !== 1) continue;
          xs.push(x);
          ys.push(y);
        }
      }
      grid.setSelection({ kind: "cell", addr: { sheet: grid.getActiveSheet(), row: 1, col: 1 } });
      grid.actions.editNote();
      return {
        left: Math.min(...xs),
        right: Math.max(...xs),
        top: Math.min(...ys),
        bottom: Math.max(...ys),
      };
    });
    const editor = page.locator(".sheetwrite-note-editor");
    await expect(editor).toBeFocused();
    await expect(editor).toHaveAccessibleName(/\bB2\b/);

    const box = await editor.boundingBox();
    if (box === null) throw new Error("The note editor has no box");
    const screen = await page.evaluate(() => ({
      width: document.documentElement.clientWidth,
      height: document.documentElement.clientHeight,
    }));
    expect(box.x).toBeGreaterThanOrEqual(0);
    expect(box.y).toBeGreaterThanOrEqual(0);
    expect(box.x + box.width).toBeLessThanOrEqual(screen.width);
    expect(box.y + box.height).toBeLessThanOrEqual(screen.height);
    expect(box.height).toBeGreaterThanOrEqual(TOUCH_TARGET);
    // Beside, under or over the cell, never on it.
    const covers =
      Math.min(box.x + box.width, cell.right) > Math.max(box.x, cell.left) &&
      Math.min(box.y + box.height, cell.bottom) > Math.max(box.y, cell.top);
    expect(covers).toBe(false);
  });

  test("Review › Notes offers Excel's note commands, each a whole touch target", async ({
    page,
  }) => {
    await page.goto("/showcases/spreadsheet/");
    await spreadsheetShowcaseReady(page);
    const ribbon = page.locator(".sheetwrite-ribbon");
    const review = ribbon.getByRole("tab", { name: "Review" });
    if (await review.isVisible()) await review.tap();
    else {
      await ribbon.getByRole("button", { name: "More tabs" }).tap();
      await page.getByRole("menuitem", { name: "Review" }).tap();
    }
    const group = ribbon.getByRole("button", { name: "Notes", exact: true });
    if (await group.isVisible()) await group.tap();

    const commands = page.locator(".sheetwrite-ribbon, .sheetwrite-ribbon-popup");
    for (const name of [
      "New Note",
      "Previous Note",
      "Next Note",
      "Show/Hide Note",
      "Show All Notes",
    ]) {
      const command = commands.getByRole("button", { name, exact: true });
      await expect(command).toBeVisible();
      const box = await command.boundingBox();
      if (box === null) throw new Error(`${name} has no box`);
      expect(box.height).toBeGreaterThanOrEqual(TOUCH_TARGET);
    }
  });

  test("the More tabs menu stays open, and picks a tab, with the page scrolled to the ribbon", async ({
    page,
  }) => {
    await page.goto("/showcases/spreadsheet/");
    await spreadsheetShowcaseReady(page);
    const ribbon = page.getByRole("region", { name: "Ribbon" });
    const more = ribbon.getByRole("button", { name: "More tabs" });
    // The tab row just under the site's sticky header, where a reader who
    // scrolled to the grid finds it.
    await more.evaluate((button) => {
      const header = document.querySelector("header")?.getBoundingClientRect().bottom ?? 0;
      window.scrollBy({
        top: button.getBoundingClientRect().top - header - 16,
        behavior: "instant",
      });
    });
    await nextFrames(page);
    const scrolled = await page.evaluate(() => window.scrollY);
    const box = await more.boundingBox();
    if (box === null) throw new Error("More tabs has no box");

    // A finger on the button where it is: a locator tap would scroll it first.
    await page.touchscreen.tap(box.x + box.width / 2, box.y + box.height / 2);
    const formulas = page
      .getByRole("menu", { name: "More tabs" })
      .getByRole("menuitem", { name: "Formulas", exact: true });
    await nextFrames(page);
    await expect(formulas).toBeVisible();
    expect(await page.evaluate(() => window.scrollY)).toBe(scrolled);
    await formulas.tap();
    await expect(ribbon.getByRole("tab", { name: "Formulas", exact: true })).toHaveAttribute(
      "aria-selected",
      "true",
    );
  });

  test("dashboard slicer buttons are 44 px targets that do not overlap", async ({ page }) => {
    await page.goto("/showcases/analysis/#dashboards");
    const slicers = page.locator(".sheetwrite-dashboard-slicer-value");
    await expect(slicers.first()).toBeVisible({ timeout: 30_000 });
    const selector = ".sheetwrite-dashboard-slicer-value, .sheetwrite-dashboard-slicer-clear";
    const buttons = await hit_areas(page, selector);
    expect(buttons.some((target) => target.name === "Clear")).toBe(true);
    expect(too_small_for_touch(buttons)).toEqual([]);
    expect(overlapping(await reach_boxes(page, selector))).toEqual([]);
  });

  test("an editor at the screen's right edge shows its whole text, and the date picker's controls are 44 px targets inside the screen down to 320 px", async ({
    page,
  }) => {
    await page.goto("/showcases/spreadsheet/");
    await spreadsheetShowcaseReady(page);
    // A 12-hour date and time in the last column, whose editor text is wider
    // than the cell; the name box scrolls the cell to the screen's right edge.
    await page.evaluate(() => {
      const grid = window.__sheetwriteSpreadsheetGrid;
      if (!grid) throw new Error("The spreadsheet showcase has not published its grid");
      const addr = { sheet: grid.getActiveSheet(), row: 1, col: 6 };
      grid.applyTransaction({
        patches: [
          {
            op: "set",
            addr,
            value: { kind: "literal", value: 46_349.375 },
            style: { numberFormat: { code: "m/d/yyyy h:mm AM/PM" } },
          },
        ],
      });
    });
    const open = async (): Promise<void> => {
      const name_box = page.getByRole("combobox", { name: "Cell reference" }).first();
      await name_box.fill("G2");
      await name_box.press("Enter");
      await page.keyboard.press("F2");
      await expect(page.locator(".sheetwrite-date-picker")).toBeVisible();
      await nextFrames(page);
    };

    for (const width of [390, 320]) {
      await page.setViewportSize({ width, height: 844 });
      await open();
      const fit = await page.evaluate(() => {
        const editor = document.querySelector<HTMLTextAreaElement>(".sheetwrite-editor");
        const picker = document.querySelector(".sheetwrite-date-picker");
        if (!editor || !picker) throw new Error("The editor or its date picker is missing");
        const cell = editor.getBoundingClientRect();
        const box = picker.getBoundingClientRect();
        return {
          editorInside: cell.left >= 0 && cell.right <= innerWidth,
          textHidden: editor.scrollWidth - editor.clientWidth,
          pickerInside: box.left >= 0 && box.right <= innerWidth,
        };
      });
      expect(fit).toEqual({ editorInside: true, textHidden: 0, pickerInside: true });
      const controls = await hit_areas(page, ".sheetwrite-date-picker :is(button, input)", {
        scroll: false,
      });
      expect(too_small_for_touch(controls)).toEqual([]);
      expect(overlapping(controls)).toEqual([]);
      await page.keyboard.press("Escape");
    }
  });

  test("a name box and formula bar mounted outside the shell are 44 px targets", async ({
    page,
  }) => {
    await page.goto("/showcases/formatting/");
    const row = page.locator(".sw-showcase__formula-row");
    // On a phone the demo starts below the try bar; it boots when it nears the screen.
    await row.scrollIntoViewIfNeeded();
    await expect(row.getByRole("textbox", { name: "Formula bar" })).toBeVisible({
      timeout: 30_000,
    });
    const fields = await hit_areas(page, ".sw-showcase__formula-row :is(input, textarea)");
    expect(fields).toHaveLength(2);
    expect(too_small_for_touch(fields)).toEqual([]);
  });

  test("a showcase's folded ribbon groups and its call links are 44 px targets", async ({
    page,
  }) => {
    await page.goto("/showcases/analysis/");
    const folded = page.locator(
      ".sheetwrite-ribbon-group-button:not(.sheetwrite-ribbon-more-groups)",
    );
    await expect(folded.first()).toBeVisible({ timeout: 30_000 });
    expect(too_small_for_touch(await hit_areas(page, ".sheetwrite-ribbon-group-button"))).toEqual(
      [],
    );
    // A call's link reaches over its whole row, which is a touch target tall.
    // The page's other tabs hide their calls.
    const calls = await page.locator("a.sw-showcase__call-name:visible").evaluateAll((links) =>
      links.map((link) => {
        const row = link.closest("li");
        if (!row) throw new Error("A call link outside its row");
        row.scrollIntoView({ block: "center" });
        const box = row.getBoundingClientRect();
        // The row's top-left and bottom-right corners, a pixel in.
        const corners: readonly (readonly [number, number])[] = [
          [box.left + 1, box.top + 1],
          [box.right - 1, box.bottom - 1],
        ];
        const reaches = corners.every(([x, y]) => {
          const hit = document.elementFromPoint(x, y);
          return hit !== null && link.contains(hit);
        });
        return { name: link.textContent, reaches, height: box.height };
      }),
    );
    expect(calls).not.toEqual([]);
    expect(calls.filter((call) => !call.reaches || call.height < TOUCH_TARGET)).toEqual([]);
  });

  test("a timeline's Time Level and a chart's Chart Elements button are 44 px targets @portability", async ({
    page,
  }) => {
    await page.goto("/showcases/analysis/");
    // A phone shows one step at a time; this one waits behind the pager.
    await expect(
      page.getByRole("button", { name: "Go to the order", includeHidden: true }),
    ).toBeEnabled({ timeout: 30_000 });
    await page.getByRole("tab", { name: "Summary sheet", exact: true }).click();
    // The name box scrolls the grid to a cell beside or under an object, so
    // the object lies whole in the grid's view.
    const name_box = page.getByRole("combobox", { name: "Cell reference" });
    const show = async (
      anchor: { row: number; col: number } | undefined,
      right: number,
      down: number,
    ) => {
      if (!anchor) throw new Error("The Summary sheet lacks the object");
      await name_box.fill(
        `${String.fromCharCode(65 + anchor.col + right)}${anchor.row + down + 1}`,
      );
      await name_box.press("Enter");
      await nextFrames(page);
    };
    await show(
      await page.evaluate(
        () =>
          window.__sheetwriteAnalysisGrid
            ?.getSlicers("summary")
            .find((slicer) => slicer.kind === "timeline")?.anchor,
      ),
      0,
      8,
    );
    await expect(page.getByRole("combobox", { name: "Time Level" })).toBeVisible();
    expect(
      too_small_for_touch(
        await hit_areas(page, "select.sheetwrite-timeline-level", { scroll: false }),
      ),
    ).toEqual([]);
    // Then tap the chart: its Chart Elements button shows on the selected frame.
    await show(
      await page.evaluate(() => window.__sheetwriteAnalysisGrid?.getCharts("summary")[0]?.anchor),
      4,
      0,
    );
    const chart = page.locator(".sheetwrite-object:has(.sheetwrite-object-elements)");
    const box = await chart.boundingBox();
    if (box === null) throw new Error("The chart has no frame");
    await page.touchscreen.tap(Math.max(box.x + 40, 80), box.y + 60);
    await expect(chart.getByRole("button", { name: "Chart Elements" })).toBeVisible();
    expect(
      too_small_for_touch(await hit_areas(page, ".sheetwrite-object-elements", { scroll: false })),
    ).toEqual([]);
  });
});
