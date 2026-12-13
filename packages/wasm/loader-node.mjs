import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import { createFamilyLoader, FAMILY_BITS, FAMILY_NAMES } from "./families.mjs";
import { createLoader, engineModulesOf } from "./loader-state.mjs";
import init, { initSync } from "./pkg/sheetwrite_wasm.js";
import {
  adoptPublishedModule,
  createInstance,
  setFamilyHook,
} from "./pkg/sheetwrite_wasm_factory.js";

export * from "./pkg/sheetwrite_wasm.js";
export * from "./cell-blocks.mjs";
export * from "./formula-batches.mjs";
export { FAMILY_BITS, FAMILY_NAMES } from "./families.mjs";

/**
 * The bundled engine's bytes. The read is synchronous: compiling the bytes
 * blocks the thread far longer, and an asynchronous read waits on the thread
 * pool for each of its open, size, read and close steps, which takes longer
 * than the read itself.
 */
function read_bundled_engine() {
  return readFileSync(new URL("./pkg/sheetwrite_wasm_bg.wasm", import.meta.url));
}

/**
 * One family module's bytes. The path is built at run time on purpose: a
 * server bundle, such as Next's, rewrites a literal `new URL()` of a `.wasm`
 * file to its public asset path, which is no file on the server.
 * @param {string} name
 */
function read_family(name) {
  const file = `./pkg/families/${name}.wasm`;
  return readFileSync(fileURLToPath(new URL(file, import.meta.url).href));
}

/**
 * The family modules a host compiled and handed over with the engine; they replace reading each file.
 * @type {Readonly<Record<string, WebAssembly.Module>> | undefined}
 */
let handed_over;

export const families = createFamilyLoader({
  compile: async (name) => handed_over?.[name] ?? WebAssembly.compile(read_family(name)),
  compileSync: (name) => handed_over?.[name] ?? new WebAssembly.Module(read_family(name)),
});
setFamilyHook(families.attach);
// Node runs every function from the first call, as the full engine did. A
// test or measurement of the on-demand path names the families to preload
// instead (`SHEETWRITE_ENGINE_FAMILIES=memory`), or none (`lazy`). They load
// with the engine, not at import, so a server bundle that never starts the
// engine reads none of them.
const preload = process.env.SHEETWRITE_ENGINE_FAMILIES;
const preloaded_families =
  preload === undefined ? FAMILY_NAMES : preload.split(",").filter((name) => name in FAMILY_BITS);

const loader = createLoader(async (source) => {
  const modules = engineModulesOf(source);
  if (modules !== undefined) handed_over = modules.families;
  families.preloadSync(preloaded_families);
  if (modules !== undefined) {
    initSync({ module: modules.engine });
    return;
  }
  if (source !== undefined) {
    await init({ module_or_path: source });
    return;
  }

  initSync({ module: read_bundled_engine() });
});

export const { load, isLoaded } = loader;

/** Create an independently collectible engine, optionally reusing compiled code. */
export async function createEngine(source) {
  const modules = engineModulesOf(source);
  if (modules !== undefined) handed_over = modules.families;
  families.preloadSync(preloaded_families);
  const engine = createInstance();

  if (modules !== undefined) {
    engine.initSync({ module: modules.engine });
  } else if (source === undefined) {
    engine.initSync({ module: read_bundled_engine() });
  } else {
    await engine.init({ module_or_path: source });
  }

  await loader.adopt(source, () => adoptPublishedModule(engine.getModule()));

  return engine;
}
