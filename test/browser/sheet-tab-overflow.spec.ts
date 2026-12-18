import type { Locator, Page } from "@playwright/test";

import type { Grid } from "../../packages/core/src/types.js";
import { expect, nextFrames, test } from "./fixtures.js";

declare global {
  interface Window {
    __sheetwriteSpreadsheetGrid?: Grid;
    __sheetwriteAnalysisGrid?: Grid;
  }
}

// When the sheet tabs overflow their strip, Excel shows scroll arrows at its
// edges, and a right-click on them lists every sheet. Here the arrows show
// only while the tabs overflow; they scroll by a sheet, and a right-click, a
// long press or the context menu key on either lists every sheet.

const SHEETS = ["Dashboard", "Orders", "Report", "Pivot", "Formulas", "History"];

async function open(page: Page, width: number, extra_sheets: readonly string[]): Promise<void> {
  await page.setViewportSize({ width, height: 900 });
  await page.goto("/showcases/spreadsheet/");
  await expect(page.getByRole("button", { name: "Narrow" })).toBeEnabled();
  await page.evaluate((names) => {
    const grid = window.__sheetwriteSpreadsheetGrid;
    for (const name of names) {
      grid?.addSheet({
        id: name.toLowerCase(),
        name,
        rowCount: 5,
        columns: [{ key: "a", header: "A", width: 80, type: "general" }],
      });
    }
    grid?.setActiveSheet("sales");
  }, extra_sheets);
  await nextFrames(page);
  await nextFrames(page);
}

/** Whether the sheet's tab shows in full between the strip's arrows and + button. */
function tab_in_view(page: Page, name: string): Promise<boolean> {
  return page.evaluate((sheet) => {
    const strip = document.querySelector(".sheetwrite-shell-tabs");
    const tab = strip?.querySelector(`[aria-label="${sheet} sheet"]`);
    if (!strip || !tab) return false;
    const box = tab.getBoundingClientRect();
    const previous = strip
      .querySelector(".sheetwrite-tab-scroll-previous")
      ?.getBoundingClientRect();
    const end = strip.querySelector(".sheetwrite-tab-end")?.getBoundingClientRect();
    const left = Math.max(strip.getBoundingClientRect().left, previous?.right ?? 0);
    const right = Math.min(strip.getBoundingClientRect().right, end?.left ?? Infinity);
    return box.left >= left - 1 && box.right <= right + 1;
  }, name);
}

test("overflowing tabs show labelled scroll arrows that scroll by a sheet @portability", async ({
  page,
}) => {
  await open(page, 834, SHEETS);
  const strip = page.locator(".sheetwrite-shell-tabs");
  const previous = strip.getByRole("button", { name: "Show earlier sheets" });
  const next = strip.getByRole("button", { name: "Show later sheets" });
  await expect(previous).toBeVisible();
  await expect(next).toBeVisible();
  // An icon never stands alone: a name, and a tooltip that names the list too.
  await expect(next).toHaveAttribute("title", /list of all sheets/);
  await expect(previous).toHaveAttribute("aria-disabled", "true");
  for (const arrow of [previous, next]) {
    const box = await arrow.boundingBox();
    // To a hundredth of a pixel: Firefox lays out in sixtieths of a pixel.
    expect(Math.round((box?.width ?? 0) * 100) / 100).toBeGreaterThanOrEqual(24);
    expect(Math.round((box?.height ?? 0) * 100) / 100).toBeGreaterThanOrEqual(24);
  }

  expect(await tab_in_view(page, "History")).toBe(false);
  for (let press = 0; press < SHEETS.length && !(await tab_in_view(page, "History")); press++) {
    await next.click();
    await nextFrames(page);
  }
  expect(await tab_in_view(page, "History")).toBe(true);
  await expect(next).toHaveAttribute("aria-disabled", "true");
  await expect(previous).toHaveAttribute("aria-disabled", "false");
});

