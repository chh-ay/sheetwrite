import { createHash } from "node:crypto";
import { readdir, readFile } from "node:fs/promises";
import { join } from "node:path";

import { repositorySourceUrl } from "../docs/src/lib/repository.js";
import {
  buildCompatibilityResults,
  type CompatibilityResults,
} from "../docs/src/showcases/compatibility-results.js";
import {
  COMPATIBILITY_FIXTURES,
  COMPATIBILITY_INVENTORY,
  type CompatibilityFixture,
  type CompatibilityRecord,
} from "../docs/src/showcases/compatibility.js";
import { STORE_MEMORY_PROTOCOL_VERSION } from "../packages/core/src/resource-accounting.js";
import { compareReviewedObservation } from "./conformance/compare.js";
import { loadCorpus } from "./conformance/corpus.js";
import { generateConformanceEvidence, readFormulaInventory } from "./conformance/generate.js";
import { runOffline } from "./conformance/offline.js";
import type { ConformanceCorpus } from "./conformance/types.js";
import { repositoryRoot } from "./docs-shared.js";
import { html } from "./evidence-format.js";

let compatibility_results_promise: Promise<CompatibilityResults> | undefined;
let corpus_promise: Promise<ConformanceCorpus> | undefined;

const CONFORMANCE_PATHS = {
  inventory: join(repositoryRoot, "test/conformance/formula-contract.inventory.json"),
  captures: join(repositoryRoot, "scripts/conformance/captures"),
};

/** The compatibility test set with its captured observations, loaded once per run. */
export function conformanceCorpus(): Promise<ConformanceCorpus> {
  corpus_promise ??= loadCorpus(undefined, CONFORMANCE_PATHS);
  return corpus_promise;
}

/** The version of the packages; the release group keeps every package at the same one. */
async function sheetwrite_version(): Promise<string> {
  const package_json: unknown = JSON.parse(
    await readFile(join(repositoryRoot, "packages/core/package.json"), "utf8"),
  );
  if (
    typeof package_json === "object" &&
    package_json !== null &&
    "version" in package_json &&
    typeof package_json.version === "string"
  ) {
    return package_json.version;
  }
  throw new Error("packages/core/package.json has no version");
}

export function compatibilityResults(): Promise<CompatibilityResults> {
  compatibility_results_promise ??= (async () => {
    const [corpus, inventory, library_version] = await Promise.all([
      conformanceCorpus(),
      readFormulaInventory(CONFORMANCE_PATHS.inventory),
      sheetwrite_version(),
    ]);
    const { manifest } = generateConformanceEvidence(inventory);
    const offline = await runOffline(corpus, CONFORMANCE_PATHS);
    return buildCompatibilityResults({
      corpus,
      manifest,
      offline,
      libraryVersion: library_version,
      compareObservation: compareReviewedObservation,
    });
  })();
  return compatibility_results_promise;
}

/** A fixture as the page shows it: every fixture names its producer's version. */
export type PublishedCompatibilityFixture = CompatibilityFixture & {
  readonly producerVersion: string;
};

/**
 * The fixtures with Sheetwrite's own ones at the package version being built
 * and the store-memory protocol it speaks, read from their sources so the page
 * cannot name an old release.
 */
export async function publishedCompatibilityFixtures(
  fixtures: readonly CompatibilityFixture[] = COMPATIBILITY_FIXTURES,
): Promise<PublishedCompatibilityFixture[]> {
  const current = `${await sheetwrite_version()} protocol ${STORE_MEMORY_PROTOCOL_VERSION}`;
  return fixtures.map((fixture) => ({
    ...fixture,
    producerVersion: fixture.producerVersion ?? current,
  }));
}

const WARNING_CODE = /\bcode: "([a-z-]+)"/gu;

/**
 * The warning codes `@sheetwrite/xlsx` can emit: each `code: "…"` literal in
 * its source, where every warning is built.
 */
export async function emittedXlsxWarningCodes(root: string = repositoryRoot): Promise<Set<string>> {
  const directory = join(root, "packages/xlsx/src");
  const names = (await readdir(directory)).filter((name) => name.endsWith(".ts"));
  const sources = await Promise.all(names.map((name) => readFile(join(directory, name), "utf8")));
  const codes = new Set<string>();
  for (const source of sources) {
    for (const match of source.matchAll(WARNING_CODE)) {
      const code = match[1];
      if (code) codes.add(code);
    }
  }
  return codes;
}

function compatibility_cell(value: string): string {
  return value.replaceAll("|", "\\|").replaceAll("\n", " ").trim();
}

function compatibility_source(source: string): string {
  return source.startsWith("https://")
    ? `[spec/source](${source})`
    : `[checked source file](${repositorySourceUrl(source)})`;
}

export function publicCompatibilitySource(source: string): string {
  return source.startsWith("https://") ? source : "/docs/reference/compatibility-results/#sources";
}

