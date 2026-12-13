// Captures every built page at each width and theme in one engine.
// Usage: node pages.mjs <engine> <shard> <shards> <pages.txt>
import { readFileSync } from "node:fs";

import {
  CAPTURE_WIDTHS,
  THEMES,
  WIDTHS,
  image_path,
  is_touch,
  launch,
  next_frames,
  open_context,
  record,
  run_checks,
  watch_errors,
} from "./common.mjs";

const [engine, shard_text, shards_text, list_file] = process.argv.slice(2);
const shard = Number(shard_text);
const shards = Number(shards_text);
const pages = readFileSync(list_file, "utf8")
  .split("\n")
  .filter(Boolean)
  .filter((_, index) => index % shards === shard);

/** Full-page captures stop here; a longer page is checked whole but shown to this depth. */
const MAX_CAPTURE_HEIGHT_PX = 8_000;
const JPEG_QUALITY = 55;
const NAVIGATION_TIMEOUT_MS = 45_000;
const READY_TIMEOUT_MS = 20_000;
const SETTLE_MS = 250;

function surface_of(path) {
  if (path.startsWith("/showcases/")) return "showcases";
  if (path.startsWith("/docs/api/")) return "api";
  if (path.startsWith("/docs/")) return "docs";
  return "site";
}

function state_of(path) {
  return path.replace(/^\/|\/$/g, "").replace(/\//g, "_") || "home";
}

/** Waits for hydration and, on a page with a grid, for its first paint. */
async function settle(page) {
  await page
    .waitForSelector('html[data-hydrated="true"]', { timeout: READY_TIMEOUT_MS })
    .catch((error) => {
      throw new Error(`not hydrated: ${error.message.split("\n")[0]}`);
    });
  const height = await page.evaluate(() => document.documentElement.scrollHeight);
  const step = page.viewportSize()?.height ?? 800;
  for (let y = 0; y < Math.min(height, MAX_CAPTURE_HEIGHT_PX); y += step) {
    await page.evaluate((top) => scrollTo(0, top), y);
    await page.waitForTimeout(60);
  }
  await page.evaluate(() => scrollTo(0, 0));
  if (await page.locator(".sheetwrite").count())
    await page
      .locator(".sheetwrite canvas")
      .first()
      .waitFor({ state: "visible", timeout: READY_TIMEOUT_MS });
  await page.waitForLoadState("networkidle", { timeout: READY_TIMEOUT_MS }).catch((error) => {
    // A page that keeps a socket or a poll open never idles; its capture still counts.
    record("pages-notes", { note: "no network idle", error: error.message.split("\n")[0] });
  });
  await page.waitForTimeout(SETTLE_MS);
  await next_frames(page);
}

/** A checks-only pass (`SWEEP_CHECKS_ONLY=1`) re-runs the layout checks without captures, under its own log. */
const CHECKS_ONLY = process.env.SWEEP_CHECKS_ONLY === "1";
const PHASE = CHECKS_ONLY ? "checks" : "pages";
const widths =
  process.env.SWEEP_WIDTHS?.split(",") ?? (CHECKS_ONLY ? Object.keys(WIDTHS) : CAPTURE_WIDTHS);
const themes = process.env.SWEEP_THEMES?.split(",") ?? THEMES;

const browser = await launch(engine);
for (const width of widths) {
  for (const theme of themes) {
    const context = await open_context(browser, width, theme);
    const page = await context.newPage();
    page.setDefaultTimeout(NAVIGATION_TIMEOUT_MS);
    const errors = watch_errors(page);
    for (const path of pages) {
      const surface = surface_of(path);
      const state = state_of(path);
      const entry = { phase: PHASE, surface, state, path, theme, width: Number(width), engine };
      try {
        await page.goto(path, { waitUntil: "load" });
        await settle(page);
        entry.theme_applied = await page.evaluate(() => document.documentElement.dataset.theme);
        entry.findings = await run_checks(page, { touch: is_touch(width), theme });
        if (CHECKS_ONLY) {
          entry.status = "ok";
          entry.errors = errors.take();
          record(PHASE, entry);
          continue;
        }
        const image = image_path("pages", surface, state, theme, width, engine, "jpg");
        const full_height = await page.evaluate(() => document.documentElement.scrollHeight);
        const viewport = page.viewportSize();
        await page.screenshot({
          path: image,
          type: "jpeg",
          quality: JPEG_QUALITY,
          scale: "css",
          clip: {
            x: 0,
            y: 0,
            width: viewport.width,
            height: Math.min(full_height, MAX_CAPTURE_HEIGHT_PX),
          },
          fullPage: true,
        });
        entry.image = image;
        entry.status = "ok";
      } catch (error) {
        entry.status = "failed";
        entry.error = error.message.split("\n")[0];
      }
      entry.errors = errors.take();
      record("pages", entry);
    }
    await context.close();
  }
}
await browser.close();