test("a right-click, the context menu key or a long press on an arrow lists every sheet", async ({
  page,
}) => {
  await open(page, 834, SHEETS);
  const strip = page.locator(".sheetwrite-shell-tabs");
  const next = strip.getByRole("button", { name: "Show later sheets" });
  const list = page.getByRole("group", { name: "All sheets" });

  await next.click({ button: "right" });
  await expect(list).toBeVisible();
  await expect(list.getByRole("button")).toHaveCount(9);
  await expect(list.getByRole("button", { name: "Sales" })).toHaveAttribute("aria-current", "true");
  await list.getByRole("button", { name: "Pivot" }).click();
  await expect(list).toHaveCount(0);
  expect(await page.evaluate(() => window.__sheetwriteSpreadsheetGrid?.getActiveSheet())).toBe(
    "pivot",
  );
  expect(await tab_in_view(page, "Pivot")).toBe(true);

  // Keyboard: the context menu key (Shift+F10) on the focused arrow, then the arrow keys.
  await next.focus();
  await page.keyboard.press("Shift+F10");
  await expect(list).toBeVisible();
  await page.keyboard.press("End");
  await page.keyboard.press("Enter");
  expect(await page.evaluate(() => window.__sheetwriteSpreadsheetGrid?.getActiveSheet())).toBe(
    "history",
  );
  expect(await tab_in_view(page, "History")).toBe(true);

  // Touch: a press held on the arrow.
  await next.dispatchEvent("pointerdown", { pointerType: "touch", clientX: 0, clientY: 0 });
  await expect(list).toBeVisible({ timeout: 2_000 });
  await page.keyboard.press("Escape");
  await expect(list).toHaveCount(0);
});

test("tabs that fit show no scroll arrows", async ({ page }) => {
  await open(page, 1_440, []);
  await expect(page.locator(".sheetwrite-shell-tabs .sheetwrite-tab-scroll")).toHaveCount(2);
  await expect(page.locator(".sheetwrite-shell-tabs .sheetwrite-tab-scroll:visible")).toHaveCount(
    0,
  );
});

/** Whether each edge of the strip draws the fade that cut tab text fades into. */
function fades(page: Page): Promise<{ start: boolean; end: boolean }> {
  return page.evaluate(() => {
    const strip = document.querySelector(".sheetwrite-shell-tabs");
    const drawn = (element: Element | null | undefined) =>
      element ? getComputedStyle(element, "::before").backgroundImage.includes("gradient") : false;
    return {
      start: drawn(strip?.querySelector(".sheetwrite-tab-scroll-previous")),
      end: drawn(strip?.querySelector(".sheetwrite-tab-end")),
    };
  });
}

/**
 * The labels of inactive tabs that still show in part beside the leading
 * arrow, which cuts them, past the cover the arrow draws over the rest. The
 * active tab is left out: it always shows whole.
 */
function shown_cut_at_start(page: Page): Promise<string[]> {
  return page.evaluate(() => {
    const strip = document.querySelector(".sheetwrite-shell-tabs");
    const previous = strip?.querySelector(".sheetwrite-tab-scroll-previous");
    if (!strip || !(previous instanceof HTMLElement) || previous.hidden) return [];
    const edge = previous.getBoundingClientRect().right;
    const cover = getComputedStyle(previous, "::before");
    const covered_to =
      cover.content !== "none" && cover.backgroundImage === "none"
        ? edge + Number.parseFloat(cover.width)
        : edge;
    return [...strip.querySelectorAll<HTMLElement>(".sheetwrite-tab:not(.sheetwrite-tab-active)")]
      .filter((tab) => {
        const box = tab.getBoundingClientRect();
        return box.left < edge - 1 && box.right > covered_to + 1;
      })
      .map((tab) => tab.textContent ?? "");
  });
}

