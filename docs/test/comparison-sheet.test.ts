import { describe, expect, it } from "bun:test";

import { renderComparisonSheet } from "../src/lib/comparison-sheet.ts";
import { type PerfFigure, perfVerdict } from "../src/lib/perf-bars.ts";

describe("comparison sheet", () => {
  it("states runs that did not finish, and never turns them into a time", () => {
    const html = renderComparisonSheet(
      {
        id: "bench",
        style: "pair",
        libraries: [
          { key: "sheetwrite", name: "Sheetwrite 0.8.0" },
          { key: "other", name: "Other 1.0" },
        ],
        kinds: ["Scroll"],
        sizes: [1_000],
        defaultSize: 1_000,
        machines: [
          {
            machine: "linux",
            name: "Linux",
            detail: "x86-64",
            note: "10 rounds",
            rounds: 3,
            panels: [
              {
                size: 1_000,
                metric: "speed",
                rows: [
                  {
                    id: "scroll-down",
                    label: "Down 50 px",
                    kind: "Scroll",
                    rounds: { sheetwrite: [1, 1.2], other: [] },
                  },
                ],
              },
            ],
          },
        ],
      },
      () => "",
    );
    expect(html).toContain("2 of 3 rounds completed");
    expect(html).toContain("1.00–1.20\u00a0ms");
    expect(html).toContain('<td class="cmp-sheet__cell" data-missing>');
    expect(html).toContain("Did not complete");
    expect(html).not.toContain("faster");
  });
});

describe("change verdicts", () => {
  it("say how much less or more time, not how many times faster", () => {
    const figure: PerfFigure = {
      id: "test",
      title: "Median time",
      unit: "ms",
      scale: "log",
      rowHeader: "Operation",
      verdicts: "change",
      groups: [],
    };
    const verdict = (base: number, measured: number) =>
      perfVerdict(
        {
          label: "Commit",
          bars: [
            { label: "Before", role: "base", stat: { value: base, spread: [base, base] } },
            {
              label: "After",
              role: "measured",
              stat: { value: measured, spread: [measured, measured] },
            },
          ],
        },
        figure,
      )?.text;
    expect(verdict(4, 1)).toBe("75% less time");
    expect(verdict(1, 3)).toBe("200% more time");
  });
});
