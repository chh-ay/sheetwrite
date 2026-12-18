import { existsSync, mkdirSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { defineConfig } from "@playwright/test";

const requested_site_port = Number(process.env.SHEETWRITE_TEST_PORT ?? 4173);
if (
  !Number.isSafeInteger(requested_site_port) ||
  requested_site_port < 1 ||
  requested_site_port > 65_535
) {
  throw new Error(`Invalid SHEETWRITE_TEST_PORT: ${process.env.SHEETWRITE_TEST_PORT ?? ""}`);
}
const SITE_PORT = requested_site_port;

const REPOSITORY_ROOT = fileURLToPath(new URL("../../", import.meta.url));
const FIXTURE_BUILD_COMMAND = "bun run --filter @sheetwrite/docs build:test";
/**
 * The `@fixture` tests visit the /test/ pages, which only a test build
 * (`build:test`) prerenders. Against a plain build they would time out, so a
 * local run leaves them out and says how to build them. CI always runs them.
 */
const leave_out_fixtures =
  !process.env.CI &&
  !existsSync(resolve(REPOSITORY_ROOT, process.env.DOCS_OUTPUT_DIR ?? "docs/dist/client", "test"));
// Each worker loads this config again; only the runner says it.
if (leave_out_fixtures && process.env.TEST_WORKER_INDEX === undefined) {
  console.warn(
    `The docs build has no /test/ fixture pages, so this run leaves out the @fixture tests. Build them with \`${FIXTURE_BUILD_COMMAND}\`.`,
  );
}
/** Leaves the @fixture tests out of a project when the build has no fixture pages. */
const without_missing_fixtures = (patterns: readonly RegExp[]): RegExp[] =>
  leave_out_fixtures ? [...patterns, /@fixture/] : [...patterns];

export function siteUrl(path = "/"): string {
  return `http://localhost:${SITE_PORT}${path.startsWith("/") ? path : `/${path}`}`;
}

/**
 * On macOS 27, Firefox started from a terminal cannot read the real Firefox's
 * data folder, which the system protects, so Playwright's Firefox exits with
 * "Could not find profile folder" (microsoft/playwright#42768). A home folder
 * of its own sidesteps the lookup. Playwright 1.66's Firefox 162 still needs
 * it on macOS 27.2.
 */
function firefox_launch_options(): { env?: NodeJS.ProcessEnv } {
  if (process.platform !== "darwin") return {};
  const home = fileURLToPath(new URL("../../test-results/firefox-home", import.meta.url));
  mkdirSync(home, { recursive: true });
  return { env: { ...process.env, CFFIXED_USER_HOME: home } };
}

export default defineConfig({
  testDir: import.meta.dirname,
  testMatch: "**/*.spec.ts",
  outputDir: fileURLToPath(new URL("../../test-results/playwright", import.meta.url)),
  fullyParallel: false,
  workers: 1,
  use: {
    baseURL: siteUrl(),
    headless: true,
    // The chrome's entry and exit motion off, so a closed menu or dialog is
    // gone at once and no spec waits on a fade.
    reducedMotion: "reduce",
  },
  projects: [
    {
      name: "chromium",
      grepInvert: without_missing_fixtures([/@dpr2-render/]),
      use: { browserName: "chromium" },
    },
    {
      name: "firefox",
      grep: /@portability/,
      grepInvert: without_missing_fixtures([]),
      use: { browserName: "firefox", launchOptions: firefox_launch_options() },
    },
    {
      name: "webkit",
      grep: /@portability/,
      grepInvert: without_missing_fixtures([]),
      use: { browserName: "webkit" },
    },
    // These projects exercise Playwright browser engines at a real DPR 2.
    // Their names deliberately make no OS-browser claim: native macOS Safari
    // hardware verification remains an external release check.
    {
      name: "chromium-engine-dpr2",
      grep: /@dpr2-render/,
      grepInvert: without_missing_fixtures([]),
      metadata: {
        automationEngine: "Playwright Chromium",
        hostPlatform: `${process.platform}-${process.arch}`,
        nativeMacOSSafariHardwareVerification: "external",
      },
      use: {
        browserName: "chromium",
        deviceScaleFactor: 2,
        viewport: { width: 1_568, height: 900 },
      },
    },
    {
      name: "webkit-engine-dpr2",
      grep: /@dpr2-render/,
      grepInvert: without_missing_fixtures([]),
      metadata: {
        automationEngine: "Playwright WebKit (not macOS Safari)",
        hostPlatform: `${process.platform}-${process.arch}`,
        nativeMacOSSafariHardwareVerification: "external",
      },
      use: {
        browserName: "webkit",
        deviceScaleFactor: 2,
        viewport: { width: 1_568, height: 900 },
      },
    },
  ],
  webServer: {
    command: `PORT=${SITE_PORT} bun scripts/serve-docs.ts`,
    cwd: REPOSITORY_ROOT,
    url: siteUrl(),
    timeout: 120_000,
    // Each run owns a fresh server. Parallel worktrees must provide distinct
    // SHEETWRITE_TEST_PORT values so one branch can never validate another's dist.
    reuseExistingServer: false,
  },
});
