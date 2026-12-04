import { cp, mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, relative, resolve, sep } from "node:path";

import { type OutputChunk, type Plugin, rolldown } from "rolldown";

import { readJson } from "./script-io.js";

/**
 * Bundles a package's built ES modules for Node and Bun: one Rolldown build
 * over every JavaScript entry point of its `exports` map, written to
 * `dist/bundled/`, which the `node` and `bun` export conditions name.
 *
 * `tsc` emits one file per source module, and Node and Bun resolve, stat,
 * read and compile each file on import: the file count, not the code, decided
 * how long a fresh `import "@sheetwrite/core"` took. App bundlers keep the
 * per-module files (the `default` condition): they drop a whole file a page
 * does not use, and a merged file would only take that from them.
 *
 * One build over all entry points puts each module in exactly one file, so
 * every entry point, and every package that imports one, shares one copy of
 * each module and its state. Dynamic imports stay separate files. The output
 * stays readable: not minified, names kept, each module marked by a
 * `//#region` comment.
 */
interface BundledManifest {
  readonly name?: string;
  readonly exports?: unknown;
  readonly imports?: Readonly<Record<string, Readonly<Record<string, string>>>>;
  readonly dependencies?: Readonly<Record<string, string>>;
  readonly peerDependencies?: Readonly<Record<string, string>>;
}

/**
 * The package's `#` imports as the bundled build resolves them: each by its
 * `node` target, the condition the bundled files serve along with `bun`.
 */
function bundled_imports(
  label: string,
  package_root: string,
  imports: BundledManifest["imports"],
): Record<string, string> {
  const resolved: Record<string, string> = {};
  for (const [specifier, conditions] of Object.entries(imports ?? {})) {
    const target = conditions.node;
    if (target === undefined || conditions.bun !== target) {
      throw new Error(`${label} import ${specifier} must give "bun" and "node" one target`);
    }
    resolved[specifier] = resolve(package_root, target);
  }
  return resolved;
}

const BUNDLED_DIRECTORY = "bundled";
const BUNDLED_CONDITIONS = ["bun", "node"] as const;

/**
 * Package-relative paths of the per-module JavaScript entry points, from the
 * `default` condition of each subpath. Every such subpath must name the same
 * file under `dist/bundled/` for `node` and `bun`, so no runtime mixes the two
 * builds.
 */
function runtime_entry_points(label: string, exports: unknown): string[] {
  if (exports === null || typeof exports !== "object") {
    throw new Error(`${label} has no exports map`);
  }
  const entries: string[] = [];
  for (const [subpath, target] of Object.entries(exports)) {
    if (target === null || typeof target !== "object") continue;
    const conditions = target as Readonly<Record<string, unknown>>;
    const entry = conditions.default;
    if (typeof entry !== "string" || !entry.startsWith("./dist/") || !entry.endsWith(".js")) {
      continue;
    }
    const bundled = entry.replace("./dist/", `./dist/${BUNDLED_DIRECTORY}/`);
    for (const condition of BUNDLED_CONDITIONS) {
      if (conditions[condition] !== bundled) {
        throw new Error(`${label} ${subpath} must resolve "${condition}" to ${bundled}`);
      }
    }
    entries.push(entry);
  }
  return entries;
}

function static_closure(start: string, imports_of: (id: string) => readonly string[]): Set<string> {
  const reached = new Set<string>();
  const pending = [start];
  for (let id = pending.pop(); id !== undefined; id = pending.pop()) {
    if (reached.has(id)) continue;
    reached.add(id);
    pending.push(...imports_of(id));
  }
  return reached;
}

/**
 * The bundle's contract with the per-module files, checked on the output.
 *
 * - **No entry point loads more at startup.** Each entry point's chunk, with
 *   the chunks it imports statically, holds only modules that the per-module
 *   entry loads statically too: what it loads with `import()` stays lazy.
 * - **Relative URLs still resolve.** A module that resolves a URL against
 *   `import.meta.url` (core's default Worker) must stay in its own directory.
 */
