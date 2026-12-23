import { describe, expect, it } from "bun:test";

import { engine_download_plugin } from "../src/engine-download-plugin.js";

const ENGINE = "assets/sheetwrite_wasm_bg-abc.wasm";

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
  [ENGINE]: { type: "asset" as const, fileName: ENGINE },
};

/** The tags the plugin adds to the page at `path`, whose script is `entry`. */
function tags_of(
  entry: "sheet.js" | "later.js",
  {
    base = "/",
    path = "/index.html",
    script = "inline",
  }: { base?: string; path?: string; script?: "inline" | "file" } = {},
) {
  const plugin = engine_download_plugin(script);
  const emitted: Record<string, string> = {};
  const files: Parameters<typeof plugin.generateBundle>[1] = { ...FILES };
  const bundle: Record<string, { type: "asset" | "chunk"; fileName: string }> = { ...FILES };
  plugin.configResolved({ base });
  plugin.generateBundle.call(
    {
      emitFile({ name, source }) {
        const file_name = `assets/${name.replace(".js", "-x1.js")}`;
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

/** The page's script for the engine at `address`, which is JavaScript. */
function script_of(address: string): string {
  return `(address=>{sheetwriteEngineDownload={address,response:fetch(address).catch(()=>{})}})(${address})`;
}

describe("the Vite plugin", () => {
  it("starts the download on a page that starts with a sheet, and on no other", () => {
    expect(tags_of("sheet.js").tags).toEqual([
      {
        tag: "script",
        children: script_of(`"/${ENGINE}"`),
        injectTo: "head-prepend",
      },
    ]);
    expect(tags_of("later.js").tags).toBeUndefined();
  });

  it.each([
    ["/shop/", "/admin/index.html", `/shop/${ENGINE}`],
    ["https://cdn.example/", "/index.html", `https://cdn.example/${ENGINE}`],
    ["./", "/index.html", ENGINE],
    ["", "/admin/users/index.html", `../../${ENGINE}`],
  ])("names the engine for base %p on the page %p", (base, path, address) => {
    expect(tags_of("sheet.js", { base, path }).tags?.[0]?.children).toBe(script_of(`"${address}"`));
  });

  it("can start it from a file, for pages that forbid inline scripts", () => {
    const { tags, emitted } = tags_of("sheet.js", { script: "file", base: "./" });
    const file = "assets/sheetwrite-engine-download-x1.js";

    expect(tags).toEqual([{ tag: "script", attrs: { src: file }, injectTo: "head-prepend" }]);
    // The engine lies beside the script, so its address needs no base.
    expect(emitted).toEqual({
      [file]: script_of(`new URL("sheetwrite_wasm_bg-abc.wasm",document.currentScript.src)`),
    });
  });
});
