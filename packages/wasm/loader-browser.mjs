import { createFamilyLoader, FAMILY_URLS } from "./families.mjs";
import { createLoader, engineModulesOf } from "./loader-state.mjs";
import { takePageDownload } from "./page-download.mjs";
import init from "./pkg/sheetwrite_wasm.js";
import {
  adoptPublishedModule,
  createInstance,
  engineUrl,
  setFamilyHooks,
} from "./pkg/sheetwrite_wasm_factory.js";

export * from "./pkg/sheetwrite_wasm.js";
export * from "./cell-blocks.mjs";
export * from "./formula-batches.mjs";
export { FAMILY_BITS, FAMILY_NAMES } from "./families.mjs";

const WASM_MIME = "application/wasm";

/**
 * The family modules a host compiled and handed over with the engine; they replace fetching.
 * @type {Readonly<Record<string, WebAssembly.Module>> | undefined}
 */
let handed_over;

/**
 * Fetches and compiles one family. It compiles while the bytes arrive when the server sends
 * them as `application/wasm`, which streaming compilation requires, and after they arrive
 * otherwise. A second try goes past the browser's cache, which may hold a file of another build;
 * a file that the host handed over is used again.
 * @param {string} name @param {boolean} isRetry
 */
async function compile_family(name, isRetry) {
  const compiled = handed_over?.[name];
  if (compiled !== undefined) return compiled;
  const response = await fetch(FAMILY_URLS[name](), isRetry ? { cache: "reload" } : undefined);
  const type = response.headers.get("Content-Type");
  // Many servers answer a missing file with the app's own page and status 200.
  if (!response.ok || type?.startsWith("text/html")) {
    throw new Error(
      `Sheetwrite: the ${name} engine family failed to load: ${response.url} answered with status ${response.status} and ${type ?? "no content type"}. Serve every file of @sheetwrite/wasm/families with your app.`,
    );
  }

  if (type?.startsWith(WASM_MIME)) {
    return WebAssembly.compileStreaming(response);
  }
  return WebAssembly.compile(await response.arrayBuffer());
}

export const families = createFamilyLoader({ compile: compile_family });
setFamilyHooks(families.attach, families.noteAsked);

/**
 * The primary's source for wasm-bindgen's `init`; a compiled engine also hands its families to
 * the family loader, which then fetches none.
 * @param {Parameters<typeof createEngine>[0]} source
 */
function primary_source(source) {
  const modules = engineModulesOf(source);
  if (modules === undefined) return source;
  handed_over = modules.families;
  return modules.engine;
}

/**
 * Runs wasm-bindgen's `initialize` with the download the page has started, or with a fetch of
 * its own.
 * @param {(input?: { module_or_path: unknown }) => Promise<unknown>} initialize
 * @param {Parameters<typeof createEngine>[0]} source
 */
async function initialize_from(initialize, source) {
  const response = await takePageDownload(source ?? engineUrl());
  if (response !== undefined) {
    try {
      await initialize({ module_or_path: response });
      return;
    } catch {
      // It broke off, for example. The fetch below tries again and reports what is wrong.
    }
  }

  await initialize(source === undefined ? undefined : { module_or_path: primary_source(source) });
}

const loader = createLoader((source) => initialize_from(init, source));

export const { load, isLoaded } = loader;

/** Like `createEngine` with the compiled primary of a running engine, but at once. */
export function createEngineFromModule(module) {
  const engine = createInstance();
  engine.initSync({ module });
  return engine;
}

/** Create an independently collectible engine, optionally reusing compiled code. */
export async function createEngine(source) {
  const engine = createInstance();
  await initialize_from(engine.init, source);
  await loader.adopt(source, () => adoptPublishedModule(engine.getModule()));
  return engine;
}
