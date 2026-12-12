import { readFile, writeFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";

/**
 * The TypeScript file-size ratchet, the twin of the Rust one in
 * `scripts/rust-lint.ts`: a source file under `packages/*\/src` has at most
 * FILE_LINES_CAP lines. The files that were over it when the rule came in are
 * listed in `ts-file-size-ceilings.json` with their size then; a listed file
 * may shrink, never grow, and the list never gains a file. Tests and
 * declaration files are not counted.
 *
 *   bun scripts/check-ts-file-size.ts            fail on a file over its ceiling
 *   bun scripts/check-ts-file-size.ts --update   lower the ceilings to today's sizes
 *
 * A pull request that shrinks a listed file leaves the list alone, so two of
 * them never conflict in it; one `--update` after each merge batch records
 * the lower ceilings, as for the Rust baseline.
 */

const ROOT = fileURLToPath(new URL("../", import.meta.url));
const CEILINGS_PATH = fileURLToPath(new URL("./ts-file-size-ceilings.json", import.meta.url));
/** A source file's hard cap, the Rust cap for a source file. */
const FILE_LINES_CAP = 1_500;
const SOURCES = new Bun.Glob("packages/*/src/**/*.{ts,tsx}");
const NOT_COUNTED = /\.test\.tsx?$|\.d\.ts$/;

/** Each counted source file over the cap, with its line count. */
async function oversized_files(): Promise<Record<string, number>> {
  const sizes: Record<string, number> = {};
  for await (const path of SOURCES.scan({ cwd: ROOT })) {
    if (NOT_COUNTED.test(path)) continue;
    const text = await readFile(`${ROOT}${path}`, "utf8");
    const lines = text.split("\n").length - (text.endsWith("\n") ? 1 : 0);
    if (lines > FILE_LINES_CAP) sizes[path] = lines;
  }
  return sizes;
}

const update = process.argv.includes("--update");
const ceilings = JSON.parse(await readFile(CEILINGS_PATH, "utf8")) as Record<string, number>;
const sizes = await oversized_files();

const broken = Object.entries(sizes).flatMap(([path, lines]) => {
  const ceiling = ceilings[path];
  if (ceiling === undefined) return [`${path}: ${lines} lines, over the ${FILE_LINES_CAP} cap`];
  return lines > ceiling ? [`${path}: ${lines} lines, over its ceiling of ${ceiling}`] : [];
});
if (broken.length > 0) {
  console.error(
    `TypeScript file size (split the file, or move code out of it):\n  ${broken.join("\n  ")}`,
  );
  process.exit(1);
}

const lowered = Object.fromEntries(
  Object.keys(ceilings)
    .filter((path) => sizes[path] !== undefined)
    .sort()
    .map((path) => [path, sizes[path]]),
);
const stale = Object.entries(ceilings).flatMap(([path, ceiling]) =>
  lowered[path] === ceiling ? [] : [`${path}: ${ceiling} -> ${lowered[path] ?? "under the cap"}`],
);
if (stale.length > 0) {
  if (update) {
    await writeFile(CEILINGS_PATH, `${JSON.stringify(lowered, null, 2)}\n`);
  } else {
    console.warn(`Files under their ceiling; \`--update\` lowers it:\n  ${stale.join("\n  ")}`);
  }
}
