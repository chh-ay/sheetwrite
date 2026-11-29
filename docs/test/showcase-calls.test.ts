import { expect, test } from "bun:test";

import { showcaseCalls } from "../src/showcases/layout/showcase-calls.js";

const LISTED = { href: expect.any(String), summary: expect.any(String) };

// The aside beside a showcase's code lists the Sheetwrite calls the code
// makes, each with its reference page and summary, and no browser calls.
test.each([
  ["a browser method", 'const bar = document.createElement("div");\nhost.before(bar);', []],
  [
    "an add-on factory",
    "await initSheetwrite({ addons: [formulaAssistAddon()] });",
    [
      { label: "initSheetwrite", ...LISTED },
      { label: "formulaAssistAddon", ...LISTED },
    ],
  ],
  [
    "a Grid method",
    'grid.setPivot(pivot, "summary");',
    [{ label: "grid.setPivot", ...LISTED, href: expect.stringContaining("#grid-set-pivot") }],
  ],
])("%s", (_, code, calls) => {
  expect(showcaseCalls(code)).toMatchObject(calls);
});
