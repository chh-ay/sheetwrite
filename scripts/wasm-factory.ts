import { copyFile, readFile, writeFile } from "node:fs/promises";
import { basename, resolve } from "node:path";

import { checkWasmFunctionSizes, WASM_FUNCTION_BUDGET_BYTES } from "./wasm-function-sizes.js";

/**
 * The JavaScript loaders and plain-value helpers that both engine packages
 * publish. `packages/wasm` owns them; every other engine package gets a copy
 * at build time, so they cannot drift between engines.
 */
export const ENGINE_LOADER_FILES = [
  "loader.mjs",
  "loader-browser.mjs",
  "loader-node.mjs",
  "loader-state.mjs",
  "page-download.mjs",
  "families.mjs",
  "cell-blocks.mjs",
  "formula-batches.mjs",
] as const;

const LOADER_SOURCE_DIRECTORY = resolve(import.meta.dir, "../packages/wasm");

/** Copy the loaders owned by `packages/wasm` into another engine package. */
async function copy_engine_loaders(package_directory: string): Promise<void> {
  const target = resolve(package_directory);
  if (target === LOADER_SOURCE_DIRECTORY) return;

  await Promise.all(
    ENGINE_LOADER_FILES.map((file) =>
      copyFile(resolve(LOADER_SOURCE_DIRECTORY, file), resolve(target, file)),
    ),
  );
}

/**
 * The Rust documentation wasm-bindgen copies into the glue as JSDoc blocks. It
 * stays in the `.d.ts`. The shipped JavaScript drops it: it would be about 63%
 * of the Brotli bytes.
 */
const DOC_COMMENT = /^[ \t]*\/\*\*[\s\S]*?\*\/[ \t]*\n/gm;

/** The engine's own address in the glue. Bundlers that move the file find it by this exact form. */
const ENGINE_URL = "new URL('sheetwrite_wasm_bg.wasm', import.meta.url)";

/**
 * Keep wasm-bindgen's closure-local caches and finalizers isolated per engine.
 * `placeholders` names, by import namespace, the functions the primary imports
 * in place of each family's functions until the family is instantiated.
 */
