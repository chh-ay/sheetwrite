import { readFile, writeFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";

/**
 * The TypeScript file-size ratchet, the twin of the Rust one in
 * `scripts/rust-lint.ts`: a source file under `packages/*\/src` has at most
 * FILE_LINES_CAP lines. The files that were over it when the rule came in are
 * listed in `ts-file-size-ceilings.json` under `ceilings`, with their size
 * rounded up to the next CEILING_STEP lines, so that a few lines need no entry.
 * The list never gains a file. Tests, declaration files and files a
 * script writes (`src/generated`) are not counted.
 *
 * A listed file may grow past its ceiling only with an entry in `raises`
 * (the file, its new ceiling and a one-line reason), which the pull request
 * states and the lead approves, as for the delivery-size budgets. Pull
 * requests never edit `ceilings`.
 *
 *   bun scripts/check-ts-file-size.ts            fail on a file over its ceiling
 *   bun scripts/check-ts-file-size.ts --update   set each ceiling from today's size
 *                                                and clear the raises
 *
 * One `--update` after each merge batch records the lower ceilings and folds
 * the raises in, as for the Rust baseline.
 */

const ROOT = fileURLToPath(new URL("../", import.meta.url));
const CEILINGS_PATH = fileURLToPath(new URL("./ts-file-size-ceilings.json", import.meta.url));
/** A source file's hard cap, the Rust cap for a source file. */
const FILE_LINES_CAP = 1_500;
const CEILING_STEP = 100;
const SOURCES = new Bun.Glob("packages/*/src/**/*.{ts,tsx}");
const NOT_COUNTED = /\.test\.tsx?$|\.d\.ts$|\/src\/generated\//;

interface Raise {
  readonly file: string;
  readonly lines: number;
  readonly reason: string;
}

interface CeilingsFile {
  readonly ceilings: Readonly<Record<string, number>>;
  readonly raises: readonly Raise[];
}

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

/** A raise that names no listed file, lowers nothing or gives no reason. */
function raise_problem(raise: Raise, ceilings: CeilingsFile["ceilings"]): string | undefined {
  const ceiling = ceilings[raise.file];
  if (ceiling === undefined) return `${raise.file}: a raise needs a listed file`;
  if (!(raise.lines > ceiling))
    return `${raise.file}: a raise must be above its ceiling ${ceiling}`;
  if (typeof raise.reason !== "string" || raise.reason.trim() === "") {
    return `${raise.file}: a raise needs a reason`;
  }
  return undefined;
}

const update = process.argv.includes("--update");
const { ceilings, raises } = JSON.parse(await readFile(CEILINGS_PATH, "utf8")) as CeilingsFile;
const sizes = await oversized_files();

const allowed: Record<string, number> = { ...ceilings };
const broken = raises.flatMap((raise) => {
  const problem = raise_problem(raise, ceilings);
  if (problem === undefined) allowed[raise.file] = raise.lines;
  return problem === undefined ? [] : [problem];
});
for (const [path, lines] of Object.entries(sizes)) {
  const ceiling = allowed[path];
  if (ceiling === undefined) broken.push(`${path}: ${lines} lines, over the ${FILE_LINES_CAP} cap`);
  else if (lines > ceiling) {
    broken.push(
      `${path}: ${lines} lines, over its ceiling of ${ceiling}; split it, or add a raise`,
    );
  }
}
if (broken.length > 0) {
  console.error(`TypeScript file size:\n  ${broken.join("\n  ")}`);
  process.exit(1);
}

const measured: Record<string, number> = Object.fromEntries(
  Object.keys(ceilings)
    .sort()
    .flatMap((path) => {
      const lines = sizes[path];
      if (lines === undefined) return [];
      return [[path, Math.ceil(lines / CEILING_STEP) * CEILING_STEP] as const];
    }),
);
const stale = Object.entries(ceilings).flatMap(([path, ceiling]) =>
  measured[path] === ceiling ? [] : [`${path}: ${ceiling} -> ${measured[path] ?? "under the cap"}`],
);
if (stale.length > 0 || raises.length > 0) {
  if (update) {
    const updated: CeilingsFile = { ceilings: measured, raises: [] };
    await writeFile(CEILINGS_PATH, `${JSON.stringify(updated, null, 2)}\n`);
  } else if (stale.length > 0) {
    console.warn(
      `Ceilings that differ from today's size; \`--update\` records it:\n  ${stale.join("\n  ")}`,
    );
  }
}
