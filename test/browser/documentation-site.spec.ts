import { readFileSync } from "node:fs";

import type { Page } from "@playwright/test";

import {
  BOX_ROUNDING_PX,
  expect,
  nextFrames,
  siteUrl,
  test,
  waitForHydration,
} from "./fixtures.js";

declare global {
  interface Window {
    /** Each text a canvas drew, for the narrow-phone test of the home page. */
    __sheetwriteDrawnText?: string[];
  }
}

// The served site, real layout and the real Pagefind index. Unit and deployment
// tests own the logic (moved-pages, search-ranking, prepare-docs-deployment).

/** Just below the sticky header, where lib/shell.ts reads the current heading. */
const READING_LINE_PX = 80;

test("an old heading link is forwarded, and a long outline keeps the entry being read in view", async ({
  page,
}) => {
  // The heading moved to another page than the redirect target; the target forwards it.
  await page.goto("/docs/guides/configuration/#datasource-pages");
  await expect(page).toHaveURL(/\/docs\/features\/data\/datasources\/#requests-and-pages$/);
  await expect(page.locator("#requests-and-pages")).toBeInViewport();
  // A heading renamed on the redirect target swaps the fragment in place.
  await page.goto("/docs/guides/collaboration/#revisions");
  await expect(page).toHaveURL(/\/docs\/features\/collaboration\/#restoring-versions$/);
  await expect(page.locator("#restoring-versions")).toBeInViewport();

  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/docs/releases/0.7.0/");
  await waitForHydration(page);
  const rail = page.getByRole("navigation", { name: "On this page" });
  // The outline is longer than its column, so it scrolls there.
  expect(await rail.evaluate((element) => element.scrollHeight > element.clientHeight)).toBe(true);
  await expect(rail).toHaveAttribute("data-more", "end");
  // Read down to the last entry: it is marked and shown inside the column.
  const last = rail.getByRole("link").last();
  const id = decodeURIComponent((await last.getAttribute("href"))?.slice(1) ?? "");
  await page.evaluate(
    ({ heading, line }) => {
      const top = document.getElementById(heading)?.getBoundingClientRect().top ?? 0;
      window.scrollTo(0, window.scrollY + top - line);
    },
    { heading: id, line: READING_LINE_PX },
  );
  await expect(last).toHaveAttribute("aria-current", "location");
  const [rail_box, last_box] = await Promise.all([rail.boundingBox(), last.boundingBox()]);
  if (rail_box === null || last_box === null) throw new Error("The outline has no box.");
  // A scroll position is a whole pixel, an entry's edge is not.
  const outside = last_box.y + last_box.height - (rail_box.y + rail_box.height);
  expect(outside).toBeLessThanOrEqual(1);
  await expect(rail).toHaveAttribute("data-more", "start");
});

test("the home page shows its plan before the engine, runs it after the page has loaded, and follows an edit through the page", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const response = await page.goto("/");
  expect(response?.ok()).toBe(true);
  // The page as served already holds the plan's numbers and its sentence.
  const served = (await response?.text()) ?? "";
  expect(served).toContain(PLAN_TOTAL);
  expect(served).toContain("West sold 140 units");
  await expect(page.locator("main h1")).toHaveCount(1);
  const start = page.locator(".sw-home .start");
  await expect(start).toHaveAttribute("data-running", "", { timeout: 30_000 });
  // The engine is not part of the page's load: its first byte is asked for after it.
  expect(await engine_requests(page, "before load")).toEqual([]);

  // A number typed into West's units reaches the sentence, the big number and its revenue.
  await page.mouse.click(WEST_UNITS_CELL.x, WEST_UNITS_CELL.y);
  await page.keyboard.type("162");
  await page.keyboard.press("Enter");
  await expect(start.locator(".speaks")).toContainText("West sold 162 units");
  const follow = page.locator("#follow");
  await follow.scrollIntoViewIfNeeded();
  await expect(follow.getByLabel("Units sold in the West")).toHaveValue("162");
  await expect(follow.locator('[data-follow="D3"]')).toHaveText("$7,776");

  await expect(page.locator('meta[property="og:image:width"]')).toHaveAttribute("content", "1200");
  await expect(page.locator('meta[property="og:image:height"]')).toHaveAttribute("content", "630");
  const social_image = await page.locator('meta[property="og:image"]').getAttribute("content");
  if (social_image === null) throw new Error("The landing page has no og:image");
  const social_image_dimensions = await page.evaluate(async (path) => {
    const image = new Image();
    image.src = path;
    await image.decode();
    return { width: image.naturalWidth, height: image.naturalHeight };
  }, new URL(social_image).pathname);
  expect(social_image_dimensions).toEqual({ width: 1200, height: 630 });
  const graph: Array<Record<string, unknown>> = (
    await page
      .locator('script[type="application/ld+json"]')
      .evaluateAll((scripts) => scripts.map((script) => JSON.parse(script.textContent ?? "null")))
  ).flatMap((entry) => entry?.["@graph"] ?? []);
  expect(graph.find((entry) => entry["@type"] === "WebSite")).toBeDefined();
  // The published version follows the packages, not a hand-copied number.
  const { version } = JSON.parse(
    readFileSync(new URL("../../packages/core/package.json", import.meta.url), "utf8"),
  ) as { version: string };
  expect(graph.find((entry) => entry["@type"] === "SoftwareSourceCode")).toMatchObject({
    codeRepository: "https://github.com/chh-ay/sheetwrite",
    license: "https://opensource.org/license/mit",
    version,
  });
});

test("on the narrowest phone the home page's plan shows its revenue total, not ####", async ({
  page,
}) => {
  await page.setViewportSize({ width: NARROW_PHONE_PX, height: NARROW_PHONE_HEIGHT_PX });
  await page.addInitScript(() => {
    const drawn: string[] = [];
    window.__sheetwriteDrawnText = drawn;
    const fill_text = CanvasRenderingContext2D.prototype.fillText;
    CanvasRenderingContext2D.prototype.fillText = function (text, ...position) {
      drawn.push(String(text));
      fill_text.call(this, text, ...position);
    };
  });
  await page.goto("/");
  await expect(page.locator(".sw-home .start")).toHaveAttribute("data-running", "", {
    timeout: 30_000,
  });
  // The total stands just below the first screen, and a grid draws only what shows.
  await page.locator(".sw-home .start .speaks").evaluate((text) => text.scrollIntoView());
  await nextFrames(page);
  const drawn = await page.evaluate(() => window.__sheetwriteDrawnText ?? []);
  expect(drawn).toContain(PLAN_TOTAL);
  expect(drawn.filter((text) => /^#+$/.test(text))).toEqual([]);
});

test("on the home page Ana leaves her sheet to a reader who uses it", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/");
  const sheet = page.locator("#hers");
  const server = page.locator(".way");
  await sheet.evaluate((element) => element.scrollIntoView({ block: "center" }));
  // Her first change shows that she is at work.
  await expect(server).toContainText("Bread", { timeout: 30_000 });
  const box = await sheet.boundingBox();
  if (box === null) throw new Error("Ana's sheet has no box.");
  // Apples in the column "You": the second of four columns, the fourth of eight rows.
  await page.mouse.click(box.x + box.width * (1.5 / 4), box.y + box.height * (3.5 / 8));
  await page.waitForTimeout(ANA_TURN_MS);
  await page.keyboard.type("77");
  await page.keyboard.press("Enter");
  await expect(server).toContainText(/Apples\s*77/);
  const changes = await server.innerText();
  await page.waitForTimeout(ANA_TURN_MS);
  expect(await server.innerText()).toBe(changes);
});

test("the home page's code shows whole lines, and a name's type stays until another name is clicked", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 900 });
  await page.goto("/");
  await waitForHydration(page);
  await page.getByRole("tab", { name: "React", exact: true }).click();
  const code = page.getByRole("tabpanel", { name: "React", exact: true });
  await code.scrollIntoViewIfNeeded();
  // No line starts left of its cell, and none wraps: a long one scrolls.
  const lines = await code.locator("pre").evaluate((pre) => {
    const left = pre.getBoundingClientRect().left;
    const boxes = Array.from(pre.querySelectorAll(".ec-line .code"), (line) => {
      const text = document.createRange();
      text.selectNodeContents(line);
      return { start: text.getBoundingClientRect().left - left, height: line.clientHeight };
    });
    return {
      start: Math.min(...boxes.map((box) => box.start)),
      heights: new Set(boxes.map((box) => box.height)).size,
    };
  });
  expect(lines.start).toBeGreaterThan(0);
  expect(lines.heights).toBe(1);

  const type = code.locator("[data-type-place]");
  await expect(type).toContainText("columns: readonly SimpleColumn<");
  // An option is no variable.
  await expect(type).not.toContainText("let ");
  const height = code.getByText("height", { exact: true }).first();
  await height.hover();
  await expect(type).toContainText("columns:");
  await height.click();
  await expect(type).toContainText("height");
  await expect(type).not.toContainText("columns:");
});

