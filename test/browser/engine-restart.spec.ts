import { fileURLToPath } from "node:url";

import type { Page } from "@playwright/test";

import type { Grid } from "../../packages/core/src/types.js";
import { expect, test } from "./fixtures.js";

// The engine stops while somebody types in the whole spreadsheet: toolbar,
// formula bar, name box and grid. Real keys go on arriving before the restart.

const ROOT = fileURLToPath(new URL("../../", import.meta.url));
/** The page and the built packages, served from the repository through an import map. */
const ORIGIN = "http://engine-restart.test";
const PAGE = `${ORIGIN}/test/browser/engine-restart/index.html`;

declare global {
  interface Window {
    shellGrid?: Grid;
    /** The next call into the engine runs into a real trap. */
    trapsNext?: boolean;
    /** Lets the restart read the kept cells. */
    letRestart?: () => void;
  }
}

/** Runs in the page before its scripts. */
function prepare_stop(): void {
  const trap_module = [0, 97, 115, 109, 1, 0, 0, 0, 1, 4, 1, 96, 0, 0, 3, 2, 1, 0];
  const trap_body = [7, 5, 1, 1, 116, 0, 0, 10, 5, 1, 3, 0, 0, 11];
  const module = new WebAssembly.Module(new Uint8Array([...trap_module, ...trap_body]));
  const trap = new WebAssembly.Instance(module).exports.t as () => void;

  const with_trap = (instance: WebAssembly.Instance): WebAssembly.Instance => {
    let has_stopped = false;
    const calls = Object.entries(instance.exports).map(([name, value]) => {
      if (!name.startsWith("cellstore_") || typeof value !== "function") return [name, value];
      const call = (...given: unknown[]): unknown => {
        // After a real trap the cell store stays borrowed.
        if (has_stopped) throw new Error("recursive use of an object detected");
        has_stopped = window.trapsNext === true;
        if (has_stopped) trap();
        return Reflect.apply(value, undefined, given);
      };
      return [name, call];
    });
    const exports = Object.fromEntries(calls);
    return new Proxy(instance, {
      get: (target, key) => (key === "exports" ? exports : Reflect.get(target, key)),
    });
  };
  const streaming = WebAssembly.instantiateStreaming.bind(WebAssembly);
  WebAssembly.instantiateStreaming = async (...given: Parameters<typeof streaming>) => {
    const made = await streaming(...given);
    return { module: made.module, instance: with_trap(made.instance) };
  };

  const { promise, resolve } = Promise.withResolvers<void>();
  window.letRestart = resolve;
  const Unpack = window.DecompressionStream;
  window.DecompressionStream = class {
    readonly readable;
    readonly writable;
    constructor(format: CompressionFormat) {
      const waiting = new TransformStream<BufferSource, BufferSource>({
        transform: async (chunk, out) => {
          await promise;
          out.enqueue(chunk);
        },
      });
      const unpack = new Unpack(format);
      void waiting.readable.pipeTo(unpack.writable);
      this.readable = unpack.readable;
      this.writable = waiting.writable;
    }
  };
}

async function open(page: Page): Promise<void> {
  await page.route(`${ORIGIN}/**`, (route) =>
    route.fulfill({ path: `${ROOT}${new URL(route.request().url()).pathname.slice(1)}` }),
  );
  await page.addInitScript(prepare_stop);
  await page.goto(PAGE);
  await expect(page.getByRole("combobox", { name: "Cell reference" })).toBeVisible();
  // The grid keeps its document after the first change.
  await page.evaluate(() =>
    window.shellGrid!.applyTransaction({
      patches: [
        {
          op: "set",
          addr: { sheet: "s", row: 0, col: 0 },
          value: { kind: "literal", value: "before" },
        },
      ],
    }),
  );
  await expect
    .poll(() =>
      page.evaluate(() => {
        const store = window.shellGrid!.store as { isKept?: boolean; isKeptOutdated?: boolean };
        return store.isKept === true && store.isKeptOutdated === false;
      }),
    )
    .toBe(true);
}

async function go_to(page: Page, reference: string): Promise<void> {
  const name_box = page.getByRole("combobox", { name: "Cell reference" });
  await name_box.fill(reference);
  await name_box.press("Enter");
}

/** The engine stops, as by a timer, and the grid knows it. */
async function stop_engine(page: Page): Promise<void> {
  await page.evaluate(async () => {
    const grid = window.shellGrid!;
    const failed = new Promise<void>((resolve) => grid.on("engine-failed", () => resolve()));
    window.trapsNext = true;
    try {
      grid.store.getCell({ sheet: "s", row: 0, col: 0 });
    } catch {
      // The stop itself; what counts is what comes after it.
    }
    await failed;
  });
}

const text_at = (page: Page, row: number) =>
  page.evaluate((at) => {
    const addr = { sheet: "s", row: at, col: 0 };
    return window.shellGrid!.store.getCell(addr).resolved;
  }, row);

for (const surface of ["cell", "formula bar"]) {
  test(`typing in the ${surface} goes on when the engine stops @portability`, async ({ page }) => {
    const errors: string[] = [];
    page.on("pageerror", (error) => errors.push(error.stack ?? error.message));
    await open(page);
    await go_to(page, "A5");
    if (surface === "formula bar") await page.getByRole("textbox", { name: "Formula bar" }).click();

    await page.keyboard.type("=SU");
    await stop_engine(page);
    await page.keyboard.type("M(1,2");
    await page.keyboard.press("Enter");
    await page.evaluate(() => window.letRestart!());
    await expect(page.getByText("The spreadsheet had to restart.").first()).toBeVisible();

    await page.keyboard.type(",3)");
    await page.keyboard.press("Enter");
    expect(await text_at(page, 4)).toBe(6);
    expect(await text_at(page, 0)).toBe("before");
    expect(errors).toEqual([]);
  });
}
