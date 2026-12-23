import type { Locator, Page } from "@playwright/test";

import { BOX_ROUNDING_PX, expect, siteUrl, test, waitForHydration } from "./fixtures.js";

// Shared docs controls in a real browser; the code-enhancements unit tests own
// their logic.

const INSTALLATION_URL = siteUrl("/docs/start/installation/");
const FIRST_GRID_URL = siteUrl("/docs/start/first-grid/");
/** The page clock runs on to this point, then stops; timers then fire only on demand. */
const CLOCK_PAUSE_LEAD_MS = 1_000;

function framework_tabs(page: Page): Locator {
  return page.getByRole("tablist", { name: "Framework" }).first().getByRole("tab");
}

test("framework tabs keep one tab stop, follow the keys, and synchronize and persist across guides", async ({
  page,
}) => {
  await page.goto(INSTALLATION_URL);
  await waitForHydration(page);
  const tabs = framework_tabs(page);
  // The article mounts after hydration; wait for its tabs before counting them.
  await expect(tabs.first()).toBeVisible();
  const count = await tabs.count();
  expect(count).toBeGreaterThan(2);
  const expect_active = async (index: number) => {
    const tab = tabs.nth(index);
    await expect(tab).toHaveAttribute("aria-selected", "true");
    await expect(tab).toBeFocused();
    await expect(tabs.and(page.locator('[tabindex="0"]'))).toHaveCount(1);
    await expect(tab).toHaveAttribute("tabindex", "0");
  };
  await tabs.first().click();
  await expect_active(0);
  for (const [key, index] of [
    ["ArrowRight", 1],
    ["ArrowLeft", 0],
    ["ArrowLeft", count - 1],
    ["Home", 0],
    ["End", count - 1],
  ] as const) {
    await page.keyboard.press(key);
    await expect_active(index);
  }

  const framework_panel = page.getByRole("tabpanel", { name: /^(Vanilla|React|Vue|Svelte)$/ });
  const tab = (name: string) => page.getByRole("tab", { name, exact: true });
  const stored_framework = () => page.evaluate(() => localStorage.getItem("sheetwrite-framework"));
  // The shown panel's code is highlighted, also in a panel that was hidden at load.
  const expect_highlighted = async (language: string) => {
    const colors = await framework_panel
      .locator(`pre[data-language="${language}"] .code`)
      .first()
      .evaluate((code) => ({
        code: getComputedStyle(code).color,
        tokens: Array.from(
          code.querySelectorAll<HTMLElement>("span[style]"),
          (token) => getComputedStyle(token).color,
        ),
      }));
    expect(
      colors.tokens.some((color) => color !== colors.code),
      language,
    ).toBe(true);
  };
  await tab("React").click();
  await expect(framework_panel).toContainText("@sheetwrite/react");
  await expect_highlighted("tsx");
  expect(await stored_framework()).toBe("React");

  // A guide can hold several framework tab groups; every one follows the choice.
  await page.goto("/docs/frameworks/lifecycle/");
  const groups = await page.getByRole("tablist", { name: "Framework" }).all();
  expect(groups.length).toBeGreaterThan(1);
  const expect_every_group = async (name: string) => {
    for (const group of groups) {
      await expect(group.getByRole("tab", { name, exact: true })).toHaveAttribute(
        "aria-selected",
        "true",
      );
    }
  };
  await expect_every_group("React");
  await expect(framework_panel.first()).toContainText("SheetwriteGrid");
  const [first_group] = groups;
  if (!first_group) throw new Error("The lifecycle guide has no framework tabs");
  await first_group.getByRole("tab", { name: "Vue", exact: true }).click();
  await expect_every_group("Vue");
  expect(await stored_framework()).toBe("Vue");
  await page.goto(INSTALLATION_URL);
  await expect(tab("Vue")).toHaveAttribute("aria-selected", "true");
  await expect_highlighted("vue");
  await tab("Svelte").click();
  await expect_highlighted("svelte");
});