test("a reader who is saving data gets the home page's engine only after using the page", async ({
  page,
}) => {
  await page.addInitScript(() => {
    Object.defineProperty(navigator, "connection", { value: { saveData: true } });
  });
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/", { waitUntil: "networkidle" });
  expect(await engine_requests(page, "any time")).toEqual([]);
  await page.mouse.click(WEST_UNITS_CELL.x, WEST_UNITS_CELL.y);
  await expect(page.locator(".sw-home .start")).toHaveAttribute("data-running", "", {
    timeout: 30_000,
  });
});

/** Longer than Ana's pause between two changes. */
const ANA_TURN_MS = 3_000;
const NARROW_PHONE_PX = 320;
const NARROW_PHONE_HEIGHT_PX = 693;
/** The plan's starting revenue total, as its `$#,##0` cell shows it. */
const PLAN_TOTAL = "$21,808";

/** The centre of cell B9 in a window of 1440 px. */
const WEST_UNITS_CELL = { x: 192, y: 384 } as const;

/** The engine files that the page asked for. */
async function engine_requests(page: Page, when: "before load" | "any time"): Promise<string[]> {
  return page.evaluate((only_before_load) => {
    const [navigation] = performance.getEntriesByType("navigation");
    const loaded =
      navigation instanceof PerformanceNavigationTiming ? navigation.loadEventStart : 0;
    return performance
      .getEntriesByType("resource")
      .filter((entry) => /\.wasm(?:$|\?)/.test(entry.name))
      .filter((entry) => !only_before_load || entry.startTime < loaded)
      .map((entry) => entry.name);
  }, when === "before load");
}

