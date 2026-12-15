import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

import { validateFormulaContractRepository } from "./formula-contract.js";

const ROOT = resolve(import.meta.dir, "..");
const INVENTORY = JSON.parse(
  readFileSync(resolve(ROOT, "test/conformance/formula-contract.inventory.json"), "utf8"),
) as MutableContract;

/** Every spelling (canonical name and aliases) of the inventory's functions. */
const SPELLINGS = new Set(
  INVENTORY.functions.flatMap((entry) => [entry.canonical, ...entry.aliases]),
);

interface MutableFunction {
  canonical: string;
  aliases: string[];
  family: string;
  contractStatus: string;
  signature: string;
  semantics: string;
  dialects: string;
  implementation: string;
  version: number;
  [key: string]: unknown;
}

interface MutableContract {
  version: number;
  parserRules: Record<string, unknown>;
  sources: Record<string, Record<string, unknown>>;
  families: Record<string, Record<string, unknown>>;
  signatureProfiles: Record<string, Record<string, unknown>>;
  semanticsProfiles: Record<string, Record<string, unknown>>;
  dialectProfiles: Record<string, Record<string, unknown>>;
  implementationProfiles: Record<string, Record<string, unknown>>;
  unsupportedCategories: Array<Record<string, unknown>>;
  functions: MutableFunction[];
  [key: string]: unknown;
}

const MUTATIONS: [string, (contract: MutableContract) => void, string][] = [
  [
    "rejects an unknown top-level field",
    (contract) => {
      contract.unreviewedCapability = true;
    },
    "contract.unreviewedCapability: unknown field",
  ],
  [
    "rejects a version outside the closed protocol",
    (contract) => {
      contract.version = 2;
    },
    "contract.version: expected constant 1",
  ],
  [
    "rejects the removed per-build field",
    (contract) => {
      const formula = contract.functions.find((entry) => entry.canonical === "NORM.DIST");
      if (formula) formula.builds = ["@sheetwrite/wasm"];
    },
    ".builds: unknown field",
  ],
  [
    "rejects insecure public source links",
    (contract) => {
      const source = contract.sources["microsoft-excel-functions"];
      if (source) source.link = "http://example.invalid/functions";
    },
    "string does not match ^https://",
  ],
  [
    "pins LET as required-supported",
    (contract) => {
      const let_entry = contract.functions.find((entry) => entry.canonical === "LET");
      if (let_entry) let_entry.contractStatus = "supported";
    },
    "LET must remain required-supported",
  ],
  [
    "rejects repository-escaping evidence paths",
    (contract) => {
      const profile = contract.implementationProfiles["implemented-assisted"];
      const evidence = profile?.evidence as Record<string, unknown> | undefined;
      if (evidence) evidence.paths = ["../outside"];
    },
    "string does not match ^(crates|packages|test|scripts)/",
  ],
  [
    "rejects a spelling the engine does not register",
    (contract) => {
      const formula = contract.functions.find((entry) => entry.canonical === "NORM.DIST");
      if (formula) formula.aliases.push("NORM.DISTX");
    },
    "engine/inventory drift: missing NORM.DISTX",
  ],
  [
    "rejects a built function that formula help would not list",
    (contract) => {
      const formula = contract.functions.find((entry) => entry.canonical === "POWER");
      if (formula) formula.implementation = "parser-declared-target";
    },
    "assist/inventory drift: missing POWER",
  ],
];

describe("formula capability contract", () => {
  test("validates the checked-in schema, inventory, engine, assist, and evidence paths", async () => {
    const result = await validateFormulaContractRepository(ROOT);
    expect(result.issues).toEqual([]);
    // Counts come from the inventory, so pull requests that add different
    // functions do not edit the same lines here.
    expect(result.summary).toEqual({
      functions: INVENTORY.functions.length,
      requiredSupported: 100,
      unsupportedCategories: INVENTORY.unsupportedCategories.length,
      assistSpellings: SPELLINGS.size,
      engineSpellings: SPELLINGS.size,
    });
  });

  test.each(MUTATIONS)("%s", async (_name, mutate, expected_issue) => {
    const candidate = structuredClone(INVENTORY);
    mutate(candidate);
    const result = await validateFormulaContractRepository(ROOT, candidate);
    expect(result.issues).toContainEqual(expect.stringContaining(expected_issue));
  });

  // Engine initialization is process-global; a child process keeps it from
  // depending on whichever test initialized the engine first.
  test("evaluates distributions and completes their names", async () => {
    const probe = Bun.spawn(
      [
        process.execPath,
        "--preload",
        resolve(ROOT, "test/test-setup.ts"),
        resolve(ROOT, "scripts/formula-contract-probe.ts"),
      ],
      { cwd: ROOT, stdout: "pipe", stderr: "pipe" },
    );
    const [stdout, stderr, exit_code] = await Promise.all([
      new Response(probe.stdout).text(),
      new Response(probe.stderr).text(),
      probe.exited,
    ]);
    expect(exit_code, `${stdout}\n${stderr}`).toBe(0);
    expect(stdout).toContain("distribution evaluation and assist contract passed");
  });
});
