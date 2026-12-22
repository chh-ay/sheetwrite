import { fileURLToPath } from "node:url";

import { loadCorpus } from "../conformance/corpus.js";
import { copiedCase } from "./copied.js";
import { edgeCase, editCase, EditSequence } from "./edits.js";
import {
  functionCases,
  longCase,
  mixedCase,
  nestedCase,
  seedCalls,
  type SeedCalls,
} from "./formulas.js";
import { lookupSearchCase } from "./lookup-searches.js";
import { numberTextCase } from "./number-texts.js";
import { Random } from "./random.js";
import { conformanceCases, readWorkbooks, type RecordedWorkbook } from "./recorded.js";
import { textPatternCase } from "./text-patterns.js";
import type { CaseFamily, EngineCase } from "./types.js";

const ROOT = fileURLToPath(new URL("../..", import.meta.url));

/** How many cases of each family a run holds, and how many recorded calls of a function it varies. */
export interface RunSize {
  callsPerFunction: number;
  mixedPerFunction: number;
  nested: number;
  copied: number;
  numbers: number;
  patterns: number;
  searches: number;
  long: number;
  edit: number;
  edge: number;
  editsPerWorkbook: number;
}

export const RUN_SIZES: Record<"short" | "long", RunSize> = {
  short: {
    callsPerFunction: 1,
    mixedPerFunction: 1,
    nested: 1_500,
    copied: 1_000,
    numbers: 500,
    patterns: 500,
    searches: 500,
    long: 40,
    edit: 3_000,
    edge: 6,
    editsPerWorkbook: 4,
  },
  long: {
    callsPerFunction: 4,
    mixedPerFunction: 40,
    nested: 150_000,
    copied: 100_000,
    numbers: 50_000,
    patterns: 50_000,
    searches: 100_000,
    long: 1_000,
    edit: 400_000,
    edge: 40,
    editsPerWorkbook: 200,
  },
};

export interface Plan {
  /** Makes case `index`; the same seed and index give the same case. */
  makers: { id: string; family: CaseFamily; make: () => EngineCase }[];
  /** The functions the plan varies the arguments of. */
  functions: string[];
  /** Workbooks of the repository that do not open, with the reason. */
  refused: string[];
}

/** Functions that return arrays, by the inventory's own word for it. */
function array_functions(seeds: SeedCalls, returns: ReadonlyMap<string, string>): string[] {
  return [...seeds.keys()].filter((name) => returns.get(name) === "array");
}

function workbook_case(
  { name, steps }: RecordedWorkbook,
  variant: number,
  seeds: SeedCalls,
  seed: number,
): EngineCase {
  const id = `workbook.${name}.${variant}`;
  if (variant === 0) return { id, family: "workbook", steps };
  const sequence = EditSequence.on(steps, new Random(seed, id), seeds);
  sequence.edit(12);
  return { id, family: "workbook", steps: sequence.steps };
}

export async function planRun(seed: number, size: RunSize): Promise<Plan> {
  const corpus = await loadCorpus();
  const inventory = (await Bun.file(
    new URL("../../test/conformance/formula-contract.inventory.json", import.meta.url),
  ).json()) as {
    functions: { canonical: string; signature: string }[];
    signatureProfiles: Record<string, { returns: string }>;
  };

  const returns = new Map(
    inventory.functions.map(({ canonical, signature }) => [
      canonical,
      inventory.signatureProfiles[signature]?.returns ?? "scalar",
    ]),
  );

  const seeds = seedCalls(corpus.cases);
  const arrays = array_functions(seeds, returns);
  const { workbooks, refused } = await readWorkbooks(ROOT);
  const makers: Plan["makers"] = [];
  const add = (family: CaseFamily, id: string, make: (random: Random) => EngineCase) =>
    makers.push({ id, family, make: () => make(new Random(seed, id)) });

  for (const recorded of conformanceCases(corpus.cases)) {
    add("conformance", recorded.id, () => recorded);
  }

  for (const [name, calls] of seeds) {
    for (const [index, call] of calls.slice(0, size.callsPerFunction).entries()) {
      for (const made of functionCases(name, call, `function.${name}.${index + 1}`)) {
        add("function", made.id, () => made);
      }
    }

    for (let index = 1; index <= size.mixedPerFunction; index++) {
      const id = `function.${name}.mixed.${index}`;
      add("function", id, (random) => mixedCase(name, calls, random, id));
    }
  }

  for (let index = 1; index <= size.nested; index++) {
    const id = `nested.${index}`;
    add("nested", id, (random) => nestedCase(seeds, arrays, random, id));
  }

  for (let index = 1; index <= size.copied; index++) {
    const id = `copied.${index}`;
    add("copied", id, (random) => copiedCase(random, id));
  }

  for (let index = 1; index <= size.numbers; index++) {
    const id = `numbers.${index}`;
    add("numbers", id, (random) => numberTextCase(random, id));
  }

  for (let index = 1; index <= size.patterns; index++) {
    const id = `patterns.${index}`;
    add("patterns", id, (random) => textPatternCase(random, id));
  }

  for (let index = 1; index <= size.searches; index++) {
    const id = `searches.${index}`;
    add("searches", id, (random) => lookupSearchCase(random, id));
  }

  for (let index = 1; index <= size.long; index++) {
    const id = `long.${index}`;
    add("long", id, (random) => longCase(random, id));
  }

  for (let index = 1; index <= size.edge; index++) {
    const id = `edge.${index}`;
    add("edit", id, (random) => edgeCase(random, id));
  }

  for (const workbook of workbooks) {
    for (let variant = 0; variant <= size.editsPerWorkbook; variant++) {
      add("workbook", `workbook.${workbook.name}.${variant}`, () =>
        workbook_case(workbook, variant, seeds, seed),
      );
    }
  }

  for (let index = 1; index <= size.edit; index++) {
    const id = `edit.${index}`;
    add("edit", id, (random) => editCase(seeds, random, id));
  }

  return { makers, functions: inventory.functions.map(({ canonical }) => canonical), refused };
}
