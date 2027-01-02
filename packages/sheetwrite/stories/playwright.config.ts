import { defineConfig, devices } from "@playwright/test";

const PORT = Number(process.env.SHEETWRITE_STORIES_PORT ?? 4290);
const viewport = { width: 1940, height: 1960 };

export default defineConfig({
  testDir: ".",
  outputDir: "../../../test-results/stories",
  use: { baseURL: `http://localhost:${PORT}`, viewport },
  projects: [
    { name: "chromium", use: { ...devices["Desktop Chrome"], viewport } },
    { name: "firefox", use: { ...devices["Desktop Firefox"], viewport } },
    { name: "webkit", use: { ...devices["Desktop Safari"], viewport } },
  ],
  webServer: {
    command: "bun serve.ts",
    url: `http://localhost:${PORT}/`,
    // One that is there already may serve another checkout's code.
    reuseExistingServer: false,
  },
});
