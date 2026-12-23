/** The entry `@sheetwrite/core/vite`: Vite loads it, the browser never does. */
import { engine_download_plugin } from "./engine-download-plugin.js";

/** Options of {@link sheetwrite}, the Vite plugin. */
export interface SheetwriteViteOptions {
  /**
   * `"inline"`, the default, puts the script into the page. Vite adds the
   * nonce of its `html.cspNonce` option. `"file"` loads it from a small file
   * of your own site, for a Content Security Policy that allows no inline
   * scripts.
   */
  script?: "inline" | "file";
}

/** The plugin {@link sheetwrite} returns, for the `plugins` of a Vite config. */
export interface SheetwriteVitePlugin {
  readonly name: string;
}

/**
 * Lets each page of a Vite build that starts with a sheet download the engine
 * beside its JavaScript instead of after it. A page without a sheet, or one
 * that loads it later with `import()`, stays as it is.
 *
 * @example
 * ```ts
 * import { sheetwrite } from "@sheetwrite/core/vite";
 * import { defineConfig } from "vite";
 *
 * export default defineConfig({ plugins: [sheetwrite()] });
 * ```
 * @param options - How the script gets into the page.
 * @see /docs/start/first-load/
 */
export function sheetwrite(options: SheetwriteViteOptions = {}): SheetwriteVitePlugin {
  return engine_download_plugin(options.script ?? "inline");
}
