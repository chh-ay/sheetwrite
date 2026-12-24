import { FAMILY_NAMES } from "@sheetwrite/wasm";

import { expect, test } from "./fixtures.js";

/**
 * Each family module the engine fetches, by its file name: `stats.wasm` as
 * published, or `stats-<hash>.wasm` once a bundler emits it as an asset.
 */
const FAMILY_PATH = new RegExp(`/(${FAMILY_NAMES.join("|")})(?:-[\\w-]+)?\\.wasm$`);

test("a real Grid loads the stats family on demand and evaluates the distribution @fixture", async ({
  page,
}) => {
  const wasm_paths: string[] = [];
  page.on("request", (request) => {
    const path = new URL(request.url()).pathname;
    if (path.endsWith(".wasm")) wasm_paths.push(path);
  });
  await page.goto("/test/formulas-engine/");
  await expect(page.locator("#formula-engine-status")).toHaveAttribute("data-status", "ready");
  // Abramowitz and Stegun, Handbook of Mathematical Functions, Table 26.1:
  // the standard normal cumulative probability P(1.0) is 0.841344746068543.
  const value = await page.locator("#formula-engine-value").textContent();
  expect(Number(value)).toBeCloseTo(0.841344746068543, 12);
  // The engine's two files and the one family the formula needs, nothing else.
  const families = wasm_paths.flatMap((path) => FAMILY_PATH.exec(path)?.[1] ?? []);
  expect(families.toSorted()).toEqual(["rest", "stats"]);
  expect(wasm_paths.filter((path) => FAMILY_PATH.exec(path) === null)).toHaveLength(1);
  await expect(page.locator('[aria-label="Distribution grid"] canvas')).toBeVisible();
});
