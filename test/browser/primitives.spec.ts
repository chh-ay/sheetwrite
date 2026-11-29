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
      if (!(control instanceof HTMLInputElement)) throw new Error(`no input ${name}`);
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
// by design: a check, radio and switch are sized by the text alone, a tooltip
// has its own density, a radio and a switch are always round and a chip is
// always a pill; a swatch shows its own colour and a resting row has no fill.
test.describe("CSS primitives @portability", () => {
  const cases: readonly {
    input: string;
    value: string;
    aspect: keyof Look;
    unaffected: readonly Primitive[];
  }[] = [
    { input: "font", value: "17", aspect: "size", unaffected: [] },
    {
      input: "py",
      value: "0.9",
      aspect: "size",
      unaffected: [
        "sheetwrite-check",
        "sheetwrite-radio",
        "sheetwrite-switch",
        "sheetwrite-tooltip",
      ],
    },
    {
      input: "policy",
      value: "1",
      aspect: "radius",
      unaffected: ["sheetwrite-radio", "sheetwrite-switch", "sheetwrite-chip"],
    },
    {
      input: "surface",
      value: "#ffeedd",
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