export function renderCompatibilityResults(
  fixtures: readonly PublishedCompatibilityFixture[],
  records: readonly CompatibilityRecord[] = COMPATIBILITY_INVENTORY,
): string {
  const lines = [
    "---",
    'title: "Detailed compatibility results"',
    'description: "Checked formula, workbook, clipboard, and XLSX examples with exact sources and limits."',
    "---",
    "",
    "This page is generated from checked examples and evidence records. It states only what each named result proves; it is not a percentage or a blanket Excel, Google Sheets, LibreOffice, or OpenFormula compatibility claim.",
    "",
    "Result labels distinguish **evaluated** formulas or structures, **preserved** source or metadata, deliberately **flattened** interchange, explicit **warning** boundaries, and **unsupported** behavior.",
    "",
    '<section class="compat-results" aria-label="Checked compatibility results">',
    ...records.flatMap((record) => {
      const evidence = `${record.fixtureIds.length} checked evidence ${record.fixtureIds.length === 1 ? "record" : "records"}`;
      return [
        '<details class="compat-result">',
        '<summary class="compat-result__summary">',
        `<span class="compat-result__title">${html(record.label)}</span>`,
        '<span class="compat-result__meta">',
        `<code>${html(record.area)}</code>`,
        `<code>${html(record.dialect)}</code>`,
        `<span data-status="${record.status}">${record.status}</span>`,
        "</span>",
        '<svg class="compat-result__fold" viewBox="0 0 16 16" aria-hidden="true"><path d="m4 6 4 4 4-4"/></svg>',
        "</summary>",
        '<div class="compat-result__body">',
        "<dl>",
        `<div><dt>Result</dt><dd>${html(record.resultMode)}</dd></div>`,
        `<div><dt>Import</dt><dd>${html(record.importBehavior)}</dd></div>`,
        `<div><dt>Export</dt><dd>${html(record.exportBehavior)}</dd></div>`,
        `<div><dt>Known boundary</dt><dd>${html(record.divergence)}</dd></div>`,
        `<div><dt>Evidence</dt><dd>${evidence}</dd></div>`,
        "</dl>",
        `<a href="/showcases/interoperability/?compatibility=${encodeURIComponent(record.id)}">Open the checked interactive result</a>`,
        "</div>",
        "</details>",
      ];
    }),
    "</section>",
    "",
    "## Warning boundaries",
    "",
    "| Feature | Warning code | Meaning |",
    "| --- | --- | --- |",
    ...records
      .filter((record) => record.warningCode !== null)
      .map(
        (record) =>
          `| ${compatibility_cell(record.label)} | \`${record.warningCode}\` | ${compatibility_cell(record.semantics)} |`,
      ),
    "",
    "<details>",
    "<summary>Technical evidence file details and checksums</summary>",
    "",
    '<div class="compat-evidence-files">',
    ...fixtures.flatMap((fixture) => [
      '<article class="compat-evidence-file">',
      "<header>",
      `<code>${html(fixture.id)}</code>`,
      `<span>${html(fixture.kind)}</span>`,
      "</header>",
      `<p>${html(`${fixture.producer} ${fixture.producerVersion}`)}</p>`,
      "<dl>",
      `<div><dt>Source</dt><dd>${html(fixture.provenance)}</dd></div>`,
      `<div><dt>SHA-256</dt><dd><code>${fixture.sha256 ? html(fixture.sha256) : "source-controlled test or manifest"}</code></dd></div>`,
      `<div><dt>Checked result</dt><dd>${html(fixture.expected.join("; "))}</dd></div>`,
      `<div><dt>Warnings</dt><dd>${html(fixture.expectedWarnings.join("; ") || "none")}</dd></div>`,
      "</dl>",
      "</article>",
    ]),
    "</div>",
    "",
    "</details>",
    "",
    "## Exact sources",
    "",
    ...records.map(
      (record) => `- ${compatibility_cell(record.label)}: ${compatibility_source(record.source)}`,
    ),
    "",
  ];
  return `${lines.join("\n").trimEnd()}\n`;
}

export async function collectCompatibilityDigestIssues(
  root: string = repositoryRoot,
  fixtures: readonly CompatibilityFixture[] = COMPATIBILITY_FIXTURES,
): Promise<string[]> {
  const issues: string[] = [];
  for (const fixture of fixtures) {
    if (!fixture.sha256) continue;
    try {
      const bytes = await readFile(join(root, fixture.path));
      const actual = createHash("sha256").update(bytes).digest("hex");
      if (actual !== fixture.sha256) {
        issues.push(
          `compatibility fixture digest mismatch: ${fixture.id} expected=${fixture.sha256} actual=${actual}`,
        );
      }
    } catch {
      issues.push(`missing compatibility fixture for digest: ${fixture.path}`);
    }
  }
  return issues;
}
