import { describe, expect, it } from "bun:test";

import { denseFunctions } from "./rust-dense-functions.js";

const steps = (count: number, indent = "    ") =>
  Array.from({ length: count }, (_, index) => `${indent}let step_${index} = ${index};`).join("\n");
const rows = (count: number) =>
  Array.from({ length: count }, (_, index) => `        (${index}, "row"),`).join("\n");

describe("long functions without a blank line", () => {
  it("finds one from 25 lines on, with its place", () => {
    expect(denseFunctions(`fn short() {\n${steps(22)}\n}`)).toEqual([]);
    expect(denseFunctions(`use a;\n\nfn long() {\n${steps(23)}\n}`)).toEqual([
      { name: "long", line: 3, length: 25 },
    ]);
  });

  it("takes one blank line as enough", () => {
    expect(denseFunctions(`fn spaced() {\n${steps(12)}\n\n${steps(12)}\n}`)).toEqual([]);
  });

  it("leaves out one expression, but not the steps of a closure in it", () => {
    expect(denseFunctions(`fn table() {\n    check(&[\n${rows(30)}\n    ]);\n}`)).toEqual([]);
    expect(
      denseFunctions(`fn arms() {\n    match kind {\n${steps(30, "        ")}\n    }\n}`),
    ).toEqual([]);
    expect(
      denseFunctions(`fn closure() {\n    with(|x| {\n${steps(30, "        ")}\n    })\n}`),
    ).toMatchObject([{ name: "closure" }]);
  });

  it("isn't confused by a declaration without a body", () => {
    const text = `trait T {\n    fn declared(\n        &self,\n    ) -> u8;\n}\n\npub(crate) const fn long(\n    a: u8,\n) -> u8 {\n${steps(23)}\n}`;
    expect(denseFunctions(text)).toMatchObject([{ name: "long", line: 7 }]);
  });
});