test("every page starts with a skip link, and a phone reaches every part from the tabs and from Contents", async ({
  page,
}) => {
  // One page per layout: landing, hub, showcase, framework page, docs shell.
  for (const path of [
    "/",
    "/showcases/",
    "/showcases/analysis/#dashboards",
    "/react/",
    "/docs/start/first-grid/",
  ]) {
    await page.goto(path);
    await waitForHydration(page);
    await page.keyboard.press("Tab");
    const skip = page.getByRole("link", { name: "Skip to content", exact: true });
    await expect(skip, path).toBeFocused();
    await expect(skip, path).toBeInViewport();
    await page.keyboard.press("Enter");
    await page.keyboard.press("Tab");
    expect(
      await page.evaluate(() => document.activeElement?.closest("#main-content") !== null),
      path,
    ).toBe(true);
  }

  await page.setViewportSize({ width: 390, height: 900 });
  await page.getByRole("link", { name: "Sheetwrite home", exact: true }).click();
  await expect(page).toHaveURL(siteUrl("/"));
  // The title bar is one row with nothing cut, down to the narrowest phone,
  // on the site's pages and on the documentation's.
  const expect_title_bar = async (place: string): Promise<void> => {
    for (const width of [390, 320]) {
      await page.setViewportSize({ width, height: 900 });
      expect(await header_row(page, ".sw-title-bar"), `${place} at ${width}`).toEqual({
        rows: 1,
        cut: [],
        items: [
          "Sheetwrite home",
          "Contents",
          "Search docs",
          expect.stringMatching(/^Use (light|dark) theme$/),
        ],
      });
    }
  };
  await expect_title_bar("home");
  await page
    .getByRole("navigation", { name: "Site", exact: true })
    .getByRole("link", { name: "How to", exact: true })
    .click();
  await expect(page.locator("main h1")).toBeVisible();
  await expect_title_bar("documentation");
  // Contents holds the parts over the part's own pages, the version and the source.
  await page.getByRole("button", { name: "Contents", exact: true }).click();
  const menu = page.getByRole("dialog", { name: "Contents", exact: true });
  const parts = menu.getByRole("navigation", { name: "Parts", exact: true });
  await expect(parts.getByRole("link")).toHaveText([
    "Learn",
    "How to",
    "Reference",
    "How it works",
    "Showcases",
  ]);
  await expect(parts.getByRole("link", { name: "How to", exact: true })).toHaveAttribute(
    "aria-current",
    "page",
  );
  await expect(menu.getByRole("link", { name: /^Release notes v\d/ })).toBeAttached();
  await expect(menu.getByRole("link", { name: /^Source code on GitHub/ })).toBeAttached();
  await parts.getByRole("link", { name: "Showcases", exact: true }).click();
  await expect(page).toHaveURL(siteUrl("/showcases/"));
});