/** The same before the trailing arrow and +, past the cover the strip's end draws on a phone. */
function shown_cut_at_end(page: Page): Promise<string[]> {
  return page.evaluate(() => {
    const strip = document.querySelector(".sheetwrite-shell-tabs");
    const end = strip?.querySelector(".sheetwrite-tab-end");
    if (!strip || !end) return [];
    const edge = end.getBoundingClientRect().left;
    const cover = getComputedStyle(end, "::before");
    const covered_from =
      cover.content !== "none" && cover.backgroundImage === "none"
        ? edge - Number.parseFloat(cover.width)
        : edge;
    return [...strip.querySelectorAll<HTMLElement>(".sheetwrite-tab:not(.sheetwrite-tab-active)")]
      .filter((tab) => {
        const box = tab.getBoundingClientRect();
        return box.right > edge + 1 && box.left < covered_from - 1;
      })
      .map((tab) => tab.textContent ?? "");
  });
}

test("no part of an inactive tab shows beside the leading arrow, and cut tab text fades out before the trailing one", async ({
  page,
}) => {
  await open(page, 834, SHEETS);
  expect(await fades(page)).toEqual({ start: false, end: true });
  const next = page
    .locator(".sheetwrite-shell-tabs")
    .getByRole("button", { name: "Show later sheets" });
  for (let press = 0; press < SHEETS.length && !(await tab_in_view(page, "History")); press++) {
    await next.click();
    await nextFrames(page);
    expect(await shown_cut_at_start(page)).toEqual([]);
  }
  expect(await fades(page)).toEqual({ start: false, end: false });

  // On a phone no sliver of a tab shows beside either arrow at any step:
  // beside the leading one as in Excel, and the trailing end covers its cut tab.
  const many = Array.from({ length: 14 }, (_, index) => `Region ${index + 1}`);
  await open(page, 390, many);
  const phone_next = page
    .locator(".sheetwrite-shell-tabs")
    .getByRole("button", { name: "Show later sheets" });
  const tab_count = await page.locator(".sheetwrite-shell-tabs .sheetwrite-tab").count();
  for (let press = 1; press < tab_count; press++) {
    if ((await phone_next.getAttribute("aria-disabled")) === "true") break;
    expect(await shown_cut_at_end(page), `after ${press - 1} presses`).toEqual([]);
    await phone_next.click();
    await nextFrames(page);
    expect(await shown_cut_at_start(page), `after ${press} presses`).toEqual([]);
  }

  await open(page, 1_440, []);
  expect(await fades(page)).toEqual({ start: false, end: false });
});

