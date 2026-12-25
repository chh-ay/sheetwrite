import { fileURLToPath } from "node:url";

import type { Page } from "@playwright/test";

import { expect, test } from "./fixtures.js";

const ROOT = fileURLToPath(new URL("../../", import.meta.url));
/** The page and the built packages, served from the repository through an import map. */
const ORIGIN = "http://grid-theme.test";
const PAGE = `${ORIGIN}/test/browser/grid-theme/index.html`;

/** Every colour the stylesheet has a default for. */
const DEFAULTS = [
  "bg",
  "fg",
  "grid-line",
  "automatic-border",
  "header-bg",
  "header-fg",
  "accent",
  "selection",
  "selection-border",
  "fill-handle",
  "search-match",
  "search-active",
  "highlight",
];

/** What to do to show a part of the grid, and the part. */
const PARTS: ReadonlyArray<[part: string, open: (page: Page) => Promise<void>]> = [
  // The bars have no box of their own.
  [".sheetwrite-viewport:has(.sheetwrite-freeze-grip:not([hidden]))", async () => {}],
  [".sheetwrite-toolbar", async () => {}],
  [".sheetwrite-editor", (page) => page.keyboard.press("F2")],
  [
    ".sheetwrite-validation-combo",
    async (page) => {
      await page.locator(".sheetwrite-viewport").click({ position: { x: 250, y: 70 } });
      // The next paint draws the arrow of a cell with a list.
      await expect(page.locator(".sheetwrite-list-button")).toBeVisible();
      await page.keyboard.press("Alt+ArrowDown");
    },
  ],
  [".sheetwrite-find", (page) => page.keyboard.press("ControlOrMeta+f")],
  [
    ".sheetwrite-context-menu",
    (page) =>
      page.locator(".sheetwrite-viewport").click({ button: "right", position: { x: 300, y: 60 } }),
  ],
];

/** The colours of all elements of the grid, `::before` and `::after` included, by class. */
function colors(page: Page): Promise<string[]> {
  return page.evaluate(() => {
    const properties = [
      "color",
      "backgroundColor",
      "backgroundImage",
      "borderTopColor",
      "borderRightColor",
      "outlineColor",
      "fill",
      "stroke",
      "boxShadow",
      "caretColor",
    ] as const;
    const found = new Set<string>();
    for (const element of document.querySelectorAll('[class*="sheetwrite"]')) {
      for (const pseudo of [undefined, "::before", "::after"]) {
        const style = getComputedStyle(element, pseudo);
        const name = `${element.getAttribute("class")}${pseudo ?? ""}`;
        for (const property of properties) found.add(`${name} ${property}: ${style[property]}`);
      }
    }
    return [...found].sort();
  });
}

for (const scheme of ["light", "dark"]) {
  test(`on a ${scheme} page, a grid with a theme of its own shows no default colour of the stylesheet in any part`, async ({
    page,
  }) => {
    await page.route(`${ORIGIN}/**`, (route) =>
      route.fulfill({ path: `${ROOT}${new URL(route.request().url()).pathname.slice(1)}` }),
    );
    // Two sets of defaults: a part that reads one of them looks different in the two.
    const shown: Record<string, string[]>[] = [];
    for (const default_color of ["#ff0000", "#0000ff"]) {
      await page.goto(PAGE);
      // The values show before the whole grid is there, and a colour read then may be missing.
      await expect(page.locator("html[data-started]")).toBeAttached();
      await page.evaluate((name) => {
        document.documentElement.dataset.theme = name;
      }, scheme);
      await page.addStyleTag({
        // As strong as the dark theme's own defaults.
        content: `html .sheetwrite.sheetwrite { ${DEFAULTS.map((name) => `--sheetwrite-${name}: ${default_color};`).join(" ")} }`,
      });
      await page.locator(".sheetwrite-viewport").click({ position: { x: 100, y: 60 } });
      // The toolbar's code loads on its own. Until then, a stand-in has other elements.
      await expect(page.locator(".sheetwrite-chrome-placeholder")).toHaveCount(0);
      const by_part: Record<string, string[]> = {};
      for (const [part, open] of PARTS) {
        await open(page);
        await expect(page.locator(part).first()).toBeVisible();
        by_part[part] = await colors(page);
        await page.keyboard.press("Escape");
      }
      shown.push(by_part);
    }
    expect(shown[0]).toEqual(shown[1]);
  });
}
