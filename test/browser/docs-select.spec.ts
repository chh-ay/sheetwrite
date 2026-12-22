import { expect, type Page, test } from "@playwright/test";

import {
  BOX_ROUNDING_PX,
  SHOWCASE_START_TIMEOUT_MS,
  siteUrl,
  waitForHydration,
} from "./fixtures.js";

// The family picker on the functions showcase exercises Select.tsx, the
// WAI-ARIA select-only combobox. The showcase stage hydrates on load; an input
// made before an island's code arrives is island-activation.spec.ts's.

const FUNCTIONS_PAGE = siteUrl("/showcases/formulas/#functions");
/** The showcase's families, in the order the list shows them. */
const FIRST_FAMILY = "Engineering";
const SECOND_FAMILY = "Financial";
const LAST_FAMILY = "Links";
/** The family result once every formula of the chosen family has calculated. */
const CALCULATED = /^\d+ functions, all calculated$/;
/** The engine families load on demand; the first family can take a while. */
const FIRST_CALCULATION_MS = 30_000;

function family_select(page: Page) {
  const field = page.getByRole("combobox", { name: "Category" });
  const list = page.getByRole("listbox", { name: "Category", includeHidden: true });
  return {
    field,
    list,
    result: page.getByTestId("functions-family-result"),
    option: (name: string) => list.getByRole("option", { name, exact: true, includeHidden: true }),
    /** The option aria-activedescendant points at, or null while it points nowhere. */
    activeOption: () =>
      field.evaluate((element) => {
        const id = element.getAttribute("aria-activedescendant");
        return id === null ? null : (document.getElementById(id)?.textContent ?? "missing");
      }),
  };
}

/** Too little room under the field for the open list. */
const ROOM_BELOW_PX = 12;

