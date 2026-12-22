import { mkdir } from "node:fs/promises";
import { availableParallelism } from "node:os";
import { join, resolve } from "node:path";
import { parseArgs } from "node:util";

import { engineFingerprint } from "./engine-compare/fingerprint.js";
import { inputHashes, readRecordings, type RecordedRow } from "./engine-compare/recordings.js";
import {
  isWorse,
  OUTCOMES,
  type RowScore,
  SCORE_RULES,
  scoreBuild,
} from "./engine-compare/score.js";

/**
 * Scores a build of the engine against recorded Excel results: formulas and
 * edits, for each function how many are identical, within rounding or
 * different.
 *
 *   bun scripts/excel-score.ts <recordings> <build> [<changed build>] [options]
 *
 * `recordings` is a folder of JSON files; subfolders are not read. A build is
 * a `packages/wasm` folder with a built `pkg`. With two builds the report
 * lists the rows that the second makes better and worse, and the command
 * exits 1 when there is a worse one.
 *
 *   --jobs <n>           processes (default half the CPU threads)
 *   --timeout <seconds>  a case that takes longer hangs (default 20)
 *   --known <score.json> the scores of an earlier run, taken over for a build
 *                        with the same engine; rows recorded since are scored
 *   --out <folder>       where score.md and score.json go
 */
const { values: options, positionals } = parseArgs({
  allowPositionals: true,
  options: {
    jobs: { type: "string", default: String(Math.max(1, Math.floor(availableParallelism() / 2))) },
    timeout: { type: "string", default: "20" },
    known: { type: "string" },
    out: { type: "string", default: "test-results/excel-score" },
  },
});
const EXCEL_CELLS_SHOWN = 12;
const [recordings, ...builds] = positionals;
if (recordings === undefined || builds.length < 1 || builds.length > 2) {
  throw new Error("usage: bun scripts/excel-score.ts <recordings> <build> [<changed build>]");
}

/** What score.json holds: each row with its score by every engine, in the order of `engines`. */
interface ScoreFile {
  /** The version of the rules the scores were made with. */
  rules: number;
  engines: string[];
  rows: {
    id: string;
    subject: string;
    text: string;
    excel: string;
    /** A hash of the cells and steps entered before it. */
    input: string;
    scores: RowScore[];
  }[];
}

const { cases, skipped } = await readRecordings(resolve(recordings));
const rows = cases.flatMap((made) => made.rows);
const inputs = inputHashes(cases);
const known: ScoreFile = options.known
  ? await Bun.file(options.known).json()
  : { rules: SCORE_RULES, engines: [], rows: [] };

if (known.rules !== SCORE_RULES) {
  console.log("The known scores were made with other rules, so every row is scored again.");
  known.engines = [];
}

/** The known scores of the engine with this fingerprint, for the rows that are still the same. */
function known_scores(fingerprint: string): Map<string, RowScore> {
  const at = known.engines.indexOf(fingerprint);
  const current = new Map(rows.map((row) => [row.id, `${inputs.get(row.id)} ${excel_shown(row)}`]));

  return new Map(
    known.rows.flatMap(({ id, input, excel, scores }) => {
      const score = scores[at];
      return score && current.get(id) === `${input} ${excel}` ? [[id, score] as const] : [];
    }),
  );
}
const scored: { fingerprint: string; scores: Map<string, RowScore> }[] = [];
for (const build of builds) {
  const directory = resolve(build);
  const fingerprint = await engineFingerprint(directory);
  const taken = known_scores(fingerprint);
  const left = cases.filter((made) => made.rows.some(({ id }) => !taken.has(id)));
  const made = await scoreBuild(
    directory,
    left,
    Number(options.jobs),
    Number(options.timeout) * 1_000,
  );

  scored.push({ fingerprint, scores: new Map([...taken, ...made]) });
}