test("with storage blocked, a malformed fragment and forced colors, preference controls work and show focus", async ({
  page,
}) => {
  await page.addInitScript(() => {
    Object.defineProperty(window, "localStorage", {
      configurable: true,
      get() {
        throw new DOMException("Storage is blocked", "SecurityError");
      },
    });
  });
  await page.emulateMedia({ forcedColors: "active" });
  // The fixture fails the test on any page error.
  await page.goto(`${INSTALLATION_URL}#%`);
  await waitForHydration(page);
  const outline_of_focused = () =>
    page.evaluate(() => {
      const focused = document.activeElement;
      return focused === null ? "none" : getComputedStyle(focused).outlineStyle;
    });
  // Keyboard focus shows in forced colors: the skip link, then the theme button.
  await page.keyboard.press("Tab");
  expect(await page.evaluate(() => document.activeElement?.tagName)).toBe("A");
  expect(await outline_of_focused()).toBe("solid");
  const theme_button = page.getByRole("button", { name: /^Use (light|dark) theme$/ });
  await theme_button.focus();
  expect(await outline_of_focused()).toBe("solid");

  const tabs = framework_tabs(page);
  await tabs.nth(1).click();
  await expect(tabs.nth(1)).toHaveAttribute("aria-selected", "true");
  // Each framework tab holds its own install command; use the visible one.
  const terminal = page.locator(".sw-terminal:visible").first();
  await terminal.getByRole("tab", { name: "pnpm", exact: true }).click();
  await expect(terminal.locator("pre")).toContainText("pnpm add");

  const theme = await page.evaluate(() => document.documentElement.dataset.theme);
  await theme_button.click();
  await expect(page.locator("html")).not.toHaveAttribute("data-theme", theme ?? "");
});

test("the package command shares the code block's copy button, and its feedback follows the copied command", async ({
  page,
}) => {
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  await page.setViewportSize({ width: 1440, height: 900 });
  // A paused clock keeps the feedback timer from clearing "Copied" on its own.
  await page.clock.install();
  await page.goto(INSTALLATION_URL);
  await waitForHydration(page);
  await page.clock.pauseAt(Date.now() + CLOCK_PAUSE_LEAD_MS);
  const tab = page.getByRole("tabpanel").filter({ visible: true }).first();
  const terminal = tab.locator(".sw-terminal").first();
  const command_copy = terminal.locator(".sw-terminal__copy");
  const block_copy = tab.locator(".expressive-code .copy button").first();
  await tab.locator(".expressive-code .frame").first().hover();
  const [command, block] = await Promise.all([
    command_copy.boundingBox(),
    block_copy.boundingBox(),
  ]);
  if (command === null || block === null) throw new Error("A copy button has no box.");
  expect([command.width, command.height]).toEqual([block.width, block.height]);
  // Both show only the icon; the label is for screen readers.
  const visible_label_width = await command_copy
    .locator("span")
    .evaluate((label) => label.getBoundingClientRect().width);
  expect(visible_label_width).toBeLessThanOrEqual(1);
  const [command_radius, block_radius] = await Promise.all(
    [command_copy, block_copy].map((button) =>
      button.evaluate((element) => getComputedStyle(element).borderTopLeftRadius),
    ),
  );
  expect(command_radius).toBe(block_radius);

  await terminal.getByRole("tab", { name: "npm", exact: true }).click();
  await terminal.getByRole("button", { name: "Copy" }).click();
  await expect(terminal.getByRole("button", { name: "Copied" })).toBeVisible();
  await terminal.getByRole("tab", { name: "pnpm", exact: true }).click();
  await expect(command_copy).toHaveText("Copy");
  expect(await page.evaluate(() => navigator.clipboard.readText())).toContain("npm install");
});

const PHONE_VIEWPORT = { width: 390, height: 844 };

/** The complete first grid's code, and a name in it that leads to a reference page. */
async function first_grid_code(page: Page): Promise<{ code: Locator; name: Locator }> {
  // The URL and shell can change before lazy MDX replaces the old article.
  const example = page.getByRole("figure", { name: "Complete first grid", exact: true });
  await expect(example).toBeVisible();
  return {
    code: example.locator("pre"),
    name: example.locator("a[data-sw-explains][href]", { hasText: "createGrid" }).first(),
  };
}

