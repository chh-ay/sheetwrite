import { cp, readdir, realpath, stat } from "node:fs/promises";
import { join, resolve } from "node:path";

import { packBuiltPackages, verifyReleaseArtifacts } from "./release-artifacts.js";
import { installCanonicalTarballs } from "./release-lock-integrity.mjs";
import { captureProcess, readJson } from "./script-io.js";

export const repositoryRoot = resolve(import.meta.dir, "..");

interface PackedPackage {
  name: string;
  tarballPath: string;
  tarballBytes: number;
  unpackedBytes: number;
  fileCount: number;
}

interface ClosureReport {
  name: string;
  packageCount: number;
  logicalBytes: number;
}

const ENGINE_AND_CORE = ["@sheetwrite/wasm", "@sheetwrite/core"];

/** The packages an app installs together, by their lockfile in `test/release-locks`. */
export const CLOSURES: Readonly<Record<string, readonly string[]>> = {
  core: ENGINE_AND_CORE,
  react: [...ENGINE_AND_CORE, "@sheetwrite/react"],
  vue: [...ENGINE_AND_CORE, "@sheetwrite/vue"],
  svelte: [...ENGINE_AND_CORE, "@sheetwrite/svelte"],
  "core-xlsx": [...ENGINE_AND_CORE, "@sheetwrite/xlsx"],
  "core-charts": [...ENGINE_AND_CORE, "@sheetwrite/charts"],
  "core-formula-assist": [...ENGINE_AND_CORE, "@sheetwrite/formula-assist"],
  "core-queries": [...ENGINE_AND_CORE, "@sheetwrite/queries"],
};

export async function runCommand(command: string[], cwd = repositoryRoot): Promise<string> {
  return captureProcess(command, {
    cwd,
    env: { ...process.env, CI: "1", NEXT_TELEMETRY_DISABLED: "1" },
    failure: ({ stdout, stderr, exitCode: exit_code }) =>
      `${command.join(" ")} failed with exit code ${exit_code}\n${stdout.trim()}\n${stderr.trim()}`,
  });
}

export async function packPackages(temporaryRoot: string): Promise<PackedPackage[]> {
  const packages = await packBuiltPackages(join(temporaryRoot, "tarballs"));
  return packages.map(({ artifact, tarballPath: tarball_path, pack }) => ({
    name: artifact.name,
    tarballPath: tarball_path,
    tarballBytes: pack.size,
    unpackedBytes: pack.unpackedSize,
    fileCount: pack.files.length,
  }));
}

export async function loadPackedArtifacts(artifactDirectory: string): Promise<PackedPackage[]> {
  const artifact_root = resolve(artifactDirectory);
  const release = await verifyReleaseArtifacts(artifact_root);
  return release.packages.map((artifact) => ({
    name: artifact.name,
    tarballPath: join(artifact_root, artifact.path),
    tarballBytes: artifact.bytes,
    unpackedBytes: artifact.unpackedBytes,
    fileCount: artifact.files.length,
  }));
}

/** The bytes of a package's own files, without the packages installed inside it. */
async function package_bytes(directory: string): Promise<number> {
  let bytes = 0;
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    const path = join(directory, entry.name);
    if (entry.isFile()) bytes += (await stat(path)).size;
    else if (entry.isDirectory() && entry.name !== "node_modules") {
      bytes += await package_bytes(path);
    }
  }
  return bytes;
}

/** Installs the packed packages together, as an app would, and measures what npm installed. */
export async function measureClosure(
  name: string,
  packages: readonly string[],
  tarballs: ReadonlyMap<string, string>,
  temporaryRoot: string,
): Promise<ClosureReport> {
  const app_root = join(temporaryRoot, `closure-${name}`);
  await cp(join(repositoryRoot, "test/release-locks", name), app_root, { recursive: true });
  const closure_tarballs = new Map<string, string>();
  for (const package_name of packages) {
    const tarball = tarballs.get(package_name);
    if (tarball === undefined) throw new Error(`No packed tarball for ${package_name}`);
    closure_tarballs.set(package_name, tarball);
  }
  const lock_path = join(app_root, "package-lock.json");
  await installCanonicalTarballs(lock_path, closure_tarballs);
  await runCommand(
    ["npm", "ci", "--ignore-scripts", "--no-audit", "--no-fund", "--prefer-offline"],
    app_root,
  );

  const lock = await readJson<{ packages?: Record<string, unknown> }>(lock_path);
  const installed = new Set<string>();
  for (const path of Object.keys(lock.packages ?? {})) {
    if (/(?:^|\/)node_modules\//.test(path)) installed.add(await realpath(join(app_root, path)));
  }

  const own_packages = new Set(Object.values(CLOSURES).flat());
  let logical_bytes = 0;
  for (const root of installed) {
    const { name: installed_name } = await readJson<{ name: string }>(join(root, "package.json"));
    if (own_packages.has(installed_name) && !packages.includes(installed_name)) {
      throw new Error(`Installing ${name} also installs ${installed_name}`);
    }
    logical_bytes += await package_bytes(root);
  }
  return { name, packageCount: installed.size, logicalBytes: logical_bytes };
}