// Chromium only: the keys are handled in script, alike in every engine.
test("the category picker follows the select-only combobox pattern: state, keys, typeahead, closing, placement", async ({
  page,
}) => {
  await page.goto(FUNCTIONS_PAGE);
  await waitForHydration(page);
  const { field, list, result, option, activeOption: active_option } = family_select(page);
  await expect(field).toMatchAriaSnapshot(`- combobox "Category": ${FIRST_FAMILY}`);
  await expect(field).toHaveAttribute("aria-expanded", "false");
  await expect(field).not.toHaveAttribute("aria-activedescendant");

  // The picker ignores keys until the showcase's engine runs. `focus` and `press` don't wait
  // for that, as `click` does.
  await expect(field).toBeEnabled({ timeout: SHOWCASE_START_TIMEOUT_MS });

  // The list opens on the current value; moving is not choosing.
  await field.focus();
  await page.keyboard.press("ArrowDown");
  await expect(list).toMatchAriaSnapshot(`
    - listbox "Category":
      - option "Engineering" [selected]
      - option "Financial"
      - option "Statistics"
      - option "Information"
      - option "Math & text"
      - option "Lookup"
      - option "Regex"
      - option "Links"
  `);
  await expect.poll(active_option).toBe(FIRST_FAMILY);
  for (const [key, expected] of [
    ["ArrowDown", "Financial"],
    ["ArrowDown", "Statistics"],
    ["ArrowUp", "Financial"],
    ["Home", FIRST_FAMILY],
    ["ArrowUp", FIRST_FAMILY],
    ["End", LAST_FAMILY],
    ["ArrowDown", LAST_FAMILY],
    ["PageUp", FIRST_FAMILY],
    ["PageDown", LAST_FAMILY],
  ] as const) {
    await page.keyboard.press(key);
    await expect.poll(active_option, `${key} moves to ${expected}`).toBe(expected);
  }
  await expect(field).toHaveText(FIRST_FAMILY);

  // Enter and Space choose; Escape closes without choosing.
  await page.keyboard.press("Home");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect(field).toHaveText(SECOND_FAMILY);
  await expect(option(SECOND_FAMILY)).toHaveAttribute("aria-selected", "true");
  await expect(option(FIRST_FAMILY)).toHaveAttribute("aria-selected", "false");
  await page.keyboard.press(" ");
  await expect.poll(active_option).toBe(SECOND_FAMILY);
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press(" ");
  await expect(list).toBeHidden();
  await expect(field).toHaveText("Statistics");
  await page.keyboard.press("Enter");
  await page.keyboard.press("Home");
  await page.keyboard.press("Escape");
  await expect(list).toBeHidden();
  await expect(field).toBeFocused();
  await expect(field).toHaveText("Statistics");
  await expect(field).not.toHaveAttribute("aria-activedescendant");

  // Typing opens on the matching option; a second letter within the window extends the search.
  await page.keyboard.press("e");
  await expect(list).toBeVisible();
  await expect.poll(active_option).toBe(FIRST_FAMILY);
  await page.keyboard.press("Escape");
  await page.keyboard.type("in");
  await expect.poll(active_option).toBe("Information");
  // Tab picks the active option, as the pattern does, and moves focus on.
  await page.keyboard.press("Tab");
  await expect(list).toBeHidden();
  await expect(field).not.toBeFocused();
  await expect(field).toHaveText("Information");
  await expect(result).toHaveText(CALCULATED, { timeout: FIRST_CALCULATION_MS });

  // A press outside closes without choosing.
  await field.evaluate((element) => element.scrollIntoView({ block: "center" }));
  await field.click();
  await expect(list).toHaveAttribute("data-placement", "below");
  await page.getByRole("heading", { level: 1 }).click();
  await expect(list).toBeHidden();
  await expect(field).toHaveText("Information");

  // A viewport that ends just under the field: in a showcase's try bar the list
  // still opens below, over the grid (styles/showcase-layout.css), and the page
  // scrolls to show its active option.
  const field_bottom = await field.evaluate((element) => {
    element.scrollIntoView({ block: "start", behavior: "instant" });
    return element.getBoundingClientRect().bottom;
  });
  const viewport_height = Math.ceil(field_bottom) + ROOM_BELOW_PX;
  await page.setViewportSize({ width: 1280, height: viewport_height });
  await field.click();
  await expect(list).toBeVisible();
  const [field_box, list_box, active_box] = await Promise.all([
    field.boundingBox(),
    list.boundingBox(),
    option("Information").boundingBox(),
  ]);
  if (field_box === null || list_box === null || active_box === null) {
    throw new Error("The field, its list or the active option has no box.");
  }
  expect(list_box.y).toBeGreaterThanOrEqual(field_box.y + field_box.height);
  expect(active_box.y).toBeGreaterThanOrEqual(0);
  expect(active_box.y + active_box.height).toBeLessThanOrEqual(viewport_height + BOX_ROUNDING_PX);
  await page.keyboard.press("Escape");

  // A list too short for every option scrolls the active one into view.
  await page.addStyleTag({ content: ".sw-select__list { max-height: 3rem; }" });
  await page.keyboard.press("Enter");
  const in_view = (name: string) =>
    list.evaluate(
      (element, { optionName: option_name, rounding }) => {
        const target = [...element.querySelectorAll('[role="option"]')].find(
          (candidate) => candidate.textContent === option_name,
        );
        if (target === undefined) return false;
        const outer = element.getBoundingClientRect();
        const inner = target.getBoundingClientRect();
        return inner.top >= outer.top - rounding && inner.bottom <= outer.bottom + rounding;
      },
      { optionName: name, rounding: BOX_ROUNDING_PX },
    );
  await page.keyboard.press("End");
  await expect.poll(() => in_view(LAST_FAMILY)).toBe(true);
  await page.keyboard.press("Home");
  await expect.poll(() => in_view(FIRST_FAMILY)).toBe(true);
});

test("the picker waits for the showcase's engine, so a choice made while it loads is not lost", async ({
  page,
}) => {
  // Hold the engine until the field has been seen waiting for it.
  const { promise: engine_held, resolve: release_engine } = Promise.withResolvers<void>();
  await page.route(/\.wasm$/, async (route) => {
    await engine_held;
    await route.continue();
  });
  await page.goto(FUNCTIONS_PAGE);
  await waitForHydration(page);
  const { field, list, result, option } = family_select(page);
  await expect(field).toBeDisabled();
  await field.click({ force: true });
  await expect(list).toBeHidden();

  release_engine();
  await field.click();
  await option(LAST_FAMILY).click();
  await expect(field).toHaveText(LAST_FAMILY);
  await expect(result).toHaveText(CALCULATED, { timeout: FIRST_CALCULATION_MS });
});

test.describe("on a phone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true });

  // @portability: WebKit chooses an option on tap only through `on:click` (Select.tsx).
  test("tapping opens the list and tapping an option chooses it @portability", async ({ page }) => {
    await page.goto(FUNCTIONS_PAGE);
    await waitForHydration(page);
    const { field, list, result, option } = family_select(page);
    await field.tap();
    await expect(list).toBeVisible();
    await option(LAST_FAMILY).tap();
    await expect(list).toBeHidden();
    await expect(field).toHaveText(LAST_FAMILY);
    await expect(result).toHaveText(CALCULATED, { timeout: FIRST_CALCULATION_MS });
  });
});
