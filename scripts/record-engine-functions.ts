// Writes packages/wasm/recorded-functions.txt: the functions of the engine that everyday work runs,
// which the first engine file holds. It does each job of `engine-jobs.ts` in Chromium, on an engine
// in one file that notes which functions run.
//
//   bun run record:engine
//
// Needs the engine and core built from the same commit (`bun run build:packages`). Run it after a change that makes everyday work use new engine
// code; until then that code is in the second file, which only costs time at the start.
import { cp, mkdir, mkdtemp, readdir, readFile, rm, writeFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

import { chromium, type Page } from "@playwright/test";

import { readableName } from "./engine-family-manifest.js";
import { binaryenTool, ensureBinaryen } from "./engine-family-modules.js";
import { ENGINE_JOBS } from "./engine-jobs.js";
import { namedFunctions } from "./wasm-function-sizes.js";

const PACKAGES = resolve(import.meta.dir, "../packages");
const ENGINE = join(PACKAGES, "wasm");
const WHOLE_ENGINE = join(ENGINE, "pkg-full/sheetwrite_wasm_bg.wasm");
const RECORDED = join(ENGINE, "recorded-functions.txt");
const PROFILE_BYTES = 1_000_000;
/** A profile starts with a hash of the module; one `u32` per function follows, 0 if it never ran. */
const PROFILE_HEADER_BYTES = 8;

/** Stands in for the loader of the engine's files: this engine has every function in one. */
const WHOLE_ENGINE_LOADER = `
export { FAMILY_BITS, FAMILY_NAMES, FAMILY_URLS } from "./pkg/sheetwrite_families.js";
export const familyNames = () => [];
export function createFamilyLoader() {
  return {
    attach(instance) { (globalThis.recordingEngines ??= []).push(instance); },
    load: async () => 0,
    loadPending: async () => 0,
    isResident: () => true,
    hasFailed: () => false,
    preloadSync() {},
    onResident: () => () => {},
    onFailure: () => () => {},
    onAwaiting: () => () => {},
  };
}
`;
const PAGE = `<!doctype html><html lang="en"><head><meta charset="utf-8"><title>job</title>
<link rel="stylesheet" href="/core/dist/styles.css">
<script type="importmap">{"imports":{"@sheetwrite/core":"/core/dist/index.js","@sheetwrite/wasm":"/wasm/loader-browser.mjs","fflate":"/fflate.js"}}</script>
</head><body><div id="grid" style="width:1200px;height:700px"></div></body></html>`;

/** Puts the package of an engine that notes which functions run into `folder`. */
async function write_recording_engine(folder: string): Promise<void> {
  await mkdir(join(folder, "pkg"), { recursive: true });
  for (const file of await readdir(ENGINE)) {
    if (file.endsWith(".mjs")) await cp(join(ENGINE, file), join(folder, file));
  }
  await cp(join(ENGINE, "pkg"), join(folder, "pkg"), { recursive: true });
  await writeFile(join(folder, "families.mjs"), WHOLE_ENGINE_LOADER);

  await ensureBinaryen();
  const instrumented = Bun.spawnSync([
    binaryenTool("wasm-split"),
    "--instrument",
    WHOLE_ENGINE,
    "-o",
    join(folder, "pkg/sheetwrite_wasm_bg.wasm"),
    "--all-features",
    // Browsers refuse the encodings that these two would use.
    "--disable-compact-imports",
    "--disable-custom-descriptors",
  ]);
  if (instrumented.exitCode !== 0) throw new Error(instrumented.stderr.toString());
}

/** Serves the page, the built packages, and the recording engine in `folder` as `/wasm/`. */
function serve(folder: string) {
  const fflate = createRequire(join(PACKAGES, "core/package.json")).resolve("fflate");
  return Bun.serve({
    port: 0,
    async fetch(request) {
      const { pathname } = new URL(request.url);
      if (pathname === "/") {
        return new Response(PAGE, { headers: { "content-type": "text/html" } });
      }

      const path =
        pathname === "/fflate.js"
          ? join(fflate, "../../esm/browser.js")
          : pathname.startsWith("/wasm/")
            ? join(folder, pathname.slice("/wasm/".length))
            : join(PACKAGES, pathname);
      const file = Bun.file(path);
      return (await file.exists()) ? new Response(file) : new Response(null, { status: 404 });
    },
  });
}

/** For each function of the engine, in order, whether an engine of the page ran it. */
async function read_profiles(page: Page): Promise<number[][]> {
  return await page.evaluate(
    ({ room, header }) => {
      const instances: WebAssembly.Instance[] = Reflect.get(globalThis, "recordingEngines") ?? [];
      return instances.map(({ exports }) => {
        const { __wbindgen_malloc: allocate, __write_profile: write, memory } = exports;
        if (
          typeof allocate !== "function" ||
          typeof write !== "function" ||
          !(memory instanceof WebAssembly.Memory)
        ) {
          throw new Error("this engine doesn't record");
        }
        const at = allocate(room, Uint32Array.BYTES_PER_ELEMENT) >>> 0;
        const size: number = write(at, room);
        return [...new Uint32Array(memory.buffer.slice(at + header, at + size))];
      });
    },
    { room: PROFILE_BYTES, header: PROFILE_HEADER_BYTES },
  );
}

const folder = await mkdtemp(join(tmpdir(), "sheetwrite-recording-"));
const browser = await chromium.launch();
try {
  await write_recording_engine(folder);
  const { functions } = namedFunctions(await readFile(WHOLE_ENGINE));
  const server = serve(folder);

  const recorded = new Set<string>();
  for (const [name, run] of Object.entries(ENGINE_JOBS)) {
    const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
    const page = await context.newPage();
    const errors: string[] = [];
    page.on("pageerror", (error) => errors.push(error.message));
    await page.goto(server.url.href);
    try {
      await run(page);
    } catch (error) {
      throw new Error(
        `The job "${name}" failed. Are the engine and core built from the same commit? Build both: bun run build:packages`,
        { cause: error },
      );
    }

    const profiles = await read_profiles(page);
    const ran = functions.filter((_, index) => profiles.some((profile) => profile[index]));
    if (errors.length > 0 || ran.length === 0) {
      throw new Error(`The job "${name}" ran ${ran.length} functions. ${errors.join("\n")}`);
    }
    for (const entry of ran) recorded.add(readableName(entry.name));
    process.stdout.write(`${name}: ${ran.length} functions\n`);
    await context.close();
  }
  await server.stop(true);

  await writeFile(RECORDED, `${[...recorded].sort().join("\n")}\n`);
  process.stdout.write(`${recorded.size} functions in ${RECORDED}\nBuild the engine again.\n`);
} finally {
  await browser.close();
  await rm(folder, { recursive: true, force: true });
}
