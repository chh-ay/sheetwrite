import { createFamilyLoader, FAMILY_URLS } from "./families.mjs";
import { createLoader } from "./loader-state.mjs";
import init from "./pkg/sheetwrite_wasm.js";
import {
  adoptPublishedModule,
  createInstance,
  setFamilyHook,
} from "./pkg/sheetwrite_wasm_factory.js";

export * from "./pkg/sheetwrite_wasm.js";
export * from "./cell-blocks.mjs";
export * from "./formula-batches.mjs";
export { FAMILY_BITS, FAMILY_NAMES } from "./families.mjs";

const WASM_MIME = "application/wasm";

/**
 * Fetches and compiles one family. It compiles while the bytes arrive when the server sends
 * them as `application/wasm`, which streaming compilation requires, and after they arrive
 * otherwise. @param {string} name
 */
async function compile_family(name) {
  const response = await fetch(FAMILY_URLS[name]());
  if (!response.ok) {
    throw new Error(
      `Sheetwrite: the ${name} engine family failed to load (HTTP ${response.status})`,
    );
  }
  if (response.headers.get("Content-Type")?.startsWith(WASM_MIME)) {
    return WebAssembly.compileStreaming(response);
  }
  return WebAssembly.compile(await response.arrayBuffer());
}

export const families = createFamilyLoader({ compile: compile_family });
setFamilyHook(families.attach);

const loader = createLoader(async (source) => {
  if (source === undefined) {
    await init();
    return;
  }
  await init({ module_or_path: source });
});

export const { load, isLoaded } = loader;

/** Create an independently collectible engine, optionally reusing compiled code. */
export async function createEngine(source) {
  const engine = createInstance();
  await engine.init(source === undefined ? undefined : { module_or_path: source });
  await loader.adopt(source, () => adoptPublishedModule(engine.getModule()));
  return engine;
}
