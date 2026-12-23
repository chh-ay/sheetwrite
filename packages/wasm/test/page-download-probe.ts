// Starts engines on pages that have asked for the engine early. `page-download.test.ts` runs it in
// a process of its own, where `fetch` is the runtime's, and reads the requests of each case.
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
};

console.log(JSON.stringify(results));
await server.stop(true);
