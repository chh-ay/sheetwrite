import { mkdir, readFile, writeFile } from "node:fs/promises";
import { dirname, join, relative, resolve, sep } from "node:path";

/**
 * Writes `dist/styles.css`, the file `@sheetwrite/core/styles.css` resolves to:
 * the package's `styles.css` (a list of `@import`s of the parts) with every
 * part inlined in its order, so the result has no `@import`. A module or
 * constructed stylesheet drops `@import` rules, so only a flat file works for
 * `import sheet from "@sheetwrite/core/styles.css" with { type: "css" }` and
 * `adoptedStyleSheets`. Bundlers and `<link>` load the same rules in the same
 * order. Relative `url()`s are rewritten to resolve from the output file, so
 * the icon sheet still loads from `styles/icons.svg`.
 *
 *   bun scripts/flatten-styles.ts <package directory>
 */

const RELATIVE_IMPORT = /@import "(\.\/[a-z/-]+\.css)";/g;
const RELATIVE_URL = /url\("\.\/([^"]+)"\)/g;

/** `path` with its relative `@import`s inlined; relative `url()`s resolve from `outDir`. */
export async function inlineCssImports(path: string, outDir = dirname(path)): Promise<string> {
  const css = await readFile(path, "utf8");
  const to_dir = relative(outDir, dirname(path)).split(sep).join("/");
  const rebased =
    to_dir === ""
      ? css
      : css.replace(RELATIVE_URL, (_, file) =>
          to_dir.startsWith("..") ? `url("${to_dir}/${file}")` : `url("./${to_dir}/${file}")`,
        );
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
  const core = resolve(process.argv[2] ?? ".");
  const out_dir = join(core, "dist");
  const css = await inlineCssImports(join(core, "styles.css"), out_dir);
  const left = /@import\b.*/.exec(css);
  if (left !== null) throw new Error(`styles.css keeps an import it cannot inline: ${left[0]}`);
  await mkdir(out_dir, { recursive: true });
  await writeFile(join(out_dir, "styles.css"), css);
}
