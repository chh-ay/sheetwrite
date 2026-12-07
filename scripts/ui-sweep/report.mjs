// Summarises a sweep's JSONL logs: captures, failures, errors and findings by
// check, surface and width, with the most frequent elements of each check.
// Usage: node scripts/ui-sweep/report.mjs [pages|states|checks]…
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

import { OUT } from "./common.mjs";

/** How many distinct elements each check lists. */
const TOP_ELEMENTS = 8;

const phases = process.argv.slice(2);
for (const phase of phases.length ? phases : ["pages", "states", "checks"]) {
  const file = join(OUT, `${phase}.jsonl`);
  if (!existsSync(file)) continue;
  const entries = readFileSync(file, "utf8")
    .split("\n")
    .filter(Boolean)
    .map((line) => JSON.parse(line));

  const failed = entries.filter((entry) => entry.status !== "ok" || entry.reached === false);
  const errors = entries.flatMap((entry) => entry.errors ?? []);
  const wrong_theme = entries.filter(
    (entry) => entry.status === "ok" && entry.theme_applied !== entry.theme,
  );
  process.stdout.write(
    `## ${phase}\n${entries.length} captures, ${failed.length} failed or not reached, ` +
      `${errors.length} console/page/request errors, ${wrong_theme.length} with the wrong theme\n`,
  );
  for (const entry of failed)
    process.stdout.write(
      `  failed: ${entry.engine} ${entry.width} ${entry.theme} ${entry.surface}/${entry.state}: ${entry.error ?? entry.reach_error}\n`,
    );
  for (const error of new Set(errors)) process.stdout.write(`  error: ${error}\n`);

  const by_check = new Map();
  for (const entry of entries) {
    for (const finding of entry.findings ?? []) {
      const key = `${finding.check}\t${entry.surface}\t${entry.width}`;
      by_check.set(key, (by_check.get(key) ?? 0) + 1);
    }
  }
  for (const [key, count] of [...by_check].sort())
    process.stdout.write(`  ${String(count).padStart(6)}  ${key.replaceAll("\t", "  ")}\n`);

  const elements = new Map();
  for (const entry of entries) {
    for (const finding of entry.findings ?? []) {
      const key = `${finding.check} | ${finding.element} | ${finding.detail}`;
      elements.set(key, (elements.get(key) ?? 0) + 1);
    }
  }
  const checks = new Set([...elements.keys()].map((key) => key.split(" | ")[0]));
  for (const check of checks) {
    process.stdout.write(`### ${check}\n`);
    const top = [...elements]
      .filter(([key]) => key.startsWith(`${check} |`))
      .sort((a, b) => b[1] - a[1])
      .slice(0, TOP_ELEMENTS);
    for (const [key, count] of top)
      process.stdout.write(`  ${String(count).padStart(6)}  ${key}\n`);
  }
}
