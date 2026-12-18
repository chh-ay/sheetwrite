import { verifyCaptureArtifacts, withRecordedObservations } from "./capture.js";
import { generateConformanceEvidence, INVENTORY_PATH, readFormulaInventory } from "./generate.js";
import { canonicalJson, isObject } from "./normalize.js";
import { readCorpusJson, SHA256_PATTERN, validateCorpus } from "./schema.js";
import type { ConformanceCorpus } from "./types.js";

function declared_artifact_hashes(value: unknown): Set<string> {
  const hashes = new Set<string>();
  if (!isObject(value) || !Array.isArray(value.cases)) return hashes;
  for (const entry of value.cases) {
    if (!isObject(entry) || !Array.isArray(entry.observations)) continue;
    for (const observation of entry.observations) {
      if (
        isObject(observation) &&
        observation.status === "reviewed" &&
        SHA256_PATTERN.test(String(observation.artifactSha256 ?? ""))
      ) {
        hashes.add(String(observation.artifactSha256));
      }
    }
  }
  return hashes;
}

/**
 * The compatibility test set, validated with its captured observations. It is
 * generated from the inventory, with the reviewed results of the captures in
 * `paths.captures` (`scripts/conformance/captures`); `path` instead reads a
 * corpus file, whose checks must equal the generated ones.
 */
export async function loadCorpus(
  path?: string,
  paths: {
    inventory?: string;
    captures?: string;
  } = {},
): Promise<ConformanceCorpus> {
  const inventory = await readFormulaInventory(paths.inventory ?? INVENTORY_PATH);
  const generated = generateConformanceEvidence(inventory);
  const manifest = generated.manifest;
  // Canonical key order, as a corpus file has: published results list case
  // fields in this order. The generated checks carry the reviewed results of
  // the captures committed beside them.
  const value: unknown =
    path === undefined
      ? JSON.parse(canonicalJson(await withRecordedObservations(generated.corpus, paths.captures)))
      : await readCorpusJson(path);
  const declared = declared_artifact_hashes(value);
  const structural_issues = validateCorpus(value, manifest, inventory, declared);
  if (structural_issues.length > 0) throw new Error(structural_issues.join("\n"));
  const corpus = value as ConformanceCorpus;
  const artifacts = await verifyCaptureArtifacts(corpus, paths.captures);
  // The validation reads the artifacts only to ask whether each is verified: with
  // every declared one verified, it would find again what it found above.
  if (
    artifacts.issues.length === 0 &&
    artifacts.verified.size === declared.size &&
    [...declared].every((hash) => artifacts.verified.has(hash))
  ) {
    return corpus;
  }
  const issues = [
    ...artifacts.issues,
    ...validateCorpus(corpus, manifest, inventory, artifacts.verified),
  ];
  if (issues.length > 0) throw new Error(issues.join("\n"));
  return corpus;
}
