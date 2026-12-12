import { readFile, writeFile } from "node:fs/promises";
import { dirname, join, relative, sep } from "node:path";

/**
 * Generates `packages/core/styles.css`, the file `@sheetwrite/core/styles.css` names:
 * `styles/index.css` with every part inlined in its order, so the result has
 * no `@import`. A constructed stylesheet rejects `@import`, and a CSS module
 * script (`import sheet from "@sheetwrite/core/styles.css" with { type: "css" }`)
 * is one, so only a flat file adopts into a shadow root. Bundlers and `<link>`
 * load the same rules in the same order as before, in one request. A relative
 * `url()` is rewritten to resolve from the output file, so the icon sheet still
 * loads from `styles/icons.svg`.
 *
 *   bun scripts/flatten-styles.ts          write packages/core/styles.css
 *   bun scripts/flatten-styles.ts --check  fail when it is stale
 *
 * The file is committed, so every workspace flow that imports the package path
 * (the docs dev server, browser tests, benches) works without a build.
 */

const RELATIVE_IMPORT = /@import "(\.\/[a-z/-]+\.css)";/g;
const RELATIVE_URL = /url\("\.\/([^"]+)"\)/g;

/** `path` with its relative `@import`s inlined; relative `url()`s resolve from `out_dir`. */
export async function inlineCssImports(path: string, outDir = dirname(path)): Promise<string> {
  const css = await readFile(path, "utf8");
  const to_dir = relative(outDir, dirname(path)).split(sep).join("/");
  const from_out = to_dir === "" ? "." : to_dir.startsWith("..") ? to_dir : `./${to_dir}`;
  const rebased =
    from_out === "." ? css : css.replace(RELATIVE_URL, (_, file) => `url("${from_out}/${file}")`);
  const imports = [...rebased.matchAll(RELATIVE_IMPORT)];
  const inlined = await Promise.all(
    imports.map((match) => inlineCssImports(join(dirname(path), match[1] ?? ""), outDir)),
  );
  return imports.reduce(
    (result, match, index) => result.replace(match[0], inlined[index] ?? ""),
    rebased,
  );
}

if (import.meta.main) {
  const core = join(import.meta.dirname, "../packages/core");
  const output = join(core, "styles.css");
  const inlined = await inlineCssImports(join(core, "styles/index.css"), core);
  const left = /@import\b.*/.exec(inlined);
  if (left !== null)
    throw new Error(`styles/index.css keeps an import it cannot inline: ${left[0]}`);
  // Formatted as `bun fmt` leaves it, so the formatter and this check agree.
  const formatted = Bun.spawnSync(["bun", "fmt", `--stdin-filepath=${output}`], {
    stdin: new TextEncoder().encode(inlined),
    stdout: "pipe",
    stderr: "pipe",
  });
  if (formatted.exitCode !== 0) throw new Error(`bun fmt failed: ${formatted.stderr.toString()}`);
  const css = formatted.stdout.toString();
  if (!process.argv.includes("--check")) await writeFile(output, css);
  else if ((await readFile(output, "utf8").catch(() => "")) !== css) {
    console.error("Stale stylesheet: packages/core/styles.css");
    console.error("Run: bun run styles:generate");
    process.exit(1);
  }
}