function bundle_contract(dist: string, problems: string[]): Plugin {
  const name_of = (id: string): string => relative(dist, id).split(sep).join("/");
  return {
    name: "sheetwrite-bundle-contract",
    generateBundle(_options, bundle) {
      const chunks = Object.values(bundle).filter(
        (output): output is OutputChunk => output.type === "chunk",
      );
      const chunk_by_file = new Map(chunks.map((chunk) => [chunk.fileName, chunk]));
      const module_imports = (id: string): readonly string[] =>
        this.getModuleInfo(id)?.importedIds ?? [];
      const chunk_imports = (file: string): readonly string[] =>
        chunk_by_file.get(file)?.imports ?? [];

      for (const chunk of chunks) {
        if (chunk.isEntry && chunk.facadeModuleId !== null) {
          const unbundled = static_closure(chunk.facadeModuleId, module_imports);
          for (const file of static_closure(chunk.fileName, chunk_imports)) {
            for (const id of chunk_by_file.get(file)?.moduleIds ?? []) {
              // `\0`-prefixed ids are Rolldown's own helpers, such as its namespace runtime.
              if (unbundled.has(id) || id.startsWith("\0")) continue;
              problems.push(
                `${chunk.fileName} loads ${name_of(id)} at startup (in ${file}); ${name_of(chunk.facadeModuleId)} does not`,
              );
            }
          }
        }
        for (const id of chunk.moduleIds) {
          if (
            this.getModuleInfo(id)?.code?.includes("import.meta.url") === true &&
            dirname(name_of(id)) !== dirname(chunk.fileName)
          ) {
            problems.push(
              `${name_of(id)} resolves URLs against import.meta.url but moved to ${chunk.fileName}`,
            );
          }
        }
      }
    },
  };
}

/** Write `dist/bundled/`: the package's entry points and their shared chunks, bundled. */
export async function bundleBuiltJavaScript(packageRoot: string): Promise<void> {
  const manifest = await readJson<BundledManifest>(resolve(packageRoot, "package.json"));
  const label = manifest.name ?? packageRoot;
  const dist = resolve(packageRoot, "dist");
  const entries = runtime_entry_points(label, manifest.exports);
  if (entries.length === 0) throw new Error(`${label} has no JavaScript entry points`);

  // Dependencies resolve in the consumer's install, as they do from the per-module files.
  const dependencies = Object.keys({ ...manifest.dependencies, ...manifest.peerDependencies });
  const problems: string[] = [];
  const bundle = await rolldown({
    input: Object.fromEntries(
      entries.map((entry) => {
        const path = resolve(packageRoot, entry);
        return [relative(dist, path).replace(/\.js$/, "").split(sep).join("/"), path];
      }),
    ),
    platform: "neutral",
    resolve: { alias: bundled_imports(label, packageRoot, manifest.imports) },
    external: (specifier) =>
      specifier.startsWith("node:") ||
      dependencies.some((name) => specifier === name || specifier.startsWith(`${name}/`)),
    // Each entry point keeps exactly the exports it had.
    preserveEntrySignatures: "strict",
    plugins: [bundle_contract(dist, problems)],
    onLog: (_level, log) => {
      // The shell loads its ribbon and toolbar on demand and also re-exports
      // them, so `import()` cannot split them from the shell's entry: the
      // per-module entry loads them at startup too.
      if (log.code !== "INEFFECTIVE_DYNAMIC_IMPORT") problems.push(log.message);
    },
  });
  const staging = await mkdtemp(join(tmpdir(), "sheetwrite-bundle-"));
  try {
    await bundle.write({
      dir: staging,
      format: "es",
      entryFileNames: "[name].js",
      chunkFileNames: (chunk) =>
        chunk.isDynamicEntry && chunk.facadeModuleId !== undefined
          ? relative(dist, chunk.facadeModuleId).split(sep).join("/")
          : "[name]-[hash].js",
      // Chunks import each other's bindings by their own names.
      minifyInternalExports: false,
    });
    await bundle.close();
    if (problems.length > 0) {
      throw new Error(`Bundling ${label} failed its contract:\n  ${problems.join("\n  ")}`);
    }

    const output = join(dist, BUNDLED_DIRECTORY);
    await rm(output, { force: true, recursive: true });
    await cp(staging, output, { recursive: true });
  } finally {
    await rm(staging, { force: true, recursive: true });
  }
}

if (import.meta.main) {
  const package_root = process.argv[2];
  if (package_root === undefined) throw new Error("Expected a package directory");

  await bundleBuiltJavaScript(package_root);
}
