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
/**
 * A page takes a few seconds. One without a result by then gets a second try
 * in a new browser, then it is recorded as failed. `page.evaluate` has no
 * time limit of its own, so a page that stops would hold the sweep forever.
 */
const PAGE_LIMIT_MS = 60_000;
const MAX_TRIES = 2;
/** How long a stuck page gets to answer a script, to tell a busy page from one that waits. */
const ANSWER_LIMIT_MS = 2_000;

class PageLimitError extends Error {}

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
async function settle(page, progress) {
  progress.step = "waiting for hydration";
  await page
    .waitForSelector('html[data-hydrated="true"]', { timeout: READY_TIMEOUT_MS })
    .catch((error) => {
      throw new Error(`not hydrated: ${error.message.split("\n")[0]}`);
    });
  progress.step = "scrolling";
  const height = await page.evaluate(() => document.documentElement.scrollHeight);
  const step = page.viewportSize()?.height ?? 800;
  for (let y = 0; y < Math.min(height, MAX_CAPTURE_HEIGHT_PX); y += step) {
    await page.evaluate((top) => scrollTo(0, top), y);
    await page.waitForTimeout(60);
  }
  await page.evaluate(() => scrollTo(0, 0));
  progress.step = "waiting for the grid and the network";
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
  progress.step = "waiting for two animation frames";
  await next_frames(page);
}

/** A checks-only pass (`SWEEP_CHECKS_ONLY=1`) re-runs the layout checks without captures, under its own log. */
const CHECKS_ONLY = process.env.SWEEP_CHECKS_ONLY === "1";
const PHASE = CHECKS_ONLY ? "checks" : "pages";
const widths =
  process.env.SWEEP_WIDTHS?.split(",") ?? (CHECKS_ONLY ? Object.keys(WIDTHS) : CAPTURE_WIDTHS);
const themes = process.env.SWEEP_THEMES?.split(",") ?? THEMES;

let browser = await launch(engine);

async function open_page(width, theme) {
  const context = await open_context(browser, width, theme);
  const page = await context.newPage();
  page.setDefaultTimeout(NAVIGATION_TIMEOUT_MS);

  return { context, page, errors: watch_errors(page) };
}

/** Loads the entry's page, checks it and, unless the pass is checks-only, captures it. */
async function visit(page, entry, width, progress) {
  await page.goto(entry.path, { waitUntil: "load" });
  await settle(page, progress);
  progress.step = "running the checks";
  entry.theme_applied = await page.evaluate(() => document.documentElement.dataset.theme);
  entry.findings = await run_checks(page, { touch: is_touch(width), theme: entry.theme });
  if (CHECKS_ONLY) return;

  progress.step = "taking the capture";
  const image = image_path("pages", entry.surface, entry.state, entry.theme, width, engine, "jpg");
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
}

/** Settles as `work` does, or fails after `PAGE_LIMIT_MS` with the page, theme, width and step. */
async function within_limit(work, { path, theme, width }, progress) {
  let timer;
  const limit = new Promise((_, reject) => {
    timer = setTimeout(() => {
      const seconds = PAGE_LIMIT_MS / 1_000;
      reject(
        new PageLimitError(
          `${path} in ${engine}, ${theme}, ${width} px wide: no result within ${seconds} s, stuck ${progress.step}`,
        ),
      );
    }, PAGE_LIMIT_MS);
  });

  try {
    await Promise.race([work, limit]);
  } finally {
    clearTimeout(timer);
  }
}

/** Whether the page still runs a script: a busy one doesn't, one that waits for something does. */
function answers(page) {
  const answer = page.evaluate(() => true).catch(() => false);
  const late = new Promise((resolve) => setTimeout(resolve, ANSWER_LIMIT_MS, false));

  return Promise.race([answer, late]);
}

function report_stuck(message) {
  process.stderr.write(`${message}\n`);
  if (process.env.GITHUB_ACTIONS === "true")
    process.stdout.write(`::warning title=UI Sweep page stuck::${message}\n`);
}

for (const width of widths) {
  for (const theme of themes) {
    let open = await open_page(width, theme);

    for (const path of pages) {
      const entry = {
        phase: PHASE,
        surface: surface_of(path),
        state: state_of(path),
        path,
        theme,
        width: Number(width),
        engine,
      };

      for (let tries = 1; tries <= MAX_TRIES; tries++) {
        const progress = { step: "loading" };

        try {
          await within_limit(visit(open.page, entry, width, progress), entry, progress);
          entry.status = "ok";
          delete entry.error;
          break;
        } catch (error) {
          entry.status = "failed";
          entry.error = error.message.split("\n")[0];
          if (!(error instanceof PageLimitError)) break;

          entry.error += (await answers(open.page))
            ? "; its scripts still run"
            : "; its scripts no longer run";
          report_stuck(tries < MAX_TRIES ? `${entry.error}. Trying once more.` : entry.error);

          // A stuck page may not answer the close either. The whole browser
          // goes: one that stopped drawing gives a new page no frames.
          browser.close().catch(() => {});
          browser = await launch(engine);
          open = await open_page(width, theme);
        }
      }

      entry.errors = open.errors.take();
      record(PHASE, entry);
    }

    await open.context.close();
  }
}

await browser.close();