/**
 * A header's visible items by accessible name, how many rows they take and
 * which of them the header's edges cut.
 */
async function header_row(
  page: Page,
  selector: string,
): Promise<{ rows: number; cut: string[]; items: string[] }> {
  return page.locator(selector).evaluate((header) => {
    const edge = header.getBoundingClientRect();
    // A control's label is its first text child; the key hint follows it.
    const name = (item: Element): string =>
      item.getAttribute("aria-label") ?? item.querySelector("span")?.textContent?.trim() ?? "";
    const shown = [...header.querySelectorAll(":scope > a, :scope > * a, :scope button")].filter(
      (item) =>
        item.closest("dialog") === null &&
        !item.classList.contains("sw-skip-link") &&
        item.getClientRects().length > 0,
    );
    const centres = new Set(
      shown.map((item) => {
        const box = item.getBoundingClientRect();
        return Math.round(box.top + box.height / 2);
      }),
    );
    return {
      rows: centres.size,
      cut: shown
        .filter((item) => {
          const box = item.getBoundingClientRect();
          return box.left < edge.left - 0.5 || box.right > edge.right + 0.5;
        })
        .map(name),
      items: shown.map(name),
    };
  });
}

test("a guide has one heading, a canonical URL and its section icon; a feature's page has its glyph by the title", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/docs/start/installation/");
  await expect(page.locator("main h1")).toHaveCount(1);
  await expect(page.locator('link[rel="canonical"]')).toHaveAttribute(
    "href",
    "https://www.sheetwrite.dev/docs/start/installation/",
  );
  const eyebrow = page.locator(".sw-document__eyebrow");
  await expect(eyebrow).toHaveText("Getting started");
  await expect(eyebrow.locator(".sw-icon")).toHaveCount(1);
  expect(await misplaced_icons(page)).toEqual([]);

  // A feature's page: its glyph, drawn, beside the title, and no second mark in the eyebrow.
  await page.goto("/docs/features/analysis/pivot-tables/");
  const title_glyph = page.locator("main h1 > .sw-glyph");
  await expect(title_glyph).toBeVisible();
  expect((await title_glyph.boundingBox())?.width ?? 0).toBeGreaterThan(0);
  await expect(page.locator(".sw-document__eyebrow .sw-icon")).toHaveCount(0);

  // A tab's landing page has no eyebrow, so no icon stands alone above its title.
  await page.goto("/docs/");
  await expect(page.locator(".sw-document__eyebrow")).toHaveCount(0);
  await expect(page.locator(".sw-document__header > svg")).toHaveCount(0);
});

/** The eyebrow, when its icon is off its first line's centre. */
async function misplaced_icons(page: Page): Promise<string[]> {
  const rows = await page.locator(".sw-document__eyebrow").evaluateAll((labels) =>
    // An eyebrow beside a title glyph has no mark.
    labels
      .filter(
        (label) => label.getClientRects().length > 0 && label.querySelector(".sw-icon, .sw-glyph"),
      )
      .map((label) => {
        const icon = label.querySelector(".sw-icon, .sw-glyph")?.getBoundingClientRect();
        const text = [...label.childNodes].filter(
          (node) => !(node instanceof SVGElement) && node.textContent?.trim(),
        );
        const range = document.createRange();
        range.setStartBefore(text[0] ?? label);
        range.setEndAfter(text.at(-1) ?? label);
        const lines = [...range.getClientRects()].filter((rect) => rect.height > 0);
        const first = lines[0];
        return {
          label: label.textContent?.trim() ?? "",
          lines: new Set(lines.map((rect) => Math.round(rect.top))).size,
          offset:
            icon === undefined || first === undefined
              ? Number.NaN
              : icon.top + icon.height / 2 - (first.top + first.height / 2),
        };
      }),
  );
  return rows.filter((row) => !(Math.abs(row.offset) <= BOX_ROUNDING_PX)).map((row) => row.label);
}