function table(scores: ReadonlyMap<string, RowScore>): string[] {
  const subjects = new Map<string, number[]>();
  for (const { id, subject } of rows) {
    const score = scores.get(id);
    if (!score) throw new Error(`${id} was not scored`);

    for (const key of ["All", subject]) {
      const counts = subjects.get(key) ?? OUTCOMES.map(() => 0);
      const at = OUTCOMES.indexOf(score.outcome);
      counts[at] = (counts[at] ?? 0) + 1;
      subjects.set(key, counts);
    }
  }

  const worst_first = [...subjects].sort(
    ([a, left], [b, right]) =>
      Number(b === "All") - Number(a === "All") ||
      right.slice(2).reduce((sum, count) => sum + count, 0) -
        left.slice(2).reduce((sum, count) => sum + count, 0) ||
      a.localeCompare(b),
  );

  return [
    `| Function or edit | ${OUTCOMES.join(" | ")} |`,
    `| --- |${OUTCOMES.map(() => " ---: |").join("")}`,
    ...worst_first.map(([subject, counts]) => `| ${subject} | ${counts.join(" | ")} |`),
  ];
}

interface Moved {
  row: RecordedRow;
  before: RowScore;
  after: RowScore;
}

function moved_rows(): Record<"worse" | "better" | "changed", Moved[]> {
  const moved = { worse: [] as Moved[], better: [] as Moved[], changed: [] as Moved[] };
  const [first, second] = scored;
  if (!first || !second) return moved;

  for (const row of rows) {
    const before = first.scores.get(row.id);
    const after = second.scores.get(row.id);
    if (!before || !after) continue;
    if (isWorse(after, before)) moved.worse.push({ row, before, after });
    else if (isWorse(before, after)) moved.better.push({ row, before, after });
    else if (before.shown !== after.shown) moved.changed.push({ row, before, after });
  }

  return moved;
}

function shown(score: RowScore): string {
  const distance = score.distance > 0 ? ` (${score.distance} doubles away)` : "";
  return `${score.outcome}${distance}${score.shown && `: \`${score.shown}\``}`;
}

function excel_shown(row: RecordedRow): string {
  if (row.refused) return "refused";
  const cells = row.values.flat().slice(0, EXCEL_CELLS_SHOWN);

  return (
    cells.map((value) => value ?? "blank").join(" ") + (row.spill ? ` spills ${row.spill}` : "")
  );
}

function moved_lines(title: string, moved: readonly Moved[]): string[] {
  return [
    "",
    `## ${title}: ${moved.length}`,
    "",
    ...moved.flatMap(({ row, before, after }) => [
      `- \`${row.text}\` (${row.id})`,
      `  - Excel: \`${excel_shown(row)}\``,
      `  - before: ${shown(before)}`,
      `  - after: ${shown(after)}`,
    ]),
  ];
}

const { worse, better, changed } = moved_rows();
const report = [
  "# Score against recorded Excel results",
  "",
  `${rows.length} rows scored.`,
  ...Object.entries(skipped).map(([reason, count]) => `Not scored, ${reason}: ${count}.`),
  ...(scored.length === 2
    ? [
        ...moved_lines("Worse", worse),
        ...moved_lines("Better", better),
        ...moved_lines("Changed, but as far from Excel as before", changed),
      ]
    : []),
  ...scored.flatMap(({ fingerprint, scores }) => [
    "",
    `## Engine ${fingerprint}`,
    "",
    ...table(scores),
  ]),
  "",
];
await mkdir(options.out, { recursive: true });
await Bun.write(join(options.out, "score.md"), report.join("\n"));
const file: ScoreFile = {
  rules: SCORE_RULES,
  engines: scored.map(({ fingerprint }) => fingerprint),
  rows: rows.map((row) => ({
    id: row.id,
    subject: row.subject,
    text: row.text,
    excel: excel_shown(row),
    input: inputs.get(row.id) ?? "",
    scores: scored.flatMap(({ scores }) => scores.get(row.id) ?? []),
  })),
};
await Bun.write(join(options.out, "score.json"), JSON.stringify(file));
for (const { fingerprint, scores } of scored) {
  const [, , all] = table(scores);
  console.log(`engine ${fingerprint}: ${all}`);
}
console.log(
  `${rows.length} rows, ${Object.values(skipped).reduce((sum, count) => sum + count, 0)} not scored. ` +
    (scored.length === 2
      ? `${worse.length} worse, ${better.length} better, ${changed.length} changed. `
      : "") +
    `See ${join(options.out, "score.md")}.`,
);
process.exitCode = worse.length > 0 ? 1 : 0;
