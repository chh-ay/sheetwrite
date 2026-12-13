import type { EngineModules } from "./loader.js";

/**
 * The whole engine compiled: pass it as `initSheetwrite({ source })`, and the
 * engine reads and fetches no `.wasm` file. Node and Deno compile it through
 * `import source`, workerd through its `.wasm` module imports, and Bun, which
 * cannot parse `import source` yet, by compiling the same files.
 *
 * @example
 * ```ts
 * import { initSheetwrite } from "@sheetwrite/core";
 * import { engineModules } from "@sheetwrite/wasm/modules";
 *
 * await initSheetwrite({ source: engineModules });
 * ```
 */
export declare const engineModules: EngineModules;

/** The history diff kernel compiled, for the version history's `kernel` option. */
export declare const historyModule: WebAssembly.Module;
