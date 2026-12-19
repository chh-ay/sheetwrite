import { expect, test } from "./fixtures.js";

// Diagnostic only: records why the spreadsheet showcase is not ready in time.

const HOOKS = () => {
  const start = performance.now();
  const events: string[] = [];
  const note = (text: string) => events.push(`${Math.round(performance.now() - start)} ${text}`);
  (window as unknown as { __diag: string[] }).__diag = events;
  const wasm = WebAssembly as unknown as Record<string, (...args: unknown[]) => Promise<unknown>>;
  for (const name of ["instantiate", "instantiateStreaming", "compile", "compileStreaming"]) {
    const original = wasm[name];
    if (typeof original !== "function") continue;
    wasm[name] = function (...args: unknown[]) {
      note(`wasm.${name} start`);
      const result = original.apply(WebAssembly, args);
      result.then(
        () => note(`wasm.${name} done`),
        (error: unknown) => note(`wasm.${name} failed ${String(error).slice(0, 160)}`),
      );
      return result;
    };
  }
  const original_fetch = window.fetch;
  (window as unknown as { fetch: unknown }).fetch = function (...args: Parameters<typeof fetch>) {
    const url = String(args[0] instanceof Request ? args[0].url : args[0]).slice(-48);
    note(`fetch start ${url}`);
    const result = original_fetch.apply(window, args);
    result.then(
      (response) => note(`fetch ${response.status} ${url}`),
      (error: unknown) => note(`fetch failed ${url} ${String(error).slice(0, 120)}`),
    );
    return result;
  };
  window.addEventListener("unhandledrejection", (event) =>
    note(`unhandledrejection ${String(event.reason).slice(0, 200)}`),
  );
  window.addEventListener("error", (event) => note(`error ${String(event.message).slice(0, 200)}`));
  document.addEventListener("readystatechange", () => note(`readyState ${document.readyState}`));
  let frames = 0;
  const count_frame = () => {
    frames += 1;
    if (frames <= 3 || frames % 30 === 0) note(`frame ${frames}`);
    if (frames < 600) requestAnimationFrame(count_frame);
  };
  requestAnimationFrame(count_frame);
  void document.fonts.ready.then(() => note("fonts ready"));
  document.addEventListener("visibilitychange", () =>
    note(`visibility ${document.visibilityState}`),
  );
  note(`visibility ${document.visibilityState}`);
  // A timer every 50 ms: a gap in it is a busy main thread, frames missing
  // while it ticks are the browser holding rendering back.
  let last_tick = performance.now();
  let ticks = 0;
  const beat = window.setInterval(() => {
    const now = performance.now();
    ticks += 1;
    if (now - last_tick > 250) note(`timer gap ${Math.round(now - last_tick)}`);
    last_tick = now;
    if (ticks % 20 === 0) note(`tick ${ticks}`);
    if (ticks > 400) window.clearInterval(beat);
  }, 50);
  try {
    new PerformanceObserver((list) => {
      for (const entry of list.getEntries())
        note(
          `${entry.entryType} ${entry.name} ${Math.round(entry.startTime)}+${Math.round(entry.duration)}`,
        );
    }).observe({ entryTypes: ["longtask", "paint"] });
  } catch (error) {
    note(`no observer ${String(error).slice(0, 80)}`);
  }
  const observer = new MutationObserver(() => {
    if (document.querySelector(".sheetwrite canvas") && !events.some((e) => e.endsWith("canvas")))
      note("canvas");
  });
  observer.observe(document, { childList: true, subtree: true });
};

