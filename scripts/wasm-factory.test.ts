import { describe, expect, it } from "bun:test";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { generateWasmFactory, withoutSyncStart } from "./wasm-factory.js";

/** One empty function named `f`: type, function, code and name sections. */
const NAMED_WASM = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, 0x01, 0x04, 0x01, 0x60, 0x00, 0x00, 0x03, 0x02,
  0x01, 0x00, 0x0a, 0x04, 0x01, 0x02, 0x00, 0x0b, 0x00, 0x0b, 0x04, 0x6e, 0x61, 0x6d, 0x65, 0x01,
  0x04, 0x01, 0x00, 0x01, 0x66,
]);

const GLUE = `/* @ts-self-types="./sheetwrite_wasm.d.ts" */

/**
 * Rust documentation that wasm-bindgen copies into the glue.
 */
export class CellStore {
    /**
     * The kind of the value.
     * @returns {number}
     */
    get kind() {
        return 1;
    }
}
let cachedUint8ArrayMemory0 = null;
function __wbg_finalize_init(instance, module) {
    wasm = instance.exports;
    wasm.__wbindgen_start();
    return wasm;
}
export function initSync(module) {
    const imports = __wbg_get_imports();
    return "/** kept: a string, not a comment */";
}
async function __wbg_init(module_or_path) {
    if (module_or_path === undefined) {
        module_or_path = new URL('sheetwrite_wasm_bg.wasm', import.meta.url);
    }
    const imports = __wbg_get_imports();
}
`;

async function generated_factory(glue: string): Promise<string> {
  const root = await mkdtemp(join(tmpdir(), "sheetwrite-wasm-factory-"));
  try {
    await mkdir(join(root, "pkg"));
    await writeFile(join(root, "pkg/sheetwrite_wasm_bg.wasm"), NAMED_WASM);
    await writeFile(join(root, "pkg/sheetwrite_wasm.js"), glue);
    await generateWasmFactory(root);
    return await readFile(join(root, "pkg/sheetwrite_wasm_factory.js"), "utf8");
  } finally {
    await rm(root, { recursive: true, force: true });
  }
}

describe("generateWasmFactory", () => {
  it("leaves the Rust documentation out of the shipped glue and keeps the code", async () => {
    const factory = await generated_factory(GLUE);

    expect(factory).not.toContain("Rust documentation");
    expect(factory).not.toContain("@returns");
    expect(factory).toContain("    get kind() {\n        return 1;\n    }");
    expect(factory).toContain('"/** kept: a string, not a comment */"');
  });

  it("gives each instance the family placeholders and hands it to the family loader", async () => {
    const factory = await generated_factory(GLUE);

    expect(factory.split("withFamilyPlaceholders(__wbg_get_imports(), ").length).toBe(3);
    expect(factory).toContain("wasm.__wbindgen_start();\n    familyHook?.(instance);");
  });

  it("takes the start in one call out of the types, and nothing else", () => {
    const before = "export type InitInput = string;\n\n";
    const sync = `export type SyncInitInput = BufferSource;

/**
 * Instantiates the given \`module\`.
 */
export function initSync(module: { module: SyncInitInput } | SyncInitInput): InitOutput;

`;
    const after =
      "/**\n * Fetches it.\n */\nexport default function __wbg_init(): Promise<void>;\n";

    expect(withoutSyncStart(before + sync + after)).toBe(before + after);
  });

  it("names the engine's address once, for the glue and the loader", async () => {
    const factory = await generated_factory(GLUE);

    expect(factory.split("sheetwrite_wasm_bg.wasm").length).toBe(2);
    expect(factory).toContain("module_or_path = engineUrl();");
  });
});