// An icon is a `<use>` of a symbol in the sprite file, a second document the
// browser fetches and draws from. An engine that does not, or an address it
// cannot read, leaves every icon an empty box and reports no error.
test("icons draw from the sprite file @portability", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/docs/start/installation/");
  const icons = page.locator(".sw-icon:visible use");
  expect(await icons.count()).toBeGreaterThan(0);
  // A drawn symbol has a box; a reference that resolved to nothing has none.
  await expect
    .poll(() =>
      icons.evaluateAll((uses) =>
        uses
          .filter((use) => (use as SVGUseElement).getBBox().width === 0)
          .map((use) => use.getAttribute("href")),
      ),
    )
    .toEqual([]);
});

test("a code-name title wraps between its words, never inside one", async ({ page }) => {
  for (const [width, route] of [
    [1440, "api/react-styles-dashboard-css/"],
    [390, "api/core-browser/indexed-db-pending-commit-storage-error-code/"],
  ] as const) {
    await page.setViewportSize({ width, height: 900 });
    await page.goto(`/docs/${route}`);
    // Each run of the title's text between break points sits on one line.
    const split_runs = await page
      .locator("main h1 > span")
      .first()
      .evaluate((title) =>
        [...title.childNodes]
          .filter((node) => node.nodeType === Node.TEXT_NODE && node.textContent?.trim())
          .filter((node) => {
            const range = document.createRange();
            range.selectNodeContents(node);
            return (
              new Set([...range.getClientRects()].map((rect) => Math.round(rect.top))).size > 1
            );
          })
          .map((node) => node.textContent),
      );
    expect(split_runs, `${route} at ${width} px`).toEqual([]);
  }
});

test("generated API pages filter their outline and show member signatures", async ({ page }) => {
  await page.setViewportSize({ width: 1568, height: 900 });
  await page.goto("/docs/api/core/");
  await waitForHydration(page);
  // The outline lists only the symbol groups the filter shows.
  const outline = page.getByRole("navigation", { name: "On this page", exact: true });
  const classes = outline.getByRole("link", { name: "Classes", exact: true });
  await expect(classes).toHaveCount(1);
  const filter = page.getByRole("searchbox", { name: "Filter exported symbols" });
  await filter.fill("createGrid");
  await expect(classes).toHaveCount(0);
  const hidden_targets = await outline.locator("a").evaluateAll((links) =>
    links.filter((link) => {
      const target = document.getElementById(link.getAttribute("href")?.slice(1) ?? "");
      return target === null || target.hidden;
    }),
  );
  expect(hidden_targets).toHaveLength(0);
  await filter.fill("");

  await page.locator('a[href="/docs/api/core/grid/"]').first().click();
  await expect(page).toHaveURL(/\/docs\/api\/core\/grid\/$/);
  await expect(page.locator("main h1")).toContainText("Grid");
  await expect(page.locator('link[rel="canonical"]')).toHaveAttribute(
    "href",
    "https://www.sheetwrite.dev/docs/api/core/grid/",
  );
  // Signatures carry no copy control; examples keep theirs after in-site navigation.
  await expect(page.locator(".api-member .copy, .api-declaration .copy")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Copy to clipboard" }).first()).toBeVisible();
  await expect(page.locator(".api-declaration")).not.toHaveAttribute("open");
  await page.locator(".api-declaration summary").click();
  await expect(page.locator(".api-declaration .expressive-code")).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  // Type links in signatures are underlined, not marked by colour alone.
  await page.goto("/docs/api/charts/create-chart-renderer/");
  expect(
    await page
      .locator(".api-row__type a")
      .first()
      .evaluate((element) => getComputedStyle(element).textDecorationLine),
  ).toBe("underline");
  // A fragment targets a hidden search anchor; the following member card is marked and in view.
  await page.goto("/docs/api/core/grid/#applytransaction");
  await waitForHydration(page);
  const member = page.locator("#grid-apply-transaction");
  await expect(member).toHaveAttribute("data-revealed", "");
  await expect(member).toBeInViewport();
});

test("a type's rows open in place, the selected one stands in the formula bar, and a link opens what is around its row @portability", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/docs/api/core/grid-options/");
  await waitForHydration(page);
  const table = page.getByRole("table", { name: "GridOptions" });
  const limits = table.getByRole("button", { name: "transactionResourceLimits", exact: true });
  const inner = page.locator('[id="grid-options-transaction-resource-limits.max-operations"]');
  await expect(inner).toBeHidden();
  await limits.focus();
  await page.keyboard.press("Enter");
  await expect(limits).toHaveAttribute("aria-expanded", "true");
  await expect(inner).toBeVisible();
  const bar = page.locator(".sw-formula-bar > summary");
  await expect(bar).toContainText("transactionResourceLimits?: Partial<TransactionResourceLimits>");
  // The bar goes back to what is being read: a name, without its type.
  await page.keyboard.press("Escape");
  await expect(bar).not.toContainText("Partial<");
  await limits.click();
  await expect(inner).toBeHidden();

  // A link to a row inside another one.
  await page.goto(
    "/docs/api/core/grid-options/#grid-options-transaction-resource-limits.max-operations",
  );
  await expect(inner).toBeInViewport();
  await expect(limits).toHaveAttribute("aria-expanded", "true");
});

