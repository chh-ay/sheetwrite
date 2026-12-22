import { readdir, readFile, writeFile } from "node:fs/promises";
import { resolve } from "node:path";

/**
 * Changesets versions all engine packages together but only edits package.json.
 * Copy that fixed version into every Rust manifest and the lockfile after versioning.
 */
const root = resolve(import.meta.dir, "..");
const crates = resolve(root, "crates");

/** Keep every Rust crate on the fixed version of the published engine packages. */
export async function syncCrateVersion(): Promise<string> {
  const { version } = JSON.parse(
    await readFile(resolve(root, "packages/wasm/package.json"), "utf8"),
  ) as {
    version: string;
  };

  for (const folder of (await readdir(crates)).sort()) {
    const name = `sheetwrite-${folder}`;

    await replace_version(
      resolve(crates, folder, "Cargo.toml"),
      new RegExp(`(\\[package\\]\\nname = "${name}"\\nversion = ")[^"]+"`, "u"),
      version,
    );
    await replace_version(
      resolve(root, "Cargo.lock"),
      new RegExp(`(name = "${name}"\\nversion = ")[^"]+"`, "u"),
      version,
    );
  }

  return version;
}

async function replace_version(path: string, pattern: RegExp, version: string): Promise<void> {
  const source = await readFile(path, "utf8");
  if (!pattern.test(source)) throw new Error(`${path} has no crate version`);
  await writeFile(path, source.replace(pattern, `$1${version}"`));
}

if (import.meta.main) {
  process.stdout.write(`Rust crate version: ${await syncCrateVersion()}\n`);
}
