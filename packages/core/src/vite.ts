import { download_script, NO_DOWNLOAD_SCRIPT } from "./engine-download-script.js";
/** The Vite plugin that lets pages download the engine early. It runs in Vite, not in the browser. */
import { engineDownloadScript } from "./engine-download.js";

const ENGINE = /(?:^|\/)sheetwrite_wasm_bg[^/]*\.wasm$/;
const ENGINE_LOADER = /\/loader-browser\.mjs$/;
const SCRIPT_FILE = "sheetwrite-engine-download";
const SCRIPT = new RegExp(`(?:^|/)${SCRIPT_FILE}[^/]*\\.js$`);

/** One file of Vite's output, as far as this plugin reads it. */
interface OutputFile {
  type: "asset" | "chunk";
  fileName: string;
  imports?: readonly string[];
  moduleIds?: readonly string[];
}

type OutputFiles = Readonly<Record<string, OutputFile>>;

interface HtmlTag {
  tag: string;
  attrs?: Record<string, string | boolean>;
  children?: string;
  injectTo: "head-prepend";
}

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
  name: string;
  configResolved(config: { base: string }): void;
  generateBundle(
    this: { emitFile(file: { type: "asset"; name: string; source: string }): string },
    options: unknown,
    bundle: OutputFiles,
  ): void;
  transformIndexHtml: {
    order: "post";
    handler(
      html: string,
      context: { path: string; server?: unknown; bundle?: OutputFiles; chunk?: OutputFile },
    ): HtmlTag[] | undefined;
  };
}

/** Whether `chunk` loads the engine's loader at once, and not only by a later `import()`. */
function starts_with_engine(
  chunk: OutputFile,
  files: OutputFiles,
  seen = new Set<string>(),
): boolean {
  if (seen.has(chunk.fileName)) return false;
  seen.add(chunk.fileName);
  if (chunk.moduleIds?.some((id) => ENGINE_LOADER.test(id))) return true;

  return (chunk.imports ?? []).some((name) => {
    const imported = files[name];
    return imported !== undefined && starts_with_engine(imported, files, seen);
  });
}

function find_file(files: OutputFiles, name: RegExp): string | undefined {
  return Object.keys(files).find((file) => name.test(file));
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
  const is_file = options.script === "file";
  let base = "/";

  /** The address of an output file for the page at `path`, such as `/admin/index.html`. */
  function address_of(file: string, path: string): string {
    const is_relative = base === "" || base === "./";
    return (is_relative ? "../".repeat(path.split("/").length - 2) : base) + file;
  }

  return {
    name: "sheetwrite",
    configResolved(config) {
      base = config.base;
    },
    generateBundle(_options, bundle) {
      const engine = is_file ? find_file(bundle, ENGINE) : undefined;
      if (engine === undefined) return;

      // Both files lie in Vite's folder for assets, whatever the base is.
      const name = JSON.stringify(engine.split("/").at(-1));
      const source = download_script(`new URL(${name},document.currentScript.src)`);
      this.emitFile({ type: "asset", name: `${SCRIPT_FILE}.js`, source });
    },
    transformIndexHtml: {
      order: "post",
      handler(_html, { path, server, bundle, chunk }) {
        if (server !== undefined) {
          return [{ tag: "script", children: NO_DOWNLOAD_SCRIPT, injectTo: "head-prepend" }];
        }

        if (bundle === undefined || chunk === undefined) return undefined;
        if (!starts_with_engine(chunk, bundle)) return undefined;

        const file = find_file(bundle, is_file ? SCRIPT : ENGINE);
        if (file === undefined) return undefined;

        const address = address_of(file, path);
        return [
          is_file
            ? { tag: "script", attrs: { async: true, src: address }, injectTo: "head-prepend" }
            : { tag: "script", children: engineDownloadScript(address), injectTo: "head-prepend" },
        ];
      },
    },
  };
}
