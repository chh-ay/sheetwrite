// Starts engines on pages that have asked for the engine early. `page-download.test.ts` runs it in
// a process of its own, where `fetch` is the runtime's, and reads the requests of each case.
import { copyFile, mkdtemp, realpath, rm } from "node:fs/promises";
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
};
let asked: string[] = [];
const server = Bun.serve({
  port: 0,
  fetch(request) {
    const { pathname } = new URL(request.url);
    const is_first = !asked.includes(pathname);
    asked.push(pathname);

    return (is_first && first_answers[pathname]?.()) || new Response(ENGINE, WASM);
  },
});
const address = (path: string) => new URL(path, server.url).href;

/** The requests of `engines` engines from `path`, after the page did `early`. */
async function requests_of(path: string, early: () => Promise<Response | void>, engines = 1) {
  asked = [];
  globalThis.sheetwriteEngineDownload = early();
  for (let started = 0; started < engines; started++) {
    const engine = await createEngine(address(path));
    engine.retire();
  }

  return asked;
}

/**
 * The requests of an app whose bundler, such as Bun or esbuild, leaves the engine's address as it
 * is, so the app puts the engine beside its bundle.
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

    const requests: string[] = [];
    globalThis.fetch = Object.assign((input: string | URL | Request) => {
      requests.push(String(input).split("/").at(-1) ?? "");
      return native_fetch(input);
    }, native_fetch);

    globalThis.sheetwriteEngineDownload = fetch(pathToFileURL(engine_file).href);
    const bundle = await import(join(folder, "loader-browser.js"));
    const engine = await bundle.createEngine();
    engine.retire();
    return requests;
  } finally {
    globalThis.fetch = native_fetch;
    await rm(folder, { recursive: true, force: true });
  }
}

const download = (path: string) => () => fetch(address(path));
const results = {
  good: await requests_of("/engine", download("/engine")),
  secondEngine: await requests_of("/engine", download("/engine"), 2),
  missing: await requests_of("/missing", download("/missing")),
  appPage: await requests_of("/app-page", download("/app-page")),
  cutOff: await requests_of("/cut-off", download("/cut-off")),
  otherVersion: await requests_of("/engine-2", download("/engine-1")),
  offline: await requests_of("/engine", () => Promise.reject(new TypeError("Failed to fetch"))),
  offlineCaught: await requests_of("/engine", () => Promise.resolve()),
  bundle: await requests_of_bundle(),
};

console.log(JSON.stringify(results));
await server.stop(true);
