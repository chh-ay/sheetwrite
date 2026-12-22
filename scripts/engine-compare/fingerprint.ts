import { createHash } from "node:crypto";
import { readdir, readFile } from "node:fs/promises";
import { join } from "node:path";

/** Hexadecimal digits shown of a hash, enough to tell two engines apart. */
const SHOWN_DIGITS = 16;

/**
 * A hash of everything that runs in a build: its loaders, its WebAssembly
 * modules and the JavaScript around them. Two builds with one fingerprint are
 * the same engine.
 */
export async function engineFingerprint(directory: string): Promise<string> {
  const loaders = (await readdir(directory)).filter((name) => name.endsWith(".mjs"));
  const built = await readdir(join(directory, "pkg"), { recursive: true });
  const modules = built.filter((name) => /\.(?:wasm|js)$/.test(name));
  const files = [...loaders, ...modules.map((name) => join("pkg", name))].sort();

  if (!files.some((name) => name.endsWith(".wasm"))) {
    throw new Error(`${directory} holds no built engine: run \`bun run build:wasm\` first`);
  }

  const hash = createHash("sha256");
  for (const file of files) {
    hash.update(`${file}\0`);
    hash.update(await readFile(join(directory, file)));
  }

  return hash.digest("hex").slice(0, SHOWN_DIGITS);
}