test("showcase readiness diagnostic @portability", async ({ page }) => {
  test.setTimeout(90_000);
  const outside: string[] = [];
  const start = Date.now();
  page.on("console", (message) => {
    if (message.type() === "error" || message.type() === "warning")
      outside.push(
        `${Date.now() - start} console.${message.type()} ${message.text().slice(0, 200)}`,
      );
  });
  page.on("pageerror", (error) =>
    outside.push(`${Date.now() - start} pageerror ${error.message.slice(0, 200)}`),
  );
  page.on("requestfailed", (request) =>
    outside.push(
      `${Date.now() - start} requestfailed ${request.url().slice(-60)} ${request.failure()?.errorText}`,
    ),
  );
  page.on("crash", () => outside.push(`${Date.now() - start} crash`));
  await page.addInitScript(HOOKS);
  await page.setViewportSize({ width: 1_440, height: 900 });
  await page.goto("/showcases/spreadsheet/");
  const narrow = page.getByRole("button", { name: "Narrow" });
  const in_time = await narrow
    .waitFor({ state: "visible" })
    .then(() => expect(narrow).toBeEnabled({ timeout: 5_000 }))
    .then(
      () => true,
      () => false,
    );
  const marks = await page.evaluate(() => (window as unknown as { __diag: string[] }).__diag);
  console.log(
    `SUMMARY ${in_time} ${marks.filter((mark) => / frame [23]$| timer gap | longtask |readyState complete/u.test(mark)).join(" | ")}`,
  );
  if (in_time) return;
  const late = await expect(narrow)
    .toBeEnabled({ timeout: 40_000 })
    .then(
      () => Date.now() - start,
      () => -1,
    );
  const state = await page.evaluate(() => ({
    diag: (window as unknown as { __diag: string[] }).__diag,
    published: "__sheetwriteSpreadsheetGrid" in window,
    canvas: document.querySelectorAll(".sheetwrite canvas").length,
    readyState: document.readyState,
    stage: document.querySelector("main")?.textContent?.replace(/\s+/gu, " ").slice(0, 1500),
    pending: performance
      .getEntriesByType("resource")
      .filter((entry) => (entry as PerformanceResourceTiming).responseEnd === 0)
      .map((entry) => entry.name.slice(-60)),
    slow: performance
      .getEntriesByType("resource")
      .filter((entry) => entry.duration > 1500)
      .map(
        (entry) =>
          `${entry.name.slice(-48)} ${Math.round(entry.startTime)}+${Math.round(entry.duration)}`,
      ),
  }));
  console.log(
    `DIAG late=${late}\n${JSON.stringify(state, null, 1)}\nOUTSIDE\n${outside.join("\n")}\nEND`,
  );
  throw new Error(`Not ready in 5 s; ready after ${late} ms`);
});

test("formatting readiness diagnostic at 390 @portability", async ({ page }) => {
  test.setTimeout(90_000);
  const outside: string[] = [];
  const start = Date.now();
  page.on("console", (message) => {
    if (message.type() === "error" || message.type() === "warning")
      outside.push(
        `${Date.now() - start} console.${message.type()} ${message.text().slice(0, 200)}`,
      );
  });
  page.on("pageerror", (error) =>
    outside.push(`${Date.now() - start} pageerror ${error.message.slice(0, 200)}`),
  );
  await page.addInitScript(HOOKS);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/showcases/formatting/");
  const published = await page
    .waitForFunction(
      () => {
        if ("__sheetwriteFormattingGrid" in window) return true;
        window.scrollBy(0, window.innerHeight / 2);
        return false;
      },
      null,
      { timeout: 40_000, polling: 250 },
    )
    .then(
      () => Date.now() - start,
      () => -1,
    );
  if (published >= 0 && published < 10_000) return;
  const state = await page.evaluate(() => {
    const host = document.querySelector(".sw-showcase__grid");
    const box = host?.getBoundingClientRect();
    return {
      diag: (window as unknown as { __diag: string[] }).__diag,
      scrollY,
      innerHeight,
      scrollHeight: document.documentElement.scrollHeight,
      host: box ? { top: Math.round(box.top), height: Math.round(box.height) } : null,
      canvas: document.querySelectorAll(".sheetwrite canvas").length,
      main: document.querySelector("main")?.textContent?.replace(/\s+/gu, " ").slice(0, 1200),
    };
  });
  console.log(
    `DIAG formatting published=${published}\n${JSON.stringify(state, null, 1)}\nOUTSIDE\n${outside.join("\n")}\nEND`,
  );
  throw new Error(`Formatting not published in 10 s; at ${published} ms`);
});