test("resting on a code name shows a note beside the code; a click explains it under its line", async ({
  page,
}) => {
  await page.goto(FIRST_GRID_URL);
  await waitForHydration(page);
  const { code, name } = await first_grid_code(page);
  const note = code.locator(".sw-code-note");
  const explanation = code.getByRole("group");
  const height = (await code.boundingBox())?.height;

  await name.hover();
  await expect(note).toBeVisible();
  expect((await code.boundingBox())?.height).toBe(height);
  const text_end = await name.evaluate((element) => {
    const range = document.createRange();
    range.selectNodeContents(element.closest(".ec-line") ?? element);
    return range.getBoundingClientRect().right;
  });
  expect((await note.boundingBox())?.x).toBeGreaterThan(text_end);

  await name.click();
  await expect(page).toHaveURL(FIRST_GRID_URL);
  await expect(note).toHaveCount(0);
  const line = await name.boundingBox();
  const opened = await explanation.boundingBox();
  if (line === null || opened === null) throw new Error("The name or its explanation has no box.");
  expect(opened.y).toBeGreaterThanOrEqual(line.y + line.height - BOX_ROUNDING_PX);
  await expect(explanation.getByRole("link", { name: "Reference" })).toHaveAttribute(
    "href",
    (await name.getAttribute("href")) ?? "",
  );

  // Selecting the code leaves the explanation out.
  const selected = await code.evaluate((element) => {
    getSelection()?.selectAllChildren(element);
    return getSelection()?.toString() ?? "";
  });
  expect(selected).toContain("createGrid(");
  expect(selected).not.toContain("Reference");

  await explanation.getByRole("link", { name: "Reference" }).focus();
  await page.keyboard.press("Escape");
  await expect(explanation).toHaveCount(0);
  await expect(name).toBeFocused();
});

test("code names still explain themselves after a visit to another page", async ({ page }) => {
  await page.goto(FIRST_GRID_URL);
  await waitForHydration(page);
  await (await first_grid_code(page)).name.click();
  await page
    .getByRole("navigation", { name: "Documentation" })
    .getByRole("link", { name: "Installation", exact: true })
    .click();
  await expect(page).toHaveURL(INSTALLATION_URL);
  await expect(page.locator(".sw-code-explanation")).toHaveCount(0);
  await page.goBack();
  await expect(page).toHaveURL(FIRST_GRID_URL);
  const { code, name } = await first_grid_code(page);
  await name.click();
  await expect(code.getByRole("group")).toHaveCount(1);
});

test.describe("on a touch screen", () => {
  test.use({ hasTouch: true, isMobile: true, viewport: PHONE_VIEWPORT });

  test("a tap explains a code name within the visible width, also when the code is scrolled", async ({
    page,
  }) => {
    await page.goto(FIRST_GRID_URL);
    await waitForHydration(page);
    const { code, name } = await first_grid_code(page);
    await code.evaluate((element) => {
      element.scrollLeft = 24;
    });
    await name.tap();
    await expect(page).toHaveURL(FIRST_GRID_URL);
    const explanation = code.getByRole("group");
    await expect(explanation).toBeVisible();
    const box = await explanation.boundingBox();
    if (box === null) throw new Error("The explanation has no box.");
    expect(box.x).toBeGreaterThanOrEqual(0);
    expect(box.x + box.width).toBeLessThanOrEqual(PHONE_VIEWPORT.width);
  });
});

test("the render comparison shows one chart, the one its rows, measure and machine choices name @portability", async ({
  page,
}) => {
  await page.goto(siteUrl("/docs/performance/render/"));
  const sheet = page.locator(".cmp-sheet");
  const shown_panels = sheet.locator(".cmp-sheet__panel:visible");
  await expect(shown_panels).toHaveCount(1);
  await expect(shown_panels.getByText("Median time at 100k rows", { exact: true })).toBeVisible();
  await sheet.getByRole("radiogroup", { name: "Rows" }).getByText("1k", { exact: true }).click();
  await sheet.getByRole("radiogroup", { name: "Measure" }).getByText("Memory").click();
  await expect(shown_panels).toHaveCount(1);
  await expect(
    shown_panels.getByText("Median heap after the step at 1k rows", { exact: true }),
  ).toBeVisible();
  await sheet.getByRole("radiogroup", { name: "Machine" }).getByText("Mac").click();
  await expect(shown_panels).toHaveCount(1);
  await expect(shown_panels).toHaveAttribute("data-machine", "mac");
});
