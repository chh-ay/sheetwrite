// The CI gate over a sweep's logs (README.md here): fails on a finding, a
// failed step or a state not reached that `known-findings.json` does not
// list, and names the listed entries no run found any more, so the file
// shrinks as faults are fixed.
// Usage: node scripts/ui-sweep/gate.mjs [states|checks]…
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { OUT } from "./common.mjs";

/** A step that failed or did not reach its state is listed under this check name. */
const NOT_REACHED = "not-reached";
/** An entry's `where` that matches every page and state. */
const EVERYWHERE = "*";
/**
 * An entry's `element` ending in this matches every element that starts with
 * the rest: a label that names a platform's keys (⌘ or Ctrl) differs by machine.
 */
const ANY_REST = "*";

const known = JSON.parse(
  readFileSync(fileURLToPath(new URL("known-findings.json", import.meta.url)), "utf8"),
);
const phases = process.argv.slice(2);

/** Where a record was taken: the page's address, or the flow and its state. */
const where_of = (entry) => entry.path ?? `${entry.surface}/${entry.state}`;
const key_of = (where, check, element) => `${where}\t${check}\t${element}`;

const known_keys = new Map(
  known.map((entry) => [key_of(entry.where, entry.check, entry.element), entry]),
);
const prefix_entries = known.filter((entry) => entry.element.endsWith(ANY_REST));
/** The key of the listed entry that covers a fault, or undefined. */
const known_key = (where, check, element) => {
  for (const place of [where, EVERYWHERE]) {
    const key = key_of(place, check, element);
    if (known_keys.has(key)) return key;
  }
  const entry = prefix_entries.find(
    (candidate) =>
      (candidate.where === where || candidate.where === EVERYWHERE) &&
      candidate.check === check &&
      element.startsWith(candidate.element.slice(0, -ANY_REST.length)),
  );
  return entry && key_of(entry.where, entry.check, entry.element);
};
const seen_keys = new Set();
const seen_wheres = new Set();
const unknown = new Map();

for (const phase of phases.length ? phases : ["states", "checks"]) {
  const file = join(OUT, `${phase}.jsonl`);
  if (!existsSync(file)) throw new Error(`no ${phase} log at ${file}: run the phase first`);
  const entries = readFileSync(file, "utf8")
    .split("\n")
    .filter(Boolean)
    .map((line) => JSON.parse(line));
  for (const entry of entries) {
    const where = where_of(entry);
    seen_wheres.add(where);
    const faults = (entry.findings ?? []).map((finding) => ({
      check: finding.check,
      element: finding.element,
      detail: finding.detail,
    }));
    if (entry.status !== "ok" || entry.reached === false)
      faults.push({
        check: NOT_REACHED,
        element: "",
        detail: entry.error ?? entry.reach_error,
        shown: entry.shown,
      });
    for (const fault of faults) {
      const listed = known_key(where, fault.check, fault.element);
      if (listed) {
        seen_keys.add(listed);
        continue;
      }
      const key = key_of(where, fault.check, fault.element);
      const combinations = unknown.get(key) ?? { fault, where, at: [] };
      combinations.at.push(`${entry.engine} ${entry.width} ${entry.theme}`);
      unknown.set(key, combinations);
    }
  }
}

// A shard sees only its own widths, so a listed entry this run did not find
// is reported, never failed.
const stale = [...known_keys].filter(
  ([key, entry]) =>
    (entry.where === EVERYWHERE || seen_wheres.has(entry.where)) && !seen_keys.has(key),
);
for (const [, entry] of stale)
  process.stdout.write(
    `not found, remove from known-findings.json once no width finds it: ${entry.where} | ${entry.check} | ${entry.element}\n`,
  );
// In GitHub Actions each new finding is also an error annotation, so the
// run's summary names it.
const annotate = process.env.GITHUB_ACTIONS === "true";
for (const { fault, where, at } of unknown.values()) {
  const line = `${where} | ${fault.check} | ${fault.element} | ${fault.detail ?? ""} (${at.join(", ")})`;
  process.stdout.write(`new finding: ${line}\n`);
  if (fault.shown) process.stdout.write(`  the page showed: ${JSON.stringify(fault.shown)}\n`);
  if (annotate)
    process.stdout.write(
      `::error title=UI Sweep new finding::${line.replaceAll("%", "%25").replaceAll("\n", "%0A")}\n`,
    );
}
process.stdout.write(`${unknown.size} new, ${stale.length} listed but not found\n`);
if (unknown.size > 0) process.exitCode = 1;
