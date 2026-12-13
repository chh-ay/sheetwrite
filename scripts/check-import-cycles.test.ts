import { describe, expect, it } from "bun:test";

import { analyzeImportGraph } from "./check-import-cycles.js";

// The live core graph is checked in CI by `bun run check:cycles`; these cases
// prove that the analyzer reports each rule it enforces.
describe("analyzeImportGraph", () => {
  it("reports an import cycle", () => {
    const fixture = new Map([
      ["fixture/a.ts", 'import "./b.js";'],
      ["fixture/b.ts", 'import "./c.js";'],
      ["fixture/c.ts", 'import "./a.js";'],
    ]);
    expect(analyzeImportGraph(fixture)).toContainEqual(expect.objectContaining({ kind: "cycle" }));
  });

  it("reports a store leaf that imports the public facade", () => {
    const fixture = new Map([
      ["packages/core/src/store.ts", "export class SheetwriteStore {}"],
      ["packages/core/src/store/ranges.ts", 'import type { SheetwriteStore } from "../store.js";'],
    ]);
    expect(analyzeImportGraph(fixture)).toContainEqual(
      expect.objectContaining({ kind: "leaf-facade" }),
    );
  });

  it("reports a DOM use loaded by a DOM-free entry, and only through value imports", () => {
    const fixture = new Map([
      [
        "packages/core/src/codec.ts",
        [
          'import { read } from "./reader.js";',
          'import type { Painter } from "./painter.js";',
          'export * from "./window-math.js";',
        ].join("\n"),
      ],
      ["packages/core/src/reader.ts", "export const read = () => document.body;"],
      ["packages/core/src/painter.ts", "export const paint = () => window.innerWidth;"],
      [
        "packages/core/src/window-math.ts",
        [
          "// document.title is never read here",
          'const label = "window.x";',
          "export function span(window: { start: number }) { return window.start; }",
        ].join("\n"),
      ],
    ]);
    const dom_issues = analyzeImportGraph(fixture).filter((issue) => issue.kind === "dom");
    expect(dom_issues.map((issue) => issue.message)).toEqual([
      expect.stringContaining("packages/core/src/codec.ts -> packages/core/src/reader.ts"),
    ]);
  });

  it("reports a DOM exception that no DOM-free entry needs any more", () => {
    const fixture = new Map([
      ["packages/core/src/sync-entry.ts", 'export * from "./collaboration.js";'],
      ["packages/core/src/collaboration.ts", "export const beat = (tick: () => void) => tick();"],
    ]);
    expect(analyzeImportGraph(fixture)).toContainEqual({
      kind: "dom-exception",
      message: expect.stringContaining("packages/core/src/collaboration.ts"),
    });
  });
});
