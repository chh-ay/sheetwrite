import { describe, expect, it } from "bun:test";
import { runInNewContext } from "node:vm";

import type { AddressSettings, EngineDownloadPlugin } from "../src/engine-download-plugin.js";
import { sheetwrite } from "../src/vite.js";

/** A build may put the engine and the scripts into different folders. */
const ENGINE = "assets/wasm/sheetwrite_wasm_bg-abc.wasm";
const REST = "assets/wasm/rest-def.wasm";
const SITE = "https://app.example";

function chunk(file_name: string, module_ids: string[], imports: string[] = []) {
  return { type: "chunk" as const, fileName: file_name, moduleIds: module_ids, imports };
}

/** Vite's output for a page with a sheet, one that opens a sheet later, and one without. */
const FILES = {
  "core.js": chunk(
    "core.js",
    ["/app/node_modules/@sheetwrite/wasm/loader-browser.mjs"],
    ["shared.js"],
  ),
  "shared.js": chunk("shared.js", ["/app/src/shared.ts"], ["core.js"]),
  "sheet.js": chunk("sheet.js", ["/app/src/sheet.ts"], ["shared.js"]),
  "later.js": chunk("later.js", ["/app/src/later.ts"]),
  "assets/wasm/restore-1.wasm": { type: "asset" as const, fileName: "assets/wasm/restore-1.wasm" },
  [ENGINE]: { type: "asset" as const, fileName: ENGINE },
  [REST]: { type: "asset" as const, fileName: REST },
};

/** The tags the plugin adds to the page at `path`, whose script is `entry`. */
function tags_of(
  entry: "sheet.js" | "later.js",
  {
    base = "/",
    path = "/index.html",
    script = "inline",
    experimental = {},
  }: {
    base?: string;
    path?: string;
    script?: "inline" | "file";
    experimental?: AddressSettings["experimental"];
  } = {},
) {
  // Its public type hides the hooks, which only Vite calls.
  const plugin = sheetwrite(script === "file" ? { script } : {}) as EngineDownloadPlugin;
  const emitted: Record<string, string> = {};
  const files: Parameters<typeof plugin.generateBundle>[1] = { ...FILES };
  const bundle: Record<string, { type: "asset" | "chunk"; fileName: string }> = { ...FILES };
  plugin.configResolved({ base, experimental });
  plugin.generateBundle.call(
    {
      emitFile({ name, source }) {
        const file_name = `assets/js/${name.replace(".js", "-x1.js")}`;
        bundle[file_name] = { type: "asset", fileName: file_name };
        emitted[file_name] = source;
        return file_name;
      },
    },
    files,
    bundle,
  );

  return {
    emitted,
    tags: plugin.transformIndexHtml.handler("", { path, bundle, chunk: FILES[entry] }),
  };
}

/** Runs a script on the page at `path`; returns what it fetched and what the loader finds later. */
async function run_on_page(script: string | undefined, path: string, engine?: unknown) {
  const fetched: string[] = [];
  const page: {
    document: object;
    sheetwriteEngineDownload?: typeof globalThis.sheetwriteEngineDownload;
  } = { document: { baseURI: SITE + path, currentScript: { dataset: { engine } } } };
  let arrived = 0;
  const fetch = async (address: string | URL) => {
    // Beside the first file, the second would delay it.
    expect(arrived).toBe(fetched.length);
    fetched.push(String(address));
    const arrayBuffer = async () => {
      arrived += 1;
    };
    return { clone: () => ({ arrayBuffer }) };
  };
  runInNewContext(script ?? "", Object.assign(page, { URL, fetch }));
  // The app's router shows another page before the loader runs.
  page.document = { baseURI: `${SITE}/sheets/1/` };

  const downloads = [...(page.sheetwriteEngineDownload ?? [])];
  await Promise.all(downloads.map(({ response }) => response));
  return { fetched, found: downloads.map(({ address }) => address.href) };
}

describe("the Vite plugin", () => {
  it("adds a script to a page that starts with a sheet, and to no other", () => {
    expect(tags_of("sheet.js").tags).toHaveLength(1);
    expect(tags_of("later.js").tags).toBeUndefined();
  });

  describe.each(["inline", "file"] as const)("with its script %s", (script) => {
    it.each([
      ["/", "/index.html", `${SITE}/`],
      ["/shop/", "/admin/index.html", `${SITE}/shop/`],
      ["https://cdn.example/", "/index.html", "https://cdn.example/"],
      ["./", "/index.html", `${SITE}/`],
      ["", "/admin/users/index.html", `${SITE}/`],
    ])("asks for both engine files with base %p on the page %p", async (base, path, folder) => {
      const { tags, emitted } = tags_of("sheet.js", { base, path, script });
      const [tag] = tags ?? [];
      const [file_script] = Object.values(emitted);

      const engine = tag?.attrs?.["data-engine"];
      const page = await run_on_page(tag?.children ?? file_script, path, engine);
      const addresses = [folder + ENGINE, folder + REST];
      expect(page).toEqual({ fetched: addresses, found: addresses });
    });

    it.each([
      ["another address", (file: string) => `https://cdn.example/${file}`, "https://cdn.example/"],
      ["an address beside the page", () => ({ relative: true }), `${SITE}/shop/`],
      ["no address of its own", () => undefined, "https://files.example/"],
    ])("asks for both files when Vite's renderBuiltUrl gives %s", async (_, built_url, folder) => {
      const { tags, emitted } = tags_of("sheet.js", {
        base: "https://files.example/",
        script,
        experimental: { renderBuiltUrl: built_url },
      });
      const [tag] = tags ?? [];
      const [file_script] = Object.values(emitted);

      const page_path = "/shop/index.html";
      const engine = tag?.attrs?.["data-engine"];
      const page = await run_on_page(tag?.children ?? file_script, page_path, engine);
      expect(page.fetched).toEqual([folder + ENGINE, folder + REST]);
    });
  });

  it("loads the script from a file, for pages that forbid inline scripts", () => {
    const { tags, emitted } = tags_of("sheet.js", { script: "file" });
    const [tag] = tags ?? [];

    expect(Object.keys(emitted).map((file) => `/${file}`)).toEqual([String(tag?.attrs?.src)]);
    expect(tag?.children).toBeUndefined();
    // Safari would run an `async` script only after the app's own modules have loaded.
    expect(tag?.attrs?.async).toBeUndefined();
  });
});
