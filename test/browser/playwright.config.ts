import { mkdirSync } from "node:fs";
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
      grepInvert: /@dpr2-render/,
      use: { browserName: "chromium" },
    },
    {
      name: "firefox",
      grep: /@portability/,
      use: { browserName: "firefox", launchOptions: firefox_launch_options() },
    },
    {
      name: "webkit",
      grep: /@portability/,
      use: { browserName: "webkit" },
    },
    // These projects exercise Playwright browser engines at a real DPR 2.
    // Their names deliberately make no OS-browser claim: native macOS Safari
    // hardware verification remains an external release check.
    {
      name: "chromium-engine-dpr2",
      grep: /@dpr2-render/,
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
    cwd: fileURLToPath(new URL("../../", import.meta.url)),
    url: siteUrl(),
    timeout: 120_000,
    // Each run owns a fresh server. Parallel worktrees must provide distinct
    // SHEETWRITE_TEST_PORT values so one branch can never validate another's dist.
    reuseExistingServer: false,
  },
});
