import { expect, it } from "bun:test";
import { readFileSync } from "node:fs";

import * as wire_tags from "../src/store/wire-tags.js";

const base_source = (file: string) =>
  readFileSync(new URL(`../../../crates/base/src/${file}`, import.meta.url), "utf8");

it("gives each cell kind the value the engine gives it", () => {
  const engine_kinds = Object.fromEntries(
    Array.from(
      base_source("cell_kind.rs").matchAll(/^ {4}(\w+) = (\d+),$/gm),
      ([, name, value]) => [`KIND_${name?.toUpperCase()}`, Number(value)],
    ),
  );
  const script_kinds = Object.fromEntries(
    Object.entries(wire_tags).filter(([name]) => name.startsWith("KIND_")),
  );

  expect(Object.keys(engine_kinds)).not.toHaveLength(0);
  expect<object>(script_kinds).toEqual(engine_kinds);
});

it("lists the engine's errors in the order of their slots", () => {
  const engine_errors = [
    ...base_source("cell_error.rs").matchAll(/^\s+Self::\w+ => "(#.+)",$/gm),
  ].flatMap(([, sentinel]) => sentinel ?? []);

  expect(engine_errors).not.toHaveLength(0);
  expect(wire_tags.ERROR_SENTINELS).toEqual(engine_errors);
});
