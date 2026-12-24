// Starts engines on pages that have asked for the engine early. `page-download.test.ts` runs it in
// a process of its own, where `fetch` is the runtime's, and reads the requests of each case.
import { copyFile, mkdir, mkdtemp, realpath, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

import { createEngine } from "../loader-browser.mjs";

const ENGINE = Bun.file(new URL("../pkg/sheetwrite_wasm_bg.wasm", import.meta.url));
const WASM = { headers: { "content-type": "application/wasm" } };
const PAGE = { headers: { "content-type": "text/html" } };
const CUT_OFF = new Uint8Array([0, 0x61, 0x73, 0x6d, 1, 0, 0]);

/** What the first request of a path gets; every other one gets the engine. */
const first_answers: Record<string, () => Response> = {
  "/missing": () => new Response("missing", { status: 404 }),
  "/app-page": () => new Response("<!doctype html>", PAGE),
  "/cut-off": () => new Response(CUT_OFF, WASM),
  "/latest": () => Response.redirect("/engine"),
};
/** Never answers, so an engine that waits for it never starts. */
const SILENT = "/engine-1";
let asked: string[] = [];
const server = Bun.serve({
  port: 0,
  fetch(request) {
    const { pathname } = new URL(request.url);
    const is_first = !asked.includes(pathname);
    asked.push(pathname);
    if (pathname === SILENT) return new Promise<Response>(() => {});

    return (is_first && first_answers[pathname]?.()) || new Response(ENGINE, WASM);
  },
});
const address = (path: string) => new URL(path, server.url).href;

/** Does what the page's script does. */
function start_early(engine_address: string): void {
  const response = fetch(engine_address).catch(() => {});
  globalThis.sheetwriteEngineDownload = { address: new URL(engine_address), response };
}

/** The requests of `engines` engines from `path`, after the page asked for `early_path`. */
async function requests_of(path: string, { early_path = path, engines = 1 } = {}) {
  asked = [];
  start_early(address(early_path));
  for (let started = 0; started < engines; started++) {
    const engine = await createEngine(address(path));
    engine.retire();
  }

  return asked;
}

/** The requests of an engine that starts after the page's own request has failed. */
async function requests_after_offline() {
  asked = [];
  const response = fetch("http://localhost:1/engine").catch(() => {});
  globalThis.sheetwriteEngineDownload = { address: new URL(address("/engine")), response };
  const engine = await createEngine(address("/engine"));
  engine.retire();
  return asked;
}

/**
 * The requests of an app whose bundler, such as Bun or esbuild, leaves the engine's address as it
 * is, so the app puts the engine's two files beside its bundle.
 */
async function requests_of_bundle() {
  // The bundle knows itself by its real path; macOS reaches its temp folder through a link.
  const folder = await realpath(await mkdtemp(join(tmpdir(), "page-download-")));
  const native_fetch = globalThis.fetch;
  try {
    const loader = new URL("../loader-browser.mjs", import.meta.url).pathname;
    await Bun.build({ entrypoints: [loader], outdir: folder, target: "browser" });
    const engine_file = join(folder, "sheetwrite_wasm_bg.wasm");
    await copyFile(new URL("../pkg/sheetwrite_wasm_bg.wasm", import.meta.url), engine_file);
    const rest = "families/rest.wasm";
    await mkdir(join(folder, "families"));
    await copyFile(new URL(`../pkg/${rest}`, import.meta.url), join(folder, rest));

    const requests: string[] = [];
    globalThis.fetch = Object.assign((input: string | URL | Request) => {
      requests.push(String(input).split("/").at(-1) ?? "");
      return native_fetch(input);
    }, native_fetch);

    start_early(pathToFileURL(engine_file).href);
    const bundle = await import(join(folder, "loader-browser.js"));
    const engine = await bundle.createEngine();
    engine.retire();
    return requests;
  } finally {
    globalThis.fetch = native_fetch;
    await rm(folder, { recursive: true, force: true });
  }
}

const results = {
  good: await requests_of("/engine"),
  secondEngine: await requests_of("/engine", { engines: 2 }),
  missing: await requests_of("/missing"),
  appPage: await requests_of("/app-page"),
  cutOff: await requests_of("/cut-off"),
  // Both requests are under way at once, so they can arrive in either order.
  otherVersion: (await requests_of("/engine-2", { early_path: SILENT })).toSorted(),
  redirected: await requests_of("/latest"),
  offline: await requests_after_offline(),
  bundle: await requests_of_bundle(),
};

console.log(JSON.stringify(results));
await server.stop(true);
