import { cp, mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, relative, resolve, sep } from "node:path";

import { type OutputChunk, type Plugin, rolldown } from "rolldown";

import { readJson } from "./script-io.js";

/**
 * Bundles a package's built ES modules: one Rolldown build over every
 * JavaScript entry point of its `exports` map.
 *
 * `tsc` emits one file per source module, and Node and Bun resolve, stat,
 * read and compile each file on import: the file count, not the code, decided
 * how long a fresh `import "@sheetwrite/core"` took. One build over all entry
 * points puts each module in exactly one output file, so entry points share
 * one copy of each module and its state.
 *
 * App bundlers rebundle these files, and they can drop a whole file a page
 * does not use but never split one. So the files follow what a page can need
 * apart: a module shares a chunk only with modules that the same entry points
 * and lazy loads reach, every dynamic import stays a separate file, and a
 * module that bundlers act on at parse time gets a chunk of its own.
 *
 * The output stays readable: not minified, names kept, and each module marked
 * by a `//#region` comment. A lazily loaded chunk keeps its module's path
 * (`panels/sort-panel.js`), so app bundlers' reports still name it.
 */
interface BundledManifest {
  readonly name?: string;
  readonly exports?: unknown;
  readonly dependencies?: Readonly<Record<string, string>>;
  readonly peerDependencies?: Readonly<Record<string, string>>;
}

const BUILT_JAVASCRIPT = "**/*.js";
const BARE_IMPORT = /\bfrom\s*"([^".][^"]*)"/g;

/** Package-relative paths of the JavaScript files the `exports` map publishes. */
function runtime_entry_points(exports: unknown): string[] {
  const entries = new Set<string>();
  const visit = (value: unknown, condition: string | undefined): void => {
    if (typeof value === "string") {
      if (condition !== "types" && value.endsWith(".js")) entries.add(value);
      return;
    }
    if (value === null || typeof value !== "object") return;
    for (const [key, nested] of Object.entries(value)) {
      visit(nested, key.startsWith(".") ? condition : key);
    }
  };
  visit(exports, undefined);
  return [...entries];
}

/**
 * Modules that bundlers act on when they parse the file that holds them, used
 * or not: `new Worker(new URL("./worker.js", import.meta.url))` builds the
 * Worker, and an import of a dependency (the engine's loader and its WASM
 * asset) stays unless the bundler proves every use of it dead.
 */
async function parse_time_modules(
  dist: string,
  files: readonly string[],
  is_dependency: (specifier: string) => boolean,
): Promise<string[]> {
  const modules: string[] = [];
  for (const file of files) {
    const code = await readFile(resolve(dist, file), "utf8");
    const imports_dependency = [...code.matchAll(BARE_IMPORT)].some((match) =>
      is_dependency(match[1] ?? ""),
    );
    if (imports_dependency || code.includes("import.meta.url")) modules.push(resolve(dist, file));
  }
  return modules;
}

/**
 * Gives each of `modules` a chunk of its own, so a page that never needs one
 * does not load it. Each emitted chunk also gets an entry file that only
 * imports the module's chunk; nothing imports that file, so it is dropped.
 */
function own_chunks(modules: readonly string[]): Plugin {
  return {
    name: "sheetwrite-own-chunks",
    buildStart() {
      for (const id of modules) this.emitFile({ type: "chunk", id, preserveSignature: false });
    },
    generateBundle(_options, bundle) {
      for (const [file, output] of Object.entries(bundle)) {
        if (output.type !== "chunk" || output.moduleIds.length > 0) continue;
        if (output.facadeModuleId !== null && modules.includes(output.facadeModuleId)) {
          delete bundle[file];
        }
      }
    },
  };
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
 * The bundle's contract with the unbundled modules, checked on the output.
 *
 * - **Lazy stays lazy.** A module that another module loads with `import()`,
 *   and does not import statically, must not be in a chunk that the
 *   importer's chunk loads statically. That happens when an entry point
 *   re-exports a factory that another of its exports loads on demand: the
 *   entry file imports the factory's chunk, and every page that imports the
 *   entry point loads it at startup.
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
      const chunk_by_module = new Map<string, OutputChunk>();
      for (const chunk of chunks) {
        for (const id of chunk.moduleIds) chunk_by_module.set(id, chunk);
      }
      const module_imports = (id: string): readonly string[] =>
        this.getModuleInfo(id)?.importedIds ?? [];
      const chunk_imports = (file: string): readonly string[] =>
        chunk_by_file.get(file)?.imports ?? [];

      for (const [id, chunk] of chunk_by_module) {
        const info = this.getModuleInfo(id);
        if (info === null) continue;
        const loaded_eagerly = static_closure(chunk.fileName, chunk_imports);
        for (const lazy of info.dynamicallyImportedIds) {
          const lazy_chunk = chunk_by_module.get(lazy);
          if (lazy_chunk === undefined || !loaded_eagerly.has(lazy_chunk.fileName)) continue;
          if (static_closure(id, module_imports).has(lazy)) continue;
          problems.push(
            `${name_of(id)} loads ${name_of(lazy)} on demand, but ${chunk.fileName} loads its chunk ${lazy_chunk.fileName} at startup`,
          );
        }
        if (
          info.code?.includes("import.meta.url") === true &&
          dirname(name_of(id)) !== dirname(chunk.fileName)
        ) {
          problems.push(
            `${name_of(id)} resolves URLs against import.meta.url but moved to ${chunk.fileName}`,
          );
        }
      }
    },
  };
}

