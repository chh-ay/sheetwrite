import { createFamilyLoader, FAMILY_URLS } from "./families.mjs";
import { createLoader, engineModulesOf } from "./loader-state.mjs";
import { takePageDownload } from "./page-download.mjs";
import {
  adoptPublishedModule,
  createInstance,
  engineUrl,
  setFamilyHook,
  singleton,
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

/** The answer for the engine's second file, asked for early and read once. @type {Promise<Response | undefined> | undefined} */
let rest_answer;

/**
 * Fetches and compiles one family. It compiles while the bytes arrive when the server sends
 * them as `application/wasm`, which streaming compilation requires, and after they arrive
 * otherwise. @param {string} name
 */
async function compile_family(name) {
  const compiled = handed_over?.[name];
  if (compiled !== undefined) return compiled;
  const url = FAMILY_URLS[name]();
  try {
    return await fetch_family(name, url);
  } catch (error) {
    throw file_error(url, error);
  }
}

/** The browser's own errors, such as "Failed to fetch", don't say which file it was. @param {unknown} url @param {unknown} cause */
function file_error(url, cause) {
  const reason = cause instanceof Error ? cause.message : String(cause);
  if (reason.includes(String(url))) return cause;
  return new Error(`Sheetwrite: ${url} didn't load: ${reason}`, { cause });
}

/** @param {string} name @param {URL | string} url */
async function fetch_family(name, url) {
  const early = name === "rest" ? rest_answer : undefined;
  if (early !== undefined) rest_answer = undefined;
  const response = (await early) ?? (await fetch(url));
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

/** A browser can't fetch a file without waiting, so only a compiled engine that was handed over has it. @param {string} name */
function compiled_family(name) {
  const compiled = handed_over?.[name];
  if (compiled !== undefined) return compiled;
  throw new Error(
    `Sheetwrite: the engine's file families/${name}.wasm isn't loaded. Await load() first, or pass the whole compiled engine ({ engine, families }).`,
  );
}

export const families = createFamilyLoader({
  compile: compile_family,
  compileSync: compiled_family,
});
setFamilyHook(families.attach);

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
  const given = primary_source(source);
  const response = await takePageDownload(source ?? engineUrl());
  if (response !== undefined) {
    try {
      await initialize({ module_or_path: response });
      return;
    } catch {
      // It broke off, for example. The fetch below tries again and reports what is wrong.
    }
  }

  try {
    await initialize(given === undefined ? undefined : { module_or_path: given });
  } catch (error) {
    const url = source ?? engineUrl();
    if (typeof url === "string" || url instanceof URL) throw file_error(url, error);
    if (url instanceof Request) throw file_error(url.url, error);
    throw error;
  }
}

const loader = createLoader(async (source) => {
  // The first call comes first: it hands over the rest of a compiled engine.
  await Promise.all([initialize_from(singleton.init, source), families.load(["rest"])]);
});

export const { load, isLoaded } = loader;

/** Like `createEngine` with a compiled engine, but at once. */
export function createEngineFromModule(source) {
  const module = primary_source(source);
  families.preloadSync(["rest"]);
  const engine = createInstance();
  engine.initSync({ module });
  return engine;
}

/** An engine as soon as its first file is there, and what loads the rest of its code. */
export async function startEngine(source) {
  const engine = createInstance();
  const started = initialize_from(engine.init, source);
  if (!families.isResident("rest") && handed_over?.rest === undefined) {
    rest_answer ??= fetch(FAMILY_URLS.rest()).catch(() => undefined);
  }
  await started;
  return {
    engine,
    async complete() {
      await families.load(["rest"]);
      await loader.adopt(source, () => adoptPublishedModule(engine.getModule()));
    },
  };
}

/** Create an independently collectible engine, optionally reusing compiled code. */
export async function createEngine(source) {
  // The start comes first: it hands over the rest of a compiled engine.
  const [{ engine, complete }] = await Promise.all([startEngine(source), families.load(["rest"])]);
  await complete();
  return engine;
}
