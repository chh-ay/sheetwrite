import { fileURLToPath } from "node:url";

import type { Page } from "@playwright/test";

import { expect, test } from "./fixtures.js";

const ROOT = fileURLToPath(new URL("../../", import.meta.url));
/** The page and core's stylesheet, served from the repository: a mask image needs http, not file://. */
const ORIGIN = "http://primitives.test";
const PAGE = `${ORIGIN}/test/browser/primitives/index.html`;

/** The first instance of each primitive on the page. */
const PRIMITIVES = [
  "sheetwrite-button",
  "sheetwrite-icon-button",
  "sheetwrite-input",
  "sheetwrite-textarea",
  "sheetwrite-select",
  "sheetwrite-field",
  "sheetwrite-check",
  "sheetwrite-radio",
  "sheetwrite-switch",
  "sheetwrite-segmented",
  "sheetwrite-chip",
  "sheetwrite-kbd",
  "sheetwrite-swatch",
  "sheetwrite-menu",
  "sheetwrite-row",
  "sheetwrite-popover",
  "sheetwrite-tooltip",
  "sheetwrite-card",
] as const;

type Primitive = (typeof PRIMITIVES)[number];

interface Look {
  readonly size: string;
  readonly radius: string;
  readonly background: string;
}

function looks(page: Page): Promise<Record<string, Look>> {
  return page.evaluate((classes) => {
    const result: Record<string, Look> = {};
    for (const name of classes) {
      const element = document.querySelector(`.${name}`);
      if (element === null) throw new Error(`the primitives page has no .${name}`);
      const box = element.getBoundingClientRect();
      const style = getComputedStyle(element);
      result[name] = {
        size: `${box.width.toFixed(2)}x${box.height.toFixed(2)}`,
        radius: style.borderTopLeftRadius,
        background: style.backgroundColor,
      };
    }
    return result;
  }, PRIMITIVES);
}

/** Sets one of the page's input controls, as a user's edit does (a range input cannot be filled). */
async function set_input(page: Page, name: string, value: string): Promise<void> {
  await page.evaluate(
    ({ name, value }) => {
      const control = document.querySelector(`#inputs [name="${name}"]`);
      if (!(control instanceof HTMLInputElement || control instanceof HTMLSelectElement))
        throw new Error(`no input ${name}`);
      control.value = value;
      control.dispatchEvent(new Event("input", { bubbles: true }));
    },
    { name, value },
  );
}

/** The primitives whose `aspect` differs between two looks. */
function changed(
  before: Record<string, Look>,
  after: Record<string, Look>,
  aspect: keyof Look,
): Primitive[] {
  return PRIMITIVES.filter((name) => before[name]?.[aspect] !== after[name]?.[aspect]);
}

// Each foundation input reaches every primitive it shapes. The exceptions are
// by design: a radio and a switch are always round and a chip is always a
// pill; a swatch shows its own colour and a resting row has no fill.
test.describe("CSS primitives @portability", () => {
  const cases: readonly {
    input: string;
    value: string;
    aspect: keyof Look;
    unaffected: readonly Primitive[];
  }[] = [
    { input: "font", value: "17", aspect: "size", unaffected: [] },
    { input: "unit", value: "6", aspect: "size", unaffected: [] },
    {
      input: "radius",
      value: "2",
      aspect: "radius",
      unaffected: ["sheetwrite-radio", "sheetwrite-switch", "sheetwrite-chip"],
    },
    {
      input: "surface",
      value: "#ffeedd",
      aspect: "background",
      unaffected: ["sheetwrite-swatch", "sheetwrite-row"],
    },
    {
      input: "theme",
      value: "dark",
      aspect: "background",
      unaffected: ["sheetwrite-swatch", "sheetwrite-row"],
    },
  ];

  for (const { input, value, aspect, unaffected } of cases) {
    test(`${input} reaches every primitive`, async ({ page }) => {
      await page.route(`${ORIGIN}/**`, (route) =>
        route.fulfill({ path: `${ROOT}${new URL(route.request().url()).pathname.slice(1)}` }),
      );
      await page.goto(PAGE);
      const before = await looks(page);
      await set_input(page, input, value);
      const after = await looks(page);

      expect(changed(before, after, aspect)).toEqual(
        PRIMITIVES.filter((name) => !unaffected.includes(name)),
      );
    });
  }
});

/** Each `[data-force]` element's name and the colours it paints with. */
function state_paints(page: Page): Promise<string[]> {
  return page.evaluate(async () => {
    const elements = [...document.querySelectorAll("[data-force]")];
    await Promise.all(
      elements.flatMap((element) => element.getAnimations().map((a) => a.finished)),
    );
    return elements.map((element) => {
      const style = getComputedStyle(element);
      const name =
        element.getAttribute("aria-label") ||
        element.textContent?.trim() ||
        element.getAttribute("value");
      return `${name}: ${style.backgroundColor} ${style.borderTopColor} ${style.color} ${style.outlineStyle} ${style.outlineColor} ${style.boxShadow}`;
    });
  });
}

// In each theme a hovered, pressed or focused primitive paints differently
// from its resting self. Each `[data-force]` element's pseudo-classes are
// forced through the DevTools protocol, so no pointer is needed.
test.describe("CSS primitive states", () => {
  for (const theme of ["light", "dark"] as const) {
    test(`${theme}: hover, pressed and focus each change what a primitive paints`, async ({
      page,
    }) => {
      await page.route(`${ORIGIN}/**`, (route) =>
        route.fulfill({ path: `${ROOT}${new URL(route.request().url()).pathname.slice(1)}` }),
      );
      await page.goto(PAGE);
      await set_input(page, "theme", theme);
      const resting = await state_paints(page);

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
        const forced = attributes[attributes.indexOf("data-force") + 1] ?? "";
        await session.send("CSS.forcePseudoState", {
          nodeId: node_id,
          forcedPseudoClasses: forced.split(" "),
        });
      }
      const forced = await state_paints(page);

      expect(forced.filter((paint, index) => paint === resting[index])).toEqual([]);
    });
  }
});
