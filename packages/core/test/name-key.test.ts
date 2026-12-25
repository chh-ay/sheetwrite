import { expect, it } from "bun:test";
import { readFileSync } from "node:fs";

import { formulaNameKey, sheetNameKey } from "../src/name-key.js";

// `crates/base/src/name_key.rs` reads the same file.
const pairs = readFileSync(
  new URL("../../../test/fixtures/excel-names/pairs.tsv", import.meta.url),
  "utf8",
)
  .trim()
  .split("\n")
  .slice(1)
  .map((line) => line.split("\t"));

it.each(pairs)("%s and %s are one name where Excel says so", (one, other, as_names, as_sheets) => {
  expect(formulaNameKey(one!) === formulaNameKey(other!)).toBe(as_names === "same");
  if (as_sheets !== "not recorded") {
    expect(sheetNameKey(one!) === sheetNameKey(other!)).toBe(as_sheets === "same");
  }
});
