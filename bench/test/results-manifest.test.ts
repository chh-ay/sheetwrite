import { expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

import { commandOutput } from "../src/harness.js";

const REPOSITORY_ROOT = resolve(import.meta.dir, "../..");
const RESULTS = "bench/results/";

/** A reader, or a reader with the text it names the entry by when that is not the entry's own name. */
type Reader = string | { readonly reader: string; readonly names: string };

/**
 * `bench/results/manifest.json` maps each tracked results file, or folder
 * (a key that ends in `/`), to the script, test or page that reads it.
 */
const MANIFEST: Readonly<Record<string, Reader>> = JSON.parse(
  readFileSync(resolve(REPOSITORY_ROOT, RESULTS, "manifest.json"), "utf8"),
);

const TRACKED = commandOutput(["git", "ls-files", "--", RESULTS], REPOSITORY_ROOT)
  .split("\n")
  .filter((path) => path !== "")
  .map((path) => path.slice(RESULTS.length));

function entry_of(path: string): string | undefined {
  return Object.keys(MANIFEST).find((entry) =>
    entry.endsWith("/") ? path.startsWith(entry) : path === entry,
  );
}

it("tracks no results file without a reader", () => {
  expect(TRACKED.filter((path) => entry_of(path) === undefined)).toEqual([]);
});

it("lists no reader that has stopped naming its results", () => {
  const stale = Object.entries(MANIFEST).flatMap(([entry, value]) => {
    const reader = typeof value === "string" ? value : value.reader;
    const names = typeof value === "string" ? entry.replace(/\/$/u, "") : value.names;
    const kept = TRACKED.some((path) => entry_of(path) === entry);
    return kept && readFileSync(resolve(REPOSITORY_ROOT, reader), "utf8").includes(names)
      ? []
      : [entry];
  });

  expect(stale).toEqual([]);
});
