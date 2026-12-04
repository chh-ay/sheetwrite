import { expect, type Page, test } from "@playwright/test";

import { BOX_ROUNDING_PX, siteUrl, waitForHydration } from "./fixtures.js";

// The family picker on the functions showcase exercises Select.tsx, the
// WAI-ARIA select-only combobox. Its code loads on first use; a press or click
// made before it arrives must act once (islands/client.tsx).
// Base test: each reload aborts lazy imports, which Firefox reports as page errors.

const FUNCTIONS_PAGE = siteUrl("/showcases/functions/");
/** Longer than a replayed event's second toggle would take to close the list. */
const REPLAY_SETTLE_MS = 300;
/** The showcase's families, in the order the list shows them. */
const FIRST_FAMILY = "Engineering";
const SECOND_FAMILY = "Financial";
const LAST_FAMILY = "Links";
/** The family result once every formula of the chosen family has calculated. */
const CALCULATED = /^\d+ functions, all calculated$/;
/** The engine families load on demand; the first family can take a while. */
const FIRST_CALCULATION_MS = 30_000;

function family_select(page: Page) {
  const field = page.getByRole("combobox", { name: "Family" });
  const list = page.getByRole("listbox", { name: "Family", includeHidden: true });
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

test("the family picker opens once on an input made before its code arrives, then chooses @portability", async ({
  page,
}) => {
  await page.goto(FUNCTIONS_PAGE);
  const { field, list, result } = family_select(page);
  for (const activation of ["Enter", " ", "ArrowDown", "click"] as const) {
    // Reload with the stage's code held until the reader has acted.
    const { promise: released, resolve: release } = Promise.withResolvers<void>();
    await page.route(/\/assets\/FunctionsStage-[^/]+\.js$/, async (route) => {
      await released;
      await route.continue();
    });
    await page.reload();
    await waitForHydration(page);
    // In page coordinates: focusing or opening the field may scroll the page.
    const placement = () =>
      field.evaluate((element) => {
        const box = element.getBoundingClientRect();
        return { x: box.x + scrollX, y: box.y + scrollY, width: box.width, height: box.height };
      });
    const before = await placement();

    if (activation === "click") {
      await field.click();
    } else {
      await field.focus();
      await page.keyboard.press(activation);
    }
    release();

    await expect(list, activation).toBeVisible();
    await expect(field).toHaveAttribute("aria-expanded", "true");
    // Once: a replayed event that toggled twice would have closed it again.
    await page.waitForTimeout(REPLAY_SETTLE_MS);
    await expect(list, activation).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(list).toBeHidden();
    await expect(field).toBeFocused();
    await expect(field).toHaveText(FIRST_FAMILY);
    // The server-rendered field and the hydrated one are the same size and place.
    expect(await placement(), activation).toEqual(before);
    await page.unrouteAll();
  }

  // Choosing an option shows that family, and focus stays on the field.
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect(list).toBeHidden();
  await expect(field).toBeFocused();
  await expect(field).toHaveText(SECOND_FAMILY);
  await expect(result).toHaveText(CALCULATED, { timeout: FIRST_CALCULATION_MS });
});

/** Too little room under the field for the open list. */
const ROOM_BELOW_PX = 12;

// Chromium only: the keys are handled in script, alike in every engine.
test("the family picker follows the select-only combobox pattern: state, keys, typeahead, closing, placement", async ({
  page,
}) => {
  await page.goto(FUNCTIONS_PAGE);
  await waitForHydration(page);
  const { field, list, result, option, activeOption: active_option } = family_select(page);
  await expect(field).toMatchAriaSnapshot(`- combobox "Family": ${FIRST_FAMILY}`);
  await expect(field).toHaveAttribute("aria-expanded", "false");
  await expect(field).not.toHaveAttribute("aria-activedescendant");

  // The list opens on the current value; moving is not choosing.
  await field.focus();
  await page.keyboard.press("ArrowDown");
  await expect(list).toMatchAriaSnapshot(`
    - listbox "Family":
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

  // A viewport that ends just under the field: the list opens above it.
  const field_bottom = await field.evaluate((element) => {
    element.scrollIntoView({ block: "start", behavior: "instant" });
    return element.getBoundingClientRect().bottom;
  });
  await page.setViewportSize({ width: 1280, height: Math.ceil(field_bottom) + ROOM_BELOW_PX });
  await field.click();
  await expect(list).toHaveAttribute("data-placement", "above");
  const [field_box, list_box] = await Promise.all([field.boundingBox(), list.boundingBox()]);
  if (field_box === null || list_box === null) throw new Error("The field or its list has no box.");
  expect(list_box.y + list_box.height).toBeLessThanOrEqual(field_box.y);
  expect(list_box.y).toBeGreaterThanOrEqual(0);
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
