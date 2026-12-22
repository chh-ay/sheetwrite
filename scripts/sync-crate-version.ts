import { readFile, writeFile } from "node:fs/promises";
import { resolve } from "node:path";

/**
 * Changesets versions all engine packages together but only edits package.json.
 * Copy that fixed version into each Rust manifest and lockfile after versioning.
 */
const root = resolve(import.meta.dir, "..");
const crates = resolve(root, "crates");

/** Each crate's folder and the name in its manifest and the lockfile. */
const VERSIONED_CRATES = [
  { folder: "engine", name: "sheetwrite-wasm" },
  { folder: "history", name: "sheetwrite-history" },
  { folder: "queries", name: "sheetwrite-queries" },
  { folder: "delimited", name: "sheetwrite-delimited" },
] as const;

/** Keep every Rust crate on the fixed version of the published engine packages. */
export async function syncCrateVersion(): Promise<string> {
  const { version } = JSON.parse(
    await readFile(resolve(root, "packages/wasm/package.json"), "utf8"),
  ) as {
    version: string;
  };
  for (const { folder, name } of VERSIONED_CRATES) {
    const package_version = `name = "${name}"\\nversion = "`;
    await replace_version(
      resolve(crates, folder, "Cargo.toml"),
      new RegExp(`(\\[package\\]\\n${package_version})[^"]+"`),
      version,
    );
    await replace_version(
      resolve(root, "Cargo.lock"),
      new RegExp(`(${package_version})[^"]+"`),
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
