import { createHash } from "node:crypto";
import { readdir, readFile } from "node:fs/promises";
import { resolve } from "node:path";

/**
 * The role of the engine family modules. A bundle references them from its first
 * chunk, but the engine fetches each one only when a formula first needs it.
 */
export const ENGINE_FAMILIES_ROLE = "engine-families-async";

function digest(bytes) {
  return createHash("sha256").update(bytes).digest("hex");
}

/**
 * The emitted WASM files that are engine family modules, mapped to their family
 * name. Every family of the installed `@sheetwrite/wasm` must be emitted exactly
 * once. Bundlers rename assets, so files are matched by content.
 */
export async function engineFamilyAssets(bundler, wasmFiles, resolveFile) {
  const families_directory = resolve("node_modules/@sheetwrite/wasm/pkg/families");
  const modules = (await readdir(families_directory)).filter((file) => file.endsWith(".wasm"));
  if (modules.length === 0) throw new Error("The installed @sheetwrite/wasm has no family modules");
  const family_by_digest = new Map(
    await Promise.all(
      modules.map(async (file) => [
        digest(await readFile(resolve(families_directory, file))),
        file.slice(0, -".wasm".length),
      ]),
    ),
  );
  const families = new Map();
  for (const file of wasmFiles) {
    const family = family_by_digest.get(digest(await readFile(resolveFile(file))));
    if (family !== undefined) families.set(file, family);
  }
  const emitted = [...families.values()];
  for (const family of family_by_digest.values()) {
    const count = emitted.filter((name) => name === family).length;
    if (count !== 1) {
      throw new Error(`Expected one ${bundler} ${family} engine family asset, got ${count}`);
    }
  }
  return families;
}
