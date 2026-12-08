import { fileURLToPath } from "node:url";

import type { Page } from "@playwright/test";

import { expect, nextFrames, test } from "./fixtures.js";

const ROOT = fileURLToPath(new URL("../../", import.meta.url));
/** The page and core's stylesheet, served from the repository: a mask image needs http, not file://. */
const ORIGIN = "http://primitives.test";
const PAGE = `${ORIGIN}/test/browser/primitives/index.html`;
/** Wide enough that no table cell wraps its controls onto a second line. */
const VIEWPORT = { width: 1_400, height: 900 };
/**
 * The share of pixels a screenshot may differ by: antialiasing at glyph and
 * curve edges, never a changed size, colour or state.
 */
const MAX_DIFF_PIXEL_RATIO = 0.002;

/**
 * Forces each `[data-force]` element's pseudo-classes (hover, active, focus,
 * focus-visible) through the DevTools protocol, so the page shows every
 * interaction state at once without a pointer.
 */
async function force_states(page: Page): Promise<void> {
  const session = await page.context().newCDPSession(page);
  await session.send("DOM.enable");
  await session.send("CSS.enable");
  const { root } = await session.send("DOM.getDocument", { depth: -1 });
  const { nodeIds: node_ids } = await session.send("DOM.querySelectorAll", {
    nodeId: root.nodeId,
    selector: "[data-force]",
  });
  for (const node_id of node_ids) {
    const { attributes } = await session.send("DOM.getAttributes", { nodeId: node_id });
    const forced = attributes[attributes.indexOf("data-force") + 1];
    if (forced === undefined) throw new Error("a [data-force] element lost its attribute");
    await session.send("CSS.forcePseudoState", {
      nodeId: node_id,
      forcedPseudoClasses: forced.split(" "),
    });
  }
}

// The baselines are rendered on Linux, as CI renders them: text and
// antialiasing differ on other systems. The page's text is a webfont, so
// they hold on any Linux machine.
test.describe("primitives look", () => {
  test.skip(process.platform !== "linux", "screenshot baselines are rendered on Linux");

  for (const theme of ["light", "dark"] as const) {
    for (const pointer of ["fine", "coarse"] as const) {
      test(`${theme}, ${pointer} pointer`, async ({ browser, browserName: browser_name }) => {
        test.skip(browser_name !== "chromium", "states are forced through the DevTools protocol");
        const context = await browser.newContext({
          viewport: VIEWPORT,
          colorScheme: theme,
          hasTouch: pointer === "coarse",
          isMobile: pointer === "coarse",
        });
        const page = await context.newPage();
        await page.route(`${ORIGIN}/**`, (route) =>
          route.fulfill({ path: `${ROOT}${new URL(route.request().url()).pathname.slice(1)}` }),
        );
        await page.goto(PAGE);
        await page.selectOption('#inputs [name="theme"]', theme);
        await page.evaluate(() => document.fonts.load('13px "Primitives Sans"'));
        await force_states(page);
        await nextFrames(page);

        await expect(page.locator("main table")).toHaveScreenshot(
          `primitives-${theme}-${pointer}.png`,
          { animations: "disabled", caret: "hide", maxDiffPixelRatio: MAX_DIFF_PIXEL_RATIO },
        );
        await context.close();
      });
    }
  }
});
