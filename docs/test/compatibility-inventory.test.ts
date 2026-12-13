import { expect, it } from "bun:test";

import {
  collectCompatibilityIssues,
  collectCompatibilityWarningIssues,
} from "../src/showcases/compatibility-validation.ts";
import {
  COMPATIBILITY_FIXTURES,
  COMPATIBILITY_INVENTORY,
  type CompatibilityRecord,
  SHEETWRITE_PRODUCER,
} from "../src/showcases/compatibility.ts";

const PROTOCOL = 3;
const [record] = COMPATIBILITY_INVENTORY;
const binary = COMPATIBILITY_FIXTURES.find(({ sha256 }) => sha256 !== undefined);
const own = COMPATIBILITY_FIXTURES.find(({ producer }) => producer === SHEETWRITE_PRODUCER);
const unsupported = COMPATIBILITY_INVENTORY.find(({ status }) => status === "unsupported");
const coded = COMPATIBILITY_INVENTORY.find((entry) => entry.warningCode === "validation-loss");
if (!record || !binary || !own || !unsupported || !coded) {
  throw new Error("The inventory is missing a record or fixture these cases need");
}

const replaced = (original: CompatibilityRecord, change: Partial<CompatibilityRecord>) =>
  COMPATIBILITY_INVENTORY.map((entry) => (entry === original ? { ...entry, ...change } : entry));

it.each([
  [
    "a record without evidence",
    () =>
      collectCompatibilityIssues(
        replaced(record, { evidence: [] }),
        COMPATIBILITY_FIXTURES,
        PROTOCOL,
      ),
    `compatibility record has no executable evidence: ${record.id}`,
  ],
  [
    "an unknown fixture",
    () =>
      collectCompatibilityIssues(
        replaced(record, { fixtureIds: ["missing-fixture"] }),
        COMPATIBILITY_FIXTURES,
        PROTOCOL,
      ),
    `unknown compatibility fixture: ${record.id}=missing-fixture`,
  ],
  [
    "evidence outside the repository",
    () =>
      collectCompatibilityIssues(
        replaced(record, { evidence: ["../outside.test.ts"] }),
        COMPATIBILITY_FIXTURES,
        PROTOCOL,
      ),
    `invalid compatibility evidence path: ${record.id}=../outside.test.ts`,
  ],
  [
    "an invalid digest",
    () =>
      collectCompatibilityIssues(
        COMPATIBILITY_INVENTORY,
        COMPATIBILITY_FIXTURES.map((entry) =>
          entry === binary ? { ...entry, sha256: "not-a-digest" } : entry,
        ),
        PROTOCOL,
      ),
    `compatibility fixture has invalid sha256: ${binary.id}`,
  ],
  [
    "an unsupported record relabeled as supported",
    () =>
      collectCompatibilityIssues(
        replaced(unsupported, { status: "supported" }),
        COMPATIBILITY_FIXTURES,
        PROTOCOL,
      ),
    `inconsistent compatibility status/result mode: ${unsupported.id}=supported/unsupported`,
  ],
  [
    "a Sheetwrite fixture that names a fixed release",
    () =>
      collectCompatibilityIssues(
        COMPATIBILITY_INVENTORY,
        COMPATIBILITY_FIXTURES.map((entry) =>
          entry === own ? { ...entry, producerVersion: "v0.3 protocol 3" } : entry,
        ),
        PROTOCOL,
      ),
    `Sheetwrite compatibility fixture names a fixed version: ${own.id}`,
  ],
  [
    "a record verified under an older store protocol",
    () => collectCompatibilityIssues(COMPATIBILITY_INVENTORY, COMPATIBILITY_FIXTURES, PROTOCOL + 1),
    `stale compatibility protocol version: ${record.id}`,
  ],
  [
    "a warning code the XLSX codec no longer emits",
    () =>
      collectCompatibilityWarningIssues(
        COMPATIBILITY_INVENTORY,
        new Set(["unsupported-feature", "format-loss"]),
      ),
    `compatibility warning code is not emitted by @sheetwrite/xlsx: ${coded.id}=validation-loss`,
  ],
] as const)("rejects %s", (_case, collect, issue) => {
  expect(collect()).toContain(issue);
});