test("on a phone the scroll arrows and + cover the tabs scrolled under them", async ({ page }) => {
  const many = Array.from({ length: 14 }, (_, index) => `Region ${index + 1}`);
  await open(page, 390, many);
  const strip = page.locator(".sheetwrite-shell-tabs");
  const previous = strip.getByRole("button", { name: "Show earlier sheets" });
  const next = strip.getByRole("button", { name: "Show later sheets" });
  // Scrolled into the middle, so tabs pass under both ends.
  for (let press = 0; press < 4; press++) await next.click();
  await page.mouse.move(0, 0);
  await nextFrames(page);
  await expect(previous).toHaveAttribute("aria-disabled", "false");
  await expect(next).toHaveAttribute("aria-disabled", "false");
  const covers = [previous, strip.locator(".sheetwrite-tab-end")];
  await previous.scrollIntoViewIfNeeded();
  // What each one draws must not change when the tabs under it are hidden.
  // Only the whole pixels inside it are its own: a pixel its edge crosses
  // also holds what lies beside it, which the page may raster differently.
  const inside = async (cover: Locator) => {
    const box = await cover.boundingBox();
    if (box === null) throw new Error("A tab strip cover has no box");
    const left = Math.ceil(box.x);
    const top = Math.ceil(box.y);
    const clip = {
      x: left,
      y: top,
      width: Math.floor(box.x + box.width) - left,
      height: Math.floor(box.y + box.height) - top,
    };
    return page.screenshot({ clip });
  };
  const with_tabs = await Promise.all(covers.map(inside));
  const again = await Promise.all(covers.map(inside));
  const facts = () =>
    page.evaluate(() => {
      const box = (selector: string) => {
        const rect = document.querySelector(selector)?.getBoundingClientRect();
        return rect
          ? [rect.x, rect.y, rect.width, rect.height].map((value) => Math.round(value * 100) / 100)
          : null;
      };
      return {
        scroll: Math.round(scrollY * 100) / 100,
        zoom: window.__sheetwriteSpreadsheetGrid?.getZoom(),
        previous: box(".sheetwrite-shell-tabs .sheetwrite-tab-scroll-previous"),
        strip: box(".sheetwrite-shell-tabs"),
        list: box(".sheetwrite-shell-tabs .sheetwrite-tablist"),
        app: box(".sw-showcase__app"),
        host: box(".sw-showcase__grid"),
        animations: document.getAnimations().map((animation) => {
          const target = (animation.effect as KeyframeEffect | null)?.target;
          return `${target?.className.toString().slice(0, 40)} ${animation.playState}`;
        }),
      };
    });
  const before_hiding = await facts();
  await strip.locator(".sheetwrite-tablist").evaluate((list) => {
    list.style.visibility = "hidden";
  });
  const without_tabs = await Promise.all(covers.map(inside));
  const difference = (one: Buffer, other: Buffer) =>
    page.evaluate(
      async ([first, second]) => {
        const read = async (source: string) => {
          const bytes = Uint8Array.from(atob(source), (letter) => letter.charCodeAt(0));
          const bitmap = await createImageBitmap(new Blob([bytes], { type: "image/png" }));
          const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
          const context = canvas.getContext("2d");
          if (!context) throw new Error("no 2d context");
          context.drawImage(bitmap, 0, 0);
          return context.getImageData(0, 0, bitmap.width, bitmap.height);
        };
        const [a, b] = await Promise.all([read(first ?? ""), read(second ?? "")]);
        if (!a || !b) return "unread";
        const pixels: string[] = [];
        let count = 0;
        for (let index = 0; index < a.data.length; index += 4) {
          const same = [0, 1, 2, 3].every(
            (channel) => a.data[index + channel] === b.data[index + channel],
          );
          if (same) continue;
          count++;
          if (pixels.length < 12) {
            const x = (index / 4) % a.width;
            const y = Math.floor(index / 4 / a.width);
            pixels.push(
              `${x},${y}:${[...a.data.slice(index, index + 3)].join("/")}>${[...b.data.slice(index, index + 3)].join("/")}`,
            );
          }
        }
        return `${a.width}x${a.height} vs ${b.width}x${b.height}, ${count} differ: ${pixels.join(" ")}`;
      },
      [one.toString("base64"), other.toString("base64")],
    );
  const first_with = with_tabs[0];
  const first_again = again[0];
  const first_without = without_tabs[0];
  const report =
    first_with && first_again && first_without
      ? JSON.stringify({
          steady: await difference(first_with, first_again),
          hidden: await difference(first_again, first_without),
          before_hiding,
          after_hiding: await facts(),
        })
      : "no shots";
  expect(
    with_tabs.map((shot, index) => without_tabs[index]?.equals(shot)),
    report,
  ).toEqual([true, true]);
});

