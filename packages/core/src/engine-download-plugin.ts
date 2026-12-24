/** The Vite plugin behind `@sheetwrite/core/vite`. It runs in Vite, not in the browser. */
import { download_script, NO_DOWNLOAD_SCRIPT } from "./engine-download-script.js";
import { engineDownloadScript } from "./engine-download.js";

const ENGINE = /(?:^|\/)sheetwrite_wasm_bg[^/]*\.wasm$/;
const REST = /(?:^|\/)rest(?:[-.][^/]*)?\.wasm$/;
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

/** The settings of Vite that decide where a page finds the built files. */
export interface AddressSettings {
  base: string;
  experimental: {
    renderBuiltUrl?(
      file: string,
      use: { type: "asset"; hostId: string; hostType: "html"; ssr: false },
    ): string | { relative?: boolean } | undefined;
  };
}

/** The hooks of the plugin, as far as Vite's own types need them. */
export interface EngineDownloadPlugin {
  name: string;
  configResolved(config: AddressSettings): void;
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
  let settings: AddressSettings = { base: "/", experimental: {} };

  /** Where Vite lets the page at `path`, such as `/admin/index.html`, find an output file. */
  function address_of(file: string, path: string): string {
    const { base, experimental } = settings;
    const rendered = experimental.renderBuiltUrl?.(file, {
      type: "asset",
      hostId: path.slice(1),
      hostType: "html",
      ssr: false,
    });
    if (typeof rendered === "string") return rendered;

    const is_relative = rendered?.relative ?? (base === "" || base === "./");
    return (is_relative ? "../".repeat(path.split("/").length - 2) : base) + file;
  }

  return {
    name: "sheetwrite",
    configResolved(config) {
      settings = config;
    },
    generateBundle(_options, bundle) {
      if (!is_file || find_file(bundle, ENGINE) === undefined) return;

      const source = download_script("JSON.parse(document.currentScript.dataset.engine)");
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

        const engine_file = find_file(bundle, ENGINE);
        const rest_file = find_file(bundle, REST);
        if (engine_file === undefined || rest_file === undefined) return undefined;

        const engine = address_of(engine_file, path);
        const rest = address_of(rest_file, path);
        if (!is_file) {
          return [
            { tag: "script", children: engineDownloadScript(engine, rest), injectTo: "head-prepend" },
          ];
        }

        const script_file = find_file(bundle, SCRIPT);
        if (script_file === undefined) return undefined;

        // Not `async`: Safari would run it only after the app's own modules have loaded.
        const attrs = {
          src: address_of(script_file, path),
          "data-engine": JSON.stringify([engine, rest]),
        };
        return [{ tag: "script", attrs, injectTo: "head-prepend" }];
      },
    },
  };
}