test("the formula bar over the document operations finds a row by its name or its sentence", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/docs/api/core/document-op/");
  await waitForHydration(page);
  const table = page.getByRole("table", { name: "DocumentOp" });
  const find = page.getByRole("searchbox", { name: "Find an operation" });
  await expect(table.getByRole("button", { name: '"set"', exact: true })).toBeVisible();
  await find.fill("clear range");
  await expect(table.getByRole("button", { name: '"clearRange"', exact: true })).toBeVisible();
  await expect(table.getByRole("button", { name: '"set"', exact: true })).toBeHidden();
  // A group without a match goes with its heading.
  await expect(table.getByRole("heading", { name: "Sheets", exact: true })).toBeHidden();
  await find.fill("");
  await expect(table.getByRole("heading", { name: "Sheets", exact: true })).toBeVisible();
});

test("on a wide screen a type's table reaches the edge, and a live sheet keeps the page's margin", async ({
  page,
}) => {
  const width = 2377;
  await page.setViewportSize({ width, height: 1000 });
  const edges = (selector: string) =>
    page
      .locator(selector)
      .first()
      .evaluate((element) => {
        const { left, right } = element.getBoundingClientRect();
        return { left: Math.round(left), right: Math.round(right) };
      });
  await page.goto("/docs/api/core/grid-options/");
  // The body's edge, not the window's: a classic scrollbar keeps its room free beside it.
  expect((await edges(".api-type")).right).toBe((await edges("body")).right);
  await page.goto("/docs/start/first-grid/");
  const margin = (await edges("h1")).left - (await edges(".sw-document__title")).left;
  expect((await edges(".sw-toc")).left - (await edges(".sw-live-grid")).right).toBe(margin);
});

/** The first Pagefind query loads the index; a cold load can take a while in CI. */
const SEARCH_TIMEOUT_MS = 15_000;

async function open_search(page: Page, { hydrated = true } = {}) {
  // A concrete page: opening search mid /docs/ redirect re-render is racy.
  await page.goto("/docs/start/installation/");
  if (hydrated) await waitForHydration(page);
  await page
    .getByRole("button", { name: /search/i })
    .first()
    .click();
  const dialog = page.getByRole("dialog", { name: "Search documentation" });
  return { dialog, input: dialog.getByLabel("Search documentation") };
}