test.describe("on a touch phone", () => {
  test.use({ hasTouch: true, isMobile: true });

  test("a long selection status leaves the active tab whole between the 44 px arrows and +", async ({
    page,
  }) => {
    await open(page, 390, []);
    // Three columns give the status its longest line: Average, Count and Sum.
    const name_box = page.getByRole("textbox", { name: "Cell reference" }).first();
    await name_box.fill("A1:A12,E1:E12,G1:G12");
    await name_box.press("Enter");
    await nextFrames(page);
    await nextFrames(page);
    await expect(page.locator(".sheetwrite-shell-status")).toContainText("Sum");
    await expect(page.getByRole("button", { name: "Show later sheets" })).toBeVisible();
    expect(await tab_in_view(page, "Sales")).toBe(true);
  });

  test("an idle status that only says Ready gives its room to the tabs, and Edit brings it back", async ({
    page,
  }) => {
    // At 390 the three sheets fit whole, so no arrow shows.
    await open(page, 390, []);
    await expect(page.getByRole("button", { name: "Show later sheets" })).toBeHidden();
    for (const name of ["Sales", "Summary", "Targets"])
      expect(await tab_in_view(page, name)).toBe(true);
    // At 320 they overflow; the arrows leave the active tab whole, whichever it is.
    for (const sheet of ["sales", "summary"]) {
      await open(page, 320, []);
      await page.evaluate((id) => window.__sheetwriteSpreadsheetGrid?.setActiveSheet(id), sheet);
      await nextFrames(page);
      await nextFrames(page);
      expect(await tab_in_view(page, sheet === "sales" ? "Sales" : "Summary")).toBe(true);
    }
    const status = page.locator(".sheetwrite-shell-status");
    expect((await status.boundingBox())?.width ?? 0).toBeLessThan(1);
    await page.evaluate(() => window.__sheetwriteSpreadsheetGrid?.beginEdit(1, 1));
    await expect(status).toContainText("Edit");
    expect((await status.boundingBox())?.width ?? 0).toBeGreaterThan(20);
  });

  test("the selected tab shows whole between the arrows once the page has loaded, and after each activation", async ({
    page,
  }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto("/showcases/analysis/");
    // The demo boots as it nears the screen, after the strip first laid out.
    await expect
      .poll(() => page.evaluate(() => Boolean(window.__sheetwriteAnalysisGrid)), {
        timeout: 30_000,
      })
      .toBe(true);
    await expect(page.getByRole("button", { name: "Show later sheets" })).toBeVisible();
    await expect.poll(() => tab_in_view(page, "Summary")).toBe(true);

    const names = await page.evaluate(() => {
      const grid = window.__sheetwriteAnalysisGrid;
      if (!grid) throw new Error("The analysis showcase has not published its grid");
      return grid.exportSnapshot().sheets.map(({ id, name }) => ({ id, name }));
    });
    for (const { id, name } of names) {
      await page.evaluate((sheet) => window.__sheetwriteAnalysisGrid?.setActiveSheet(sheet), id);
      await expect.poll(() => tab_in_view(page, name)).toBe(true);
    }
  });

  test("a selected tab wider than the room between the arrows shortens its name, and no tab shows beside the arrows or +", async ({
    page,
  }) => {
    // Each grid's selected tab is wider than its strip's room at these widths.
    const showcases = [
      { path: "/showcases/collaboration/", status: "clb-status", width: PHONE_NARROW_PX },
      { path: "/showcases/collaboration/#database", status: "dbx-status", width: PHONE_NARROW_PX },
      { path: "/showcases/collaboration/#database", status: "dbx-status", width: PHONE_PX },
    ] as const;
    for (const { path, status, width } of showcases) {
      await page.setViewportSize({ width, height: PHONE_HEIGHT_PX });
      await page.goto(path);
      // A change of tab keeps the page's scroll, and a demo boots as it nears the screen.
      await page.evaluate(() => window.scrollTo(0, 0));
      await expect(page.getByTestId(status)).toHaveAttribute("data-status", "ready", {
        timeout: SHOWCASE_READY_MS,
      });
      await nextFrames(page);
      const where = `${path} at ${width} px`;
      const bars = page.locator(".sheetwrite-tabbar:visible");
      expect(await bars.count(), where).toBeGreaterThan(0);
      for (const bar of await bars.all()) {
        await bar.scrollIntoViewIfNeeded();
        await expect(bar.getByRole("button", { name: "Show earlier sheets" }), where).toBeVisible();
        expect(await active_tab_whole(bar), where).toBe(true);
        const beside = await beside_arrows(page, bar);
        await bar.locator(".sheetwrite-tablist").evaluate((list) => {
          list.style.visibility = "hidden";
        });
        expect(await beside_arrows(page, bar), where).toEqual(beside);
      }
    }
  });
});

