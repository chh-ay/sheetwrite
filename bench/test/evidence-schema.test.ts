import { expect, it } from "bun:test";

import {
  checkEvidence,
  COUNT,
  either,
  list,
  literal,
  number,
  object,
  optional,
  text,
  variant,
} from "../src/evidence-schema.js";

const SHAPE = object({
  version: literal(1),
  label: optional(text()),
  runs: list(
    object({
      id: text(),
      samples: list(COUNT, { length: 2 }),
      output: either(number(), text({ empty: true }), "a number or a string"),
    }),
    { uniqueBy: (run: { id: string }) => run.id },
  ),
  gate: variant("status", {
    passed: object({ status: literal("passed") }),
    blocked: object({ status: literal("blocked"), blocker: text() }),
  }),
});

interface Fixture {
  version: number;
  runs: { id: string; samples: number[]; output: number | string }[];
  gate: Record<string, string>;
}

const valid = (): Fixture => ({
  version: 1,
  runs: [
    { id: "a", samples: [1, 2], output: 3 },
    { id: "b", samples: [0, 0], output: "" },
  ],
  gate: { status: "blocked", blocker: "no baseline" },
});

it("names the file and the first field that breaks the shape", () => {
  const check = (value: unknown) => () => checkEvidence(SHAPE, value, "results/run.json");
  expect(check(valid())).not.toThrow();
  for (const [edit, message] of [
    [(value) => Reflect.deleteProperty(value, "version"), "results/run.json: version is required"],
    [(value) => Reflect.set(value, "extra", true), "results/run.json: extra is not a known field"],
    [
      (value) => Reflect.set(value, "label", ""),
      "results/run.json: label must be a non-empty string",
    ],
    [
      (value) => Reflect.set(value.runs[1] ?? {}, "samples", [0, -1]),
      "results/run.json: runs[1].samples[1] must be an integer >= 0",
    ],
    [
      (value) => Reflect.set(value.runs[0] ?? {}, "samples", [1]),
      "results/run.json: runs[0].samples must contain 2 entries",
    ],
    [
      (value) => Reflect.set(value.runs[0] ?? {}, "output", null),
      "results/run.json: runs[0].output must be a number or a string",
    ],
    [
      (value) => Reflect.set(value.runs[1] ?? {}, "id", "a"),
      "results/run.json: runs has a duplicate entry: a",
    ],
    [
      (value) => Reflect.set(value, "gate", { status: "unknown" }),
      "results/run.json: gate.status must be one of: passed, blocked",
    ],
    [
      (value) => Reflect.set(value, "gate", { status: "passed", blocker: "x" }),
      "results/run.json: gate.blocker is not a known field",
    ],
    [(value) => Reflect.set(value, "runs", {}), "results/run.json: runs must be an array"],
  ] as const satisfies readonly [(value: Fixture) => unknown, string][]) {
    const value = valid();
    edit(value);
    expect(check(value)).toThrow(message);
  }
  expect(check([])).toThrow("results/run.json must be an object");
});
