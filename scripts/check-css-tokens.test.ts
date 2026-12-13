import { expect, it } from "bun:test";

import { checkedPart, CORE_ROOT, DOCS_ROOT, findRawCssValues } from "./check-css-tokens.js";

it("reports raw colours, lengths, durations and z-indexes, and accepts token reads", () => {
  const css = `
    .a {
      color: #fff;
      border: 1px solid rgb(0 0 0 / 10%);
      outline-color: white;
      padding: 0 calc(var(--sheetwrite-space-sm) * 2);
      height: calc(2 * var(--sheetwrite-space-sm) + 1lh);
      width: 100%;
      transition: opacity 120ms;
      z-index: 3;
      --sheetwrite-unit: 3px;
      background: var(--sheetwrite-color-surface) url("data:image/svg+xml,%23000") no-repeat;
      font-family: "Segoe UI", system-ui;
    }
    /* color: #000; is a comment */
    @media (max-width: 600px) {
      .b { color: currentColor; background: transparent; border-color: CanvasText; z-index: 0; }
    }
  `;

  expect(findRawCssValues(css).map(({ line, reason }) => `${line} ${reason}`)).toEqual([
    "3 colour #fff",
    "4 colour rgb(…)",
    "4 length 1px",
    "5 colour white",
    "9 duration 120ms",
    "10 z-index 3",
  ]);
});

it("skips the tokens file and the part of a file a migration slice still owns", () => {
  expect(checkedPart("styles/tokens.css", ".a { color: #fff; }")).toBe("");
  expect(checkedPart("styles/primitives.css", ".a { color: #fff; }")).toBe(".a { color: #fff; }");
  // A slice that still owns the part of a file from a marker on.
  const root = {
    ...CORE_ROOT,
    pending: [{ file: "styles/area.css", from: "/* Pending area", owner: "a slice" }],
  };
  expect(
    checkedPart("styles/area.css", ".a {}\n/* Pending area */ .b { color: #fff; }", root),
  ).toBe(".a {}\n");
});

it("checks the docs sheets against the docs tokens, with the docs inputs exempt", () => {
  const css = ".a { --sw-py: 0.2em; --sheetwrite-unit: 0.2em; padding: var(--sw-py) 4px; }";
  expect(findRawCssValues(css, DOCS_ROOT.inputs).map(({ reason }) => reason)).toEqual([
    "length 0.2em",
    "length 4px",
  ]);
  expect(checkedPart("styles/tokens.css", ".a { color: #fff; }", DOCS_ROOT)).toBe("");
  expect(checkedPart("styles/showcase.css", ".a { color: #fff; }", DOCS_ROOT)).toBe("");
  expect(checkedPart("styles/components.css", ".a { color: #fff; }", DOCS_ROOT)).toBe(
    ".a { color: #fff; }",
  );
});
