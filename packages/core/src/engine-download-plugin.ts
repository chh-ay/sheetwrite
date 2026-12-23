/** The Vite plugin behind `@sheetwrite/core/vite`. It runs in Vite, not in the browser. */
import { download_script, NO_DOWNLOAD_SCRIPT } from "./engine-download-script.js";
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

/** The hooks of the plugin, as far as Vite's own types need them. */
interface EngineDownloadPlugin {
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

/** The implementation of `sheetwrite()`; `script` as in `SheetwriteViteOptions`. */
export function engine_download_plugin(script: "inline" | "file"): EngineDownloadPlugin {
  const is_file = script === "file";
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
            ? // Not `async`: Safari would run it only after the app's own modules have loaded.
              { tag: "script", attrs: { src: address }, injectTo: "head-prepend" }
            : { tag: "script", children: engineDownloadScript(address), injectTo: "head-prepend" },
        ];
      },
    },
  };
}
