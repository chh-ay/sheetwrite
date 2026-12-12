// Ad hoc probe: opens a page at one combination, runs a module's default
// export against it and saves a screenshot.
// Usage: node probe.mjs <engine> <width> <theme> <path> <ready button> <steps.mjs> <out.png>
import { pathToFileURL } from "node:url";

import { is_touch, launch, open_context, watch_errors } from "./common.mjs";

const [engine, width, theme, path, ready, steps_file, out] = process.argv.slice(2);
const browser = await launch(engine);
const context = await open_context(browser, width, theme);
const page = await context.newPage();
page.setDefaultTimeout(10_000);
const errors = watch_errors(page);
await page.goto(path);
await page.getByRole("button", { name: ready }).first().waitFor({ timeout: 40_000 });
if (await page.locator(".sheetwrite").count())
  await page.locator(".sheetwrite canvas").first().waitFor();
const { default: steps } = await import(pathToFileURL(steps_file).href);
const result = await steps(page, { touch: is_touch(width) });
await page.waitForTimeout(400);
// A step module may return `{ clip }` (a page box) to shoot only that part.
await page.screenshot(result?.clip ? { path: out, clip: result.clip } : { path: out });
process.stdout.write(JSON.stringify({ result, errors: errors.take() }, null, 1) + "\n");
await browser.close();