const PHONE_NARROW_PX = 320;
const PHONE_PX = 390;
const PHONE_HEIGHT_PX = 844;
const SHOWCASE_READY_MS = 30_000;

/** Whether the bar's selected tab lies whole between its leading arrow and its trailing arrow and +. */
function active_tab_whole(bar: Locator): Promise<boolean> {
  return bar.evaluate((host) => {
    const tab = host.querySelector(".sheetwrite-tab-active")?.getBoundingClientRect();
    const previous = host.querySelector(".sheetwrite-tab-scroll-previous")?.getBoundingClientRect();
    const end = host.querySelector(".sheetwrite-tab-end")?.getBoundingClientRect();
    if (!tab || !previous || !end) return false;
    return tab.left >= previous.right - 1 && tab.right <= end.left + 1;
  });
}

/**
 * What the page draws in the bar's padding beside its leading arrow and past
 * its trailing arrow and +, in whole pixels: only the bar's surface belongs
 * there, never part of a tab scrolled under the arrows.
 */
async function beside_arrows(page: Page, bar: Locator): Promise<string[]> {
  const gaps = await bar.evaluate((host) => {
    const box = host.getBoundingClientRect();
    const previous = host.querySelector(".sheetwrite-tab-scroll-previous")?.getBoundingClientRect();
    const end = host.querySelector(".sheetwrite-tab-end")?.getBoundingClientRect();
    if (!previous || !end) return [];
    return [
      { from: box.left, to: previous.left },
      { from: end.right, to: box.right },
    ].map(({ from, to }) => ({
      x: Math.ceil(from),
      y: Math.ceil(box.top),
      width: Math.floor(to) - Math.ceil(from),
      height: Math.floor(box.bottom) - Math.ceil(box.top),
    }));
  });
  const shots = gaps
    .filter((clip) => clip.width > 0 && clip.height > 0)
    .map((clip) => page.screenshot({ clip }));
  return (await Promise.all(shots)).map((shot) => shot.toString("base64"));
}

test("the list of all sheets stays inside the page and shows that it scrolls", async ({ page }) => {
  // Twenty sheets: more than the list shows before it scrolls, and too many to fit at 1440 px.
  const many = Array.from({ length: 17 }, (_, index) => `Region ${index + 1}`);
  for (const width of [1_440, 834, 390, 320]) {
    await open(page, width, many);
    const next = page
      .locator(".sheetwrite-shell-tabs")
      .getByRole("button", { name: "Show later sheets" });
    await next.click({ button: "right" });
    const list = page.getByRole("group", { name: "All sheets" });
    await expect(list).toBeVisible();
    const layout = await page.evaluate(() => {
      const frame = document.querySelector(".sheetwrite-tab-list");
      const items = document.querySelector<HTMLElement>(".sheetwrite-tab-list-items");
      if (!frame || !items) return null;
      const box = frame.getBoundingClientRect();
      const row = items.querySelector("button")?.getBoundingClientRect().height ?? 0;
      return {
        inside:
          box.left >= 0 &&
          box.top >= 0 &&
          box.right <= document.documentElement.clientWidth &&
          box.bottom <= document.documentElement.clientHeight,
        rowsShown: Math.round(items.clientHeight / row),
        scrolls: items.scrollHeight > items.clientHeight,
        moreBelow: items.hasAttribute("data-more-below"),
        mask: getComputedStyle(items).maskImage,
      };
    });
    expect(layout?.inside, `${width} px`).toBe(true);
    expect(layout?.rowsShown, `${width} px`).toBeGreaterThanOrEqual(12);
    expect(layout?.scrolls, `${width} px`).toBe(true);
    expect(layout?.moreBelow, `${width} px`).toBe(true);
    expect(layout?.mask, `${width} px`).toContain("gradient");
    await page.keyboard.press("Escape");
  }
});
