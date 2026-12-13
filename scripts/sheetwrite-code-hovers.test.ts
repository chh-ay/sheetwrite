import { afterAll, describe, expect, it } from "bun:test";

import { parseNativeHover } from "../docs/hovers/native-quick-info.js";
import {
  collectFenceHovers,
  isHighQualityHover,
  referenceRouteForHover,
} from "../docs/src/lib/sheetwrite-code-hovers.js";
import {
  SheetwriteTypeEngine,
  type SheetwriteTypeHover,
} from "../docs/src/lib/sheetwrite-type-engine.js";

describe("TypeScript 7.1 hover parsing", () => {
  it("splits a language-server hover into signature, summary and 5.9-shaped tags", () => {
    const markdown = [
      "```typescript",
      "function persist(event: ChangeEvent): void",
      "```",
      "Persist one change. See [createGrid](file:///repo/packages/core/src/grid.ts#491,17-491,27).",
      "",
      "*@param* `event` — the change",
      "",
      "*@see* — [Grid](file:///repo/packages/core/src/grid.ts#10,18-10,22)",
      "",
      "*@example*",
      "```tsx",
      "persist(event)",
      "```",
      "",
    ].join("\n");

    expect(parseNativeHover(markdown)).toEqual({
      text: "function persist(event: ChangeEvent): void",
      docs: "Persist one change. See {@link createGrid}.",
      tags: [
        ["param", "event the change"],
        ["see", "Grid"],
        ["example", "```tsx\npersist(event)\n```"],
      ],
    });
  });
});

// One language-server process serves every test; starting one costs seconds.
const engine = new SheetwriteTypeEngine({ cwd: new URL("../docs/", import.meta.url).pathname });
afterAll(() => engine.dispose());

describe("Sheetwrite hover preludes", () => {
  it("maps single-line script positions around an injected prelude", async () => {
    const source = '<script lang="ts">grid.destroy();</script>';
    const hovers = await collectFenceHovers(source, "svelte", engine, "core");
    const destroy = hovers.find((hover) => hover.target === "destroy");
    expect(destroy).toMatchObject({ line: 0, character: source.indexOf("destroy") });
    for (const hover of hovers) {
      expect(hover.line).toBe(0);
      expect(source.slice(hover.character, hover.character + hover.target.length)).toBe(
        hover.target,
      );
    }
  });

  it("resolves prelude-backed host state in partial ts snippets", async () => {
    const hovers = await collectFenceHovers(
      "grid.destroy();\nworkbook.sheets.length;\n",
      "ts",
      engine,
      "core",
    );
    expect(hovers.every((hover) => hover.line >= 0)).toBe(true);
    const grid = hovers.find((hover) => hover.target === "grid");
    expect(grid?.line).toBe(0);
    expect(grid?.character).toBe(0);
    expect(grid?.text).toContain("Grid");
    const workbook = hovers.find((hover) => hover.target === "workbook");
    expect(workbook?.line).toBe(1);
    expect(workbook?.text).toContain("Workbook");
    for (const hover of hovers) {
      expect(isHighQualityHover(hover, "ts")).toBe(true);
    }
  });

  it("resolves template-only svelte snippets through the synthetic script", async () => {
    const source = "<button onclick={() => grid.destroy()}>Reset</button>";
    const hovers = await collectFenceHovers(source, "svelte", engine, "core");
    const grid = hovers.find((hover) => hover.target === "grid");
    expect(grid?.line).toBe(0);
    expect(grid?.character).toBe(source.indexOf("grid"));
    expect(grid?.text).toContain("Grid");
  });

  // The core prelude declares `host: HTMLElement` and `grid: Grid`.
  const OWN_HOST =
    'const host = document.querySelector("#grid");\nhost?.remove();\ngrid.destroy();';
  const own_host_samples: [language: "ts" | "vue" | "svelte", source: string][] = [
    ["ts", OWN_HOST],
    ["vue", `<script setup lang="ts">\n${OWN_HOST}\n</script>\n<template><div /></template>`],
    ["svelte", `<script lang="ts">\n${OWN_HOST}\n</script>`],
  ];
  for (const [language, source] of own_host_samples) {
    it(`shows a ${language} sample's own declaration of a name its prelude declares`, async () => {
      const hovers = await collectFenceHovers(source, language, engine, "core");
      const texts = (target: string) =>
        hovers.filter((hover) => hover.target === target).map((hover) => hover.text);

      expect(texts("host")).toEqual(["const host: Element | null", "const host: Element | null"]);
      // The rest of the prelude still types what the sample does not declare.
      expect(texts("grid")).toEqual(["const grid: Grid"]);
    });
  }
});

describe("Sheetwrite hover quality", () => {
  const hover = (text: string, origin: SheetwriteTypeHover["origin"]): SheetwriteTypeHover => ({
    type: "hover",
    text,
    start: 0,
    length: 5,
    target: "value",
    line: 0,
    character: 0,
    origin,
  });

  it("rejects unresolved application hovers but keeps lib signatures", () => {
    expect(isHighQualityHover(hover("const value: any", "snippet"))).toBe(false);
    expect(isHighQualityHover(hover("type Value = /*unresolved*/ any", "workspace"))).toBe(false);
    expect(isHighQualityHover(hover("Console.log(...data: any[]): void", "lib"))).toBe(true);
    expect(isHighQualityHover(hover("const grid: Grid", "workspace"))).toBe(true);
  });
});
describe("Generated fence reference links", () => {
  it("links inferred local values when their type resolves to one public API symbol", () => {
    const inferred_routes = new Map([
      ["DataSourceRequest", "/docs/api/core/data-source-request/"],
      ["SheetwriteError", "/docs/api/core/sheetwrite-error/"],
      ["Theme", "/docs/api/core/theme/"],
    ]);
    expect(
      referenceRouteForHover(
        "request",
        'let request: Omit<DataSourceRequest, "signal">',
        inferred_routes,
      ),
    ).toBe("/docs/api/core/data-source-request/");
    expect(referenceRouteForHover("error", "let error: SheetwriteError", inferred_routes)).toBe(
      "/docs/api/core/sheetwrite-error/",
    );
    expect(
      referenceRouteForHover("value", "let value: Theme | SheetwriteError", inferred_routes),
    ).toBeUndefined();
  });
});