test("documentation search over the real index: typed early, ranked, keyboard driven", async ({
  page,
}) => {
  // No wait for hydration: a reader types as soon as the dialog opens.
  const { dialog } = await open_search(page, { hydrated: false });
  await page.keyboard.type("XLOOKUP");
  const field = page.getByRole("combobox", { name: "Search documentation" });
  const results = dialog.getByRole("listbox", { name: "Search results" }).getByRole("option");
  await expect(field).toHaveValue("XLOOKUP");
  // A function's own page ranks above the family table that lists it.
  await expect(results.first()).toHaveAttribute(
    "href",
    "/docs/reference/formula-functions/lookup-reference/xlookup/",
    { timeout: SEARCH_TIMEOUT_MS },
  );

  // A plain word finds its guide among the first three pages, even when Pagefind ranks it low.
  await field.fill("charts");
  await expect
    .poll(async () =>
      [
        ...new Set(
          await results.evaluateAll((options) =>
            options.map((option) => option.getAttribute("href")?.split("#")[0]),
          ),
        ),
      ].slice(0, 3),
    )
    .toContain("/docs/features/analysis/charts/");

  // Code names rank their API page first; words and questions their guide.
  // search-ranking.test.ts owns the ranking rules; these rows prove the real index feeds them.
  for (const [query, href] of [
    ["createGrid", "/docs/api/core/create-grid/"],
    ["autofilter", "/docs/features/data/autofilter/"],
    ["how do I use sheetwrite with react", "/docs/frameworks/react/"],
    ["how do I use sheetwrite with svelte", "/docs/frameworks/svelte/"],
    ["how to use conditional formatting", "/docs/features/formatting/conditional-formats/"],
    ["how do I add a chart", "/docs/features/analysis/charts/"],
  ] as const) {
    await field.fill(query);
    await expect
      .poll(async () => (await results.first().getAttribute("href"))?.split("#")[0], query)
      .toBe(href);
  }

  // Test routes stay out of the index: wait for this query's own result, the kept-parts guide.
  await field.fill("XLSX verification");
  await expect(
    dialog.locator("a[href^='/docs/import-export/kept-parts-and-round-trips/']").first(),
  ).toBeVisible();
  await expect(dialog.locator("a[href^='/test/']")).toHaveCount(0);

  await field.fill("qqzzxx");
  await expect(dialog.getByRole("status")).toHaveText("No results for “qqzzxx”.");
  await expect(results).toHaveCount(0);

  // A symbol resolves to its member anchor; arrows move the choice and Enter opens the chosen one.
  await field.fill("applyTransaction");
  await expect(results.first()).toHaveAttribute("href", "/docs/api/core/grid/#applytransaction");
  await expect(results.first()).toHaveAttribute("aria-selected", "true");
  await page.keyboard.press("ArrowDown");
  await expect(results.nth(1)).toHaveAttribute("aria-selected", "true");
  await expect(results.first()).toHaveAttribute("aria-selected", "false");
  await expect(dialog.locator("[data-action-error]")).toBeHidden();
  const chosen = await results.nth(1).getAttribute("href");
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(siteUrl(chosen ?? ""));
});

test.describe(() => {
  // A missing page or index logs its failed request to the console.
  test.use({ allowErrors: true });

  test("unknown URLs serve the site 404, and search reports a failed or an unbuilt index", async ({
    page,
    request,
  }) => {
    const response = await page.goto("/this-page-does-not-exist/");
    expect(response?.status()).toBe(404);
    await expect(page.getByRole("heading", { name: "Page not found", exact: true })).toBeVisible();
    await expect(page.getByRole("link", { name: "Documentation", exact: true })).toBeVisible();
    expect((await request.get("/docs/proof/")).status()).toBe(404);

    const unbuilt = "Search becomes available after the static index is built.";
    for (const missing_index of [false, true]) {
      await page.unrouteAll();
      await page.route("**/pagefind/**", async (route) => {
        const pathname = new URL(route.request().url()).pathname;
        if (missing_index || pathname.endsWith(".pf_meta")) {
          await route.fulfill({ status: missing_index ? 404 : 503, body: "Unavailable" });
        } else {
          await route.continue();
        }
      });
      const { dialog, input } = await open_search(page);
      await input.fill("applyTransaction");
      const error = dialog.locator("[data-action-error]");
      if (missing_index) {
        await expect(dialog).toContainText(unbuilt);
        await expect(error).toBeHidden();
      } else {
        await expect(error).toHaveText(
          "Search failed; check your connection and change the query to try again.",
          { timeout: SEARCH_TIMEOUT_MS },
        );
        await expect(dialog).not.toContainText(unbuilt);
      }
    }
  });
});
