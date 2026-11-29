import {
  type CompatibilityFixture,
  type CompatibilityRecord,
  PRODUCER_EVIDENCE_WARNING,
  SHEETWRITE_PRODUCER,
} from "./compatibility.js";

const AREAS = new Set([
  "formula",
  "reference",
  "worksheet",
  "view",
  "style",
  "validation",
  "clipboard",
  "xlsx-import",
  "xlsx-export",
]);
const DIALECTS = new Set([
  "shared",
  "excel",
  "google-sheets",
  "openformula",
  "sheetwrite-extension",
]);
const STATUSES = new Set(["supported", "partial", "roundtrip-only", "warning", "unsupported"]);
const RESULT_MODES = new Set(["evaluated", "preserved", "flattened", "warning", "unsupported"]);
const REQUIRED_RESULT_MODE = {
  supported: "evaluated",
  "roundtrip-only": "preserved",
  warning: "warning",
  unsupported: "unsupported",
} as const;
const FIXTURE_KINDS = new Set(["original-test", "independent-xlsx", "spec-xlsx", "manifest"]);
const ID = /^[a-z0-9]+(?:[.-][a-z0-9]+)*$/u;
const SHA256 = /^[a-f0-9]{64}$/u;

function usable_text(value: string): boolean {
  return value.trim().length > 0;
}

function repo_path(path: string): boolean {
  return usable_text(path) && !path.startsWith("/") && !path.includes("..") && !path.includes("\\");
}

/**
 * Shape and consistency problems of the inventory. `protocolVersion` is the
 * current store-memory protocol; a record verified under another one is stale.
 */
export function collectCompatibilityIssues(
  records: readonly CompatibilityRecord[],
  fixtures: readonly CompatibilityFixture[],
  protocolVersion: number,
): string[] {
  const issues: string[] = [];
  if (records.length === 0) issues.push("compatibility inventory is empty");
  if (fixtures.length === 0) issues.push("compatibility fixture inventory is empty");

  const fixture_ids = new Set<string>();
  for (const fixture of fixtures) {
    if (!ID.test(fixture.id)) issues.push(`invalid compatibility fixture id: ${fixture.id}`);
    if (fixture_ids.has(fixture.id))
      issues.push(`duplicate compatibility fixture id: ${fixture.id}`);
    fixture_ids.add(fixture.id);
    if (!FIXTURE_KINDS.has(fixture.kind)) {
      issues.push(`invalid compatibility fixture kind: ${fixture.id}=${fixture.kind}`);
    }
    if (!repo_path(fixture.path)) issues.push(`invalid compatibility fixture path: ${fixture.id}`);
    if (
      !usable_text(fixture.producer) ||
      !usable_text(fixture.license) ||
      !usable_text(fixture.provenance)
    ) {
      issues.push(`incomplete compatibility fixture provenance: ${fixture.id}`);
    }
    // Sheetwrite's own fixtures take the version being built, so none can name an old release.
    if (fixture.producer === SHEETWRITE_PRODUCER) {
      if (fixture.producerVersion !== undefined) {
        issues.push(`Sheetwrite compatibility fixture names a fixed version: ${fixture.id}`);
      }
    } else if (!usable_text(fixture.producerVersion ?? "")) {
      issues.push(`incomplete compatibility fixture provenance: ${fixture.id}`);
    }
    if (fixture.expected.length === 0 || fixture.expected.some((entry) => !usable_text(entry))) {
      issues.push(`compatibility fixture has no expected normalized state: ${fixture.id}`);
    }
    if (
      (fixture.kind === "independent-xlsx" || fixture.kind === "spec-xlsx") &&
      (!fixture.sha256 || !SHA256.test(fixture.sha256))
    ) {
      issues.push(`compatibility fixture has invalid sha256: ${fixture.id}`);
    }
  }

  const record_ids = new Set<string>();
  const used_fixtures = new Set<string>();
  for (const record of records) {
    if (!ID.test(record.id)) issues.push(`invalid compatibility record id: ${record.id}`);
    if (record_ids.has(record.id)) issues.push(`duplicate compatibility record id: ${record.id}`);
    record_ids.add(record.id);
    if (!AREAS.has(record.area))
      issues.push(`invalid compatibility area: ${record.id}=${record.area}`);
    if (!DIALECTS.has(record.dialect)) {
      issues.push(`invalid compatibility dialect: ${record.id}=${record.dialect}`);
    }
    if (!STATUSES.has(record.status)) {
      issues.push(`invalid compatibility status: ${record.id}=${record.status}`);
    }
    if (!RESULT_MODES.has(record.resultMode)) {
      issues.push(`invalid compatibility result mode: ${record.id}=${record.resultMode}`);
    }
    if (record.status !== "partial") {
      const required = REQUIRED_RESULT_MODE[record.status];
      if (record.resultMode !== required) {
        issues.push(
          `inconsistent compatibility status/result mode: ${record.id}=${record.status}/${record.resultMode}`,
        );
      }
    }
    if (
      !usable_text(record.label) ||
      !usable_text(record.semantics) ||
      !usable_text(record.divergence) ||
      !usable_text(record.source) ||
      !usable_text(record.importBehavior) ||
      !usable_text(record.exportBehavior)
    ) {
      issues.push(`incomplete compatibility record boundary: ${record.id}`);
    }
    if (record.evidence.length === 0) {
      issues.push(`compatibility record has no executable evidence: ${record.id}`);
    }
    for (const path of record.evidence) {
      if (!repo_path(path))
        issues.push(`invalid compatibility evidence path: ${record.id}=${path}`);
    }
    if (record.fixtureIds.length === 0) {
      issues.push(`compatibility record has no fixture ids: ${record.id}`);
    }
    for (const fixture_id of record.fixtureIds) {
      used_fixtures.add(fixture_id);
      if (!fixture_ids.has(fixture_id)) {
        issues.push(`unknown compatibility fixture: ${record.id}=${fixture_id}`);
      }
    }
    if (record.resultMode === "warning" && !record.warningCode) {
      issues.push(`warning compatibility result has no warning code: ${record.id}`);
    }
    if (record.lastVerifiedProtocolVersion !== protocolVersion) {
      issues.push(`stale compatibility protocol version: ${record.id}`);
    }
  }

  for (const fixture of fixtures) {
    if (!used_fixtures.has(fixture.id))
      issues.push(`unreferenced compatibility fixture: ${fixture.id}`);
  }
  return issues;
}

export function collectMissingCompatibilityFiles(
  records: readonly CompatibilityRecord[],
  fixtures: readonly CompatibilityFixture[],
  exists: (repoRelativePath: string) => boolean,
): string[] {
  const paths = new Set(fixtures.map((fixture) => fixture.path));
  for (const record of records) for (const path of record.evidence) paths.add(path);
  return [...paths]
    .sort()
    .filter((path) => !exists(path))
    .map((path) => `missing compatibility evidence file: ${path}`);
}

/**
 * Records whose warning code the XLSX codec no longer emits. `emitted` holds
 * the codes in `@sheetwrite/xlsx`'s source; the page's own producer-evidence
 * code is not an XLSX warning.
 */
export function collectCompatibilityWarningIssues(
  records: readonly CompatibilityRecord[],
  emitted: ReadonlySet<string>,
): string[] {
  return records
    .filter(
      (record) =>
        record.warningCode !== null &&
        record.warningCode !== PRODUCER_EVIDENCE_WARNING &&
        !emitted.has(record.warningCode),
    )
    .map(
      (record) =>
        `compatibility warning code is not emitted by @sheetwrite/xlsx: ${record.id}=${record.warningCode}`,
    );
}
