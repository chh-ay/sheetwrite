import { fileURLToPath } from "node:url";

/**
 * `#engine-files` outside Bun: where the Node loader reads the engine's
 * `.wasm` files. Bun reads `pkg/sheetwrite_files_bun.js`, which imports the
 * files so that `bun build --compile` embeds them.
 */

export function engineFile() {
  return new URL("./pkg/sheetwrite_wasm_bg.wasm", import.meta.url);
}

/**
 * The path is built at run time on purpose: a server bundle, such as Next's,
 * rewrites a literal `new URL()` of a `.wasm` file to its public asset path,
 * which is no file on the server.
 * @param {string} name
 */
export function familyFile(name) {
  const file = `./pkg/families/${name}.wasm`;
  return fileURLToPath(new URL(file, import.meta.url).href);
}
