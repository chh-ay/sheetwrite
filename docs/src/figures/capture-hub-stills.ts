/**
 * Captures the pictures the showcase hub's preview shows for the framework
 * workbenches (showcases/hub-stills.ts): each workbench page of a local docs
 * build, as it opens, with its demo alone and edge to edge in a window the
 * size of the preview's frame, as the preview frames a showcase's embedded
 * form. Writes docs/public/figures/hub/<owner>-<theme>.avif, in the light
 * and the dark theme.
 *
 *   bun run build && (cd docs && bun run build)     the packages and the site
 *   bun src/figures/capture-hub-stills.ts           (from docs/)
 *
 * Needs Playwright's Chromium and `avifenc` (libavif) on the PATH. The site
 * is served from docs/dist/client by scripts/serve-docs.ts on a free port.
 */
import { execFileSync, spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, statSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { type Browser, chromium } from "@playwright/test";

import type { SiteTheme } from "../lib/design-tokens.ts";
import {
  HUB_STILL_SCALE,
  HUB_STILL_SIZE,
  HUB_STILLS,
  hubStillUrl,
} from "../showcases/hub-stills.ts";

const ROOT = join(import.meta.dir, "../../..");
const PUBLIC = join(ROOT, "docs/public");
const THEMES: readonly SiteTheme[] = ["light", "dark"];
/** AVIF quality (0–100) and full-resolution chroma: UI text stays sharp. */
const AVIF_ARGS = ["-q", "60", "-y", "444", "-s", "4"];
/** The clock the pages read, so times a workbench shows do not change between runs. */
const CAPTURE_TIME = new Date("2026-11-04T15:00:00Z");
/** How long a workbench may take to draw its grid. */
const READY_TIMEOUT_MS = 60_000;
/** Time for the grid's first frames and the fonts to settle after it draws. */
const SETTLE_MS = 1_500;
/** How long the docs server may take to answer. */
const SERVER_TIMEOUT_MS = 15_000;
const SERVER_POLL_MS = 100;

/**
 * The workbench's demo alone, edge to edge: what a showcase's `?embed` form
 * does (showcase-layout.css), for pages that have none.
 */
const DEMO_ALONE_CSS = `
  :root { scrollbar-width: none; }
  .sw-header, .sw-showcase-page > :not(.sw-showcase-page__stage) { display: none !important; }
  .sw-showcase-page { width: auto !important; max-width: none !important; margin: 0 !important; padding: 0 !important; }
  .sw-showcase-page__stage { margin: 0 !important; border: 0 !important; border-radius: 0 !important; box-shadow: none !important; }
`;

async function free_port(): Promise<number> {
  const probe = createServer();
  const listening = Promise.withResolvers<void>();
  probe.listen(0, "127.0.0.1", listening.resolve);
  await listening.promise;
  const address = probe.address();
  probe.close();
  if (address === null || typeof address !== "object") throw new Error("No free port");
  return address.port;
}

async function wait_for_server(origin: string): Promise<void> {
  const deadline = Date.now() + SERVER_TIMEOUT_MS;
  while (Date.now() < deadline) {
    const answered = await fetch(`${origin}/showcases/`).then(
      (response) => response.ok,
      (error: unknown) => {
        if (error instanceof TypeError) return false;
        throw error;
      },
    );
    if (answered) return;
    await Bun.sleep(SERVER_POLL_MS);
  }
  throw new Error(
    `The docs build at ${origin} did not answer; build it first (docs: bun run build)`,
  );
}

async function capture(
  browser: Browser,
  origin: string,
  owner: string,
  theme: SiteTheme,
  scratch: string,
) {
  const page = await browser.newPage({
    viewport: HUB_STILL_SIZE,
    deviceScaleFactor: HUB_STILL_SCALE,
    colorScheme: theme,
    locale: "en-US",
    timezoneId: "UTC",
  });
  try {
    await page.clock.setFixedTime(CAPTURE_TIME);
    await page.addInitScript((saved) => localStorage.setItem("sheetwrite-theme", saved), theme);
    // The demo-alone styles are in the page's HTML, so its first layout is the one captured.
    const address = `${origin}/${owner}/`;
    await page.route(address, async (route) => {
      const response = await route.fetch();
      const html = (await response.text()).replace(
        "</head>",
        `<style>${DEMO_ALONE_CSS}</style></head>`,
      );
      await route.fulfill({ response, body: html });
    });
    // A page that throws fails the capture at once, with its error.
    const failed = Promise.withResolvers<never>();
    page.once("pageerror", failed.reject);
    await page.goto(address);
    await Promise.race([
      page
        .locator(".sw-showcase-page__stage canvas")
        .first()
        .waitFor({ state: "visible", timeout: READY_TIMEOUT_MS }),
      failed.promise,
    ]);
    await page.evaluate(() => document.fonts.ready);
    await page.waitForTimeout(SETTLE_MS);
    const png = join(scratch, `${owner}-${theme}.png`);
    await page.screenshot({ path: png, animations: "disabled", caret: "hide" });
    const avif = join(PUBLIC, hubStillUrl(owner, theme));
    execFileSync("avifenc", [...AVIF_ARGS, png, avif], { stdio: "ignore" });
    return { file: avif.slice(ROOT.length + 1), bytes: statSync(avif).size };
  } finally {
    await page.close();
  }
}

const port = await free_port();
const origin = `http://127.0.0.1:${port}`;
const server = spawn("bun", ["scripts/serve-docs.ts"], {
  cwd: ROOT,
  env: { ...process.env, PORT: String(port) },
  stdio: "ignore",
});
const scratch = mkdtempSync(join(tmpdir(), "sheetwrite-hub-stills-"));
const browser = await chromium.launch();
try {
  await wait_for_server(origin);
  mkdirSync(join(PUBLIC, "figures/hub"), { recursive: true });
  let total = 0;
  for (const owner of Object.keys(HUB_STILLS))
    for (const theme of THEMES) {
      const written = await capture(browser, origin, owner, theme, scratch);
      total += written.bytes;
      process.stdout.write(`${written.file}  ${written.bytes} B\n`);
    }
  process.stdout.write(`total  ${total} B\n`);
} finally {
  await browser.close();
  server.kill();
  rmSync(scratch, { recursive: true, force: true });
}