/** Replace the package's built `dist/**\/*.js` with its entry points and their shared chunks. */
export async function bundleBuiltJavaScript(packageRoot: string): Promise<void> {
  const manifest = await readJson<BundledManifest>(resolve(packageRoot, "package.json"));
  const label = manifest.name ?? packageRoot;
  const dist = resolve(packageRoot, "dist");
  const entries = runtime_entry_points(manifest.exports);
  if (entries.length === 0) throw new Error(`${label} has no JavaScript entry points`);

  // Dependencies resolve in the consumer's install, as they do from the unbundled files.
  const dependencies = Object.keys({ ...manifest.dependencies, ...manifest.peerDependencies });
  const is_dependency = (specifier: string): boolean =>
    specifier.startsWith("node:") ||
    dependencies.some((name) => specifier === name || specifier.startsWith(`${name}/`));
  const built = await Array.fromAsync(new Bun.Glob(BUILT_JAVASCRIPT).scan({ cwd: dist }));
  const problems: string[] = [];
  const bundle = await rolldown({
    input: Object.fromEntries(
      entries.map((entry) => {
        const path = resolve(packageRoot, entry);
        return [relative(dist, path).replace(/\.js$/, "").split(sep).join("/"), path];
      }),
    ),
    platform: "neutral",
    external: is_dependency,
    // Each entry point keeps exactly the exports it had.
    preserveEntrySignatures: "strict",
    // Rolldown merges a module into the chunk that loads it when that saves a
    // request, so a page would load code that only its lazy chunks use.
    experimental: { chunkOptimization: false },
    plugins: [
      own_chunks(await parse_time_modules(dist, built, is_dependency)),
      bundle_contract(dist, problems),
    ],
    onLog: (_level, log) => {
      problems.push(log.message);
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
      // `tsc` keeps comments so that `/* @__PURE__ */` reaches app bundlers: it lets
      // them drop a module-level constant no code uses. Every other comment goes.
      comments: { legal: true, annotation: true, jsdoc: false },
    });
    await bundle.close();
    if (problems.length > 0) {
      throw new Error(`Bundling ${label} failed its contract:\n  ${problems.join("\n  ")}`);
    }

    await Promise.all(built.map((file) => rm(resolve(dist, file))));
    await cp(staging, dist, { recursive: true });
  } finally {
    await rm(staging, { force: true, recursive: true });
  }
}

if (import.meta.main) {
  const package_root = process.argv[2];
  if (package_root === undefined) throw new Error("Expected a package directory");

  await bundleBuiltJavaScript(package_root);
}
