import { describe, expect, it } from "bun:test";

import type { XlsxWorkbookWarning } from "@sheetwrite/core";

import { warnProblems } from "../src/reader-cells.js";
import { createCodecContext } from "../src/resources.js";

describe("problems that the engine reports", () => {
  it("passes on a problem that this package doesn't know yet", () => {
    const warnings: XlsxWorkbookWarning[] = [];
    const context = createCodecContext("import", {
      onWarning: (warning) => warnings.push(warning),
    });
    const problems = [
      { code: "invented", message: "Something was lost.", location: "Data!B2" },
      { code: "content-not-read", message: "Charts can't be read here." },
    ];

    warnProblems(problems, { sheet: "Data" }, context);

    expect(warnings).toEqual([
      { code: "unsupported-feature", message: "Something was lost.", sheet: "Data", cell: "B2" },
    ]);
  });
});