export async function generateWasmFactory(
  packageDirectory: string,
  placeholders: Readonly<Record<string, readonly string[]>> = {},
): Promise<void> {
  const wasm_path = resolve(packageDirectory, "pkg/sheetwrite_wasm_bg.wasm");
  const { wasm, largestFunctions: largest_functions } = checkWasmFunctionSizes(
    await readFile(wasm_path),
  );
  process.stdout.write(
    [
      `WASM function sizes (${basename(resolve(packageDirectory))}; budget ${WASM_FUNCTION_BUDGET_BYTES} bytes)`,
      "| Bytes | Function |",
      "| ---: | --- |",
      ...largest_functions.map((entry) => `| ${entry.bytes} | ${entry.name} |`),
      "",
    ].join("\n"),
  );
  await writeFile(wasm_path, wasm);

  const glue_path = resolve(packageDirectory, "pkg/sheetwrite_wasm.js");
  const source = await readFile(glue_path, "utf8");
  const declarations = [...source.matchAll(/^export (?:class|function|const|let) (\w+)/gm)].map(
    (match) => match[1],
  );
  if (!declarations.includes("CellStore") || !/\bfunction initSync\b/.test(source)) {
    throw new Error(`Unrecognized wasm-bindgen exports in ${glue_path}`);
  }

  if (source.split(ENGINE_URL).length !== 2) {
    throw new Error(`Unrecognized engine address in ${glue_path}`);
  }

  const implementation = source
    .replace(DOC_COMMENT, "")
    .replace(ENGINE_URL, "engineUrl()")
    .replace(/^export (class|function|const|let) /gm, "$1 ")
    .replace(/^export \{[^}]*\};?\s*$/gm, "")
    .replace(/ptr => wasm\./g, "ptr => wasm?.")
    .replaceAll(
      "if (wasm !== undefined) return wasm;",
      "if (wasm !== undefined && wasm !== lazyWasm) return wasm;",
    )
    .replaceAll(
      "const imports = __wbg_get_imports();",
      "const imports = withFamilyPlaceholders(__wbg_get_imports());",
    )
    .replace(
      "    wasm.__wbindgen_start();\n",
      "    wasm.__wbindgen_start();\n    familyHook?.(instance);\n",
    )
    .replace("wasm = instance.exports;", "wasm = watched(instance.exports);");
  if (
    implementation.split("withFamilyPlaceholders(").length !== 3 ||
    !implementation.includes("familyHook?.(instance);") ||
    !implementation.includes("watched(instance.exports)")
  ) {
    throw new Error(`Unrecognized wasm-bindgen instantiation in ${glue_path}`);
  }
  const exports = [...new Set([...declarations, "initSync"])];
  const memory_caches = [...source.matchAll(/^let (cached\w+Memory\d+) = null;/gm)].map(
    (match) => `${match[1]} = null;`,
  );
  if (memory_caches.length === 0) throw new Error(`Unrecognized memory caches in ${glue_path}`);

  const retire = `wasm = undefined; wasmInstance = undefined; wasmModule = undefined; ${memory_caches.join(" ")}`;
  await writeFile(
    resolve(packageDirectory, "pkg/sheetwrite_wasm_factory.js"),
    `// Generated from wasm-bindgen glue; do not edit.
// The lazy published exports use only the module adopted by the first ready engine,
// so a later engine built from another module cannot retarget them.
let publishedModule;

export function adoptPublishedModule(module) {
    publishedModule ??= module;
}

// Where the engine lies when an app names no address. The loader compares the page's early
// download with it, so both have to come from this one expression.
export function engineUrl() {
    return ${ENGINE_URL};
}

// Engine families. The primary imports a placeholder for each function of a family module;
// the family's instance replaces them in the shared table. The family loader sets the hooks:
// one runs for every engine instance once its exports are ready, the other when an engine call
// needs a family that isn't there.
const FAMILY_PLACEHOLDERS = ${JSON.stringify(placeholders)};
let familyHook;
let familyAskedHook;

export function setFamilyHooks(hook, askedHook) {
    familyHook = hook;
    familyAskedHook = askedHook;
}

// The engine calls it.
function familyAsked() {
    familyAskedHook?.();
}

function withFamilyPlaceholders(imports) {
    for (const [namespace, names] of Object.entries(FAMILY_PLACEHOLDERS)) {
        const family = namespace.slice(namespace.indexOf(".") + 1);
        const missing = (name) => (...given) => {
            // Only the trial's probe sets it, to list every call into the second file.
            if (globalThis.passedOn !== undefined) return globalThis.passedOn(name, given);
            throw new Error(\`Sheetwrite: the \${family} engine family is not loaded (table place \${name})\`);
        };
        imports[namespace] = Object.fromEntries(names.map((name) => [name, missing(name)]));
    }
    return imports;
}

export function createInstance(lazy = false) {
let lazyWasm;
let failedCall;

// Each call into this engine goes through here, whoever makes it.
function watched(exports) {
    const calls = {};
    for (const [name, value] of Object.entries(exports)) {
        calls[name] = typeof value !== "function" ? value : (...given) => {
            try {
                return value(...given);
            } catch (error) {
                failedCall?.(error);
                throw error;
            }
        };
    }
    return calls;
}
${implementation}
if (lazy) {
    // Public singleton exports stay synchronous without a second eager instance.
    lazyWasm = new Proxy({}, {
        get(_target, key) {
            if (!publishedModule) throw new Error("Sheetwrite: await load() or initSheetwrite() first");
            wasm = undefined;
            return initSync({ module: publishedModule })[key];
        },
    });
    wasm = lazyWasm;
}

return { ${exports.join(", ")}, init: __wbg_init, getModule: () => { if (!wasmModule) throw new Error("Engine is not initialized or has been retired"); return wasmModule; }, getMemory: () => { if (!wasm) throw new Error("Engine is not initialized or has been retired"); return wasm.memory; }, retire: () => { ${retire} }, onFailedCall: (listener) => { failedCall = listener; } };
}
`,
  );

  // Preserve the published singleton exports without shipping a second copy of
  // the glue implementation. Core uses independent instances from the same factory.
  await writeFile(
    glue_path,
    `// Generated singleton loader; do not edit.\nimport { createInstance } from "./sheetwrite_wasm_factory.js";\nconst singleton = createInstance(true);\nexport const { ${exports.join(", ")} } = singleton;\nexport default singleton.init;\n`,
  );
}

if (import.meta.main) {
  const package_directory = process.argv[2];
  if (!package_directory) throw new Error("Expected an engine package directory");

  await generateWasmFactory(package_directory);
  await copy_engine_loaders(package_directory);
}
