import { describe, expect, it } from "bun:test";

import {
  declarationDates,
  declarationLines,
  normalizeSitemap,
  pageSources,
  setLastmods,
} from "./normalize-sitemap.js";

const SITE = "https://www.sheetwrite.dev";

describe("sitemap normalization contract", () => {
  it("keeps one canonical trailing-slash page URL and drops fragments, queries, noindex routes and files", () => {
    const paths = [
      "/",
      "/react",
      "/react/",
      "/docs/api/core/grid/#grid-set-zoom",
      "/test/xlsx",
      "/docs/proof/",
      "/404",
      "/docs/start/installation/",
      // Sitemap XML escapes "&" as "&amp;".
      "/showcases/interoperability/?compatibility=formula.let",
      "/showcases/interoperability/?compatibility=x&amp;view=y",
      "/showcases/interoperability/",
      "/llms.txt",
      "/llms-full.txt",
    ];
    const { xml, kept, dropped } = normalizeSitemap(
      `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n${paths
        .map((path) => `<url><loc>${SITE}${path}</loc></url>`)
        .join("\n")}\n</urlset>\n`,
    );
    const kept_paths = [
      "/",
      "/react/",
      "/docs/start/installation/",
      "/showcases/interoperability/",
    ];
    expect([...xml.matchAll(/<loc>([^<]+)<\/loc>/g)].map((m) => m[1])).toEqual(
      kept_paths.map((path) => `${SITE}${path}`),
    );
    expect({ kept, dropped }).toEqual({
      kept: kept_paths.length,
      dropped: paths.length - kept_paths.length,
    });
  });
});

describe("sitemap lastmod", () => {
  it("dates a page by its edited file, API declaration, generated data or route module", () => {
    const edit =
      '<a href="https://github.com/chh-ay/sheetwrite/edit/develop/docs/src/content/docs/features/accessibility.md">Edit</a>' +
      '<a href="https://github.com/chh-ay/sheetwrite/blob/develop/packages/core/src/grid.ts">a linked file</a>';
    const source =
      '<dl><div><dt>Source</dt><dd><a href="https://github.com/chh-ay/sheetwrite/blob/develop/packages/core/src/grid.ts#L507"><code>packages/core/src/grid.ts#L507</code></a></dd></div></dl>';
    expect(pageSources("/docs/features/accessibility/", edit)).toEqual([
      "docs/src/content/docs/features/accessibility.md",
    ]);
    expect(pageSources("/docs/api/core/create-grid/", source)).toEqual([
      "packages/core/src/grid.ts#L507",
    ]);
    expect(pageSources("/docs/api/core-styles-css/", "")).toEqual([]);
    expect(pageSources("/docs/reference/formula-functions/math/", "")).toEqual([
      "test/conformance/formula-contract.inventory.json",
      "scripts/formula-reference.json",
    ]);
    expect(pageSources("/", "")).toEqual([
      "docs/src/routes/index.tsx",
      "docs/src/routes/index.index.tsx",
    ]);
    expect(pageSources("/showcases/queries/", "")).toEqual([
      "docs/src/routes/showcases.queries.tsx",
      "docs/src/routes/showcases.queries.index.tsx",
    ]);
  });

  it("replaces the crawler's build date, adds a missing lastmod and drops an unknown one", () => {
    const xml = setLastmods(
      "<url>\n    <loc>https://www.sheetwrite.dev/</loc>\n    <lastmod>2026-11-15</lastmod>\n  </url>\n<url><loc>https://www.sheetwrite.dev/docs/</loc></url>\n<url>\n    <loc>https://www.sheetwrite.dev/docs/api/</loc>\n    <lastmod>2026-11-15</lastmod>\n  </url>",
      (pathname) =>
        pathname === "/" ? "2026-10-30" : pathname === "/docs/" ? "2026-11-02" : undefined,
    );
    expect([...xml.matchAll(/<lastmod>([^<]+)<\/lastmod>/g)].map((match) => match[1])).toEqual([
      "2026-10-30",
      "2026-11-02",
    ]);
    expect(xml).toContain("<url>\n    <loc>https://www.sheetwrite.dev/docs/api/</loc>\n  </url>");
  });

  it("dates a declaration by the newest commit that changed its lines, not the rest of its file", () => {
    const text = [
      "/** A. */",
      "export type A = 1;",
      "",
      "/**",
      " * B.",
      " */",
      "export interface B {",
      "  value: number;",
      "",
      "  other: string;",
      "}",
      "",
      "export const C = 3;",
      "",
    ].join("\n");
    const a = { path: "src/types.ts", ...declarationLines(text, 2) };
    const b = { path: "src/types.ts", ...declarationLines(text, 7) };
    expect(a).toMatchObject({ first: 1, last: 2 });
    expect(b).toMatchObject({ first: 4, last: 11 });
    const commit = (date: string, ...diff: string[]): string =>
      [`\0${date}`, "", "diff --git a/src/types.ts b/src/types.ts", ...diff].join("\n");
    // Newest first: C changes, two lines arrive above A, B's first member
    // changes (B was two lines higher then), and the file is added.
    const log = [
      commit("2026-11-29", "@@ -13 +13 @@", "-export const C = 2;", "+export const C = 3;"),
      commit("2026-11-20", "@@ -0,0 +1,2 @@", '+import "./a.js";', "+"),
      commit("2026-11-10", "@@ -6 +6 @@", "-  value: string;", "+  value: number;"),
      commit("2026-11-01", "new file mode 100644", "@@ -0,0 +1,12 @@", "+..."),
    ].join("\n");
    const dates = declarationDates(log, [a, b]);
    expect(dates.get(a)).toBe("2026-11-20");
    expect(dates.get(b)).toBe("2026-11-10");
  });
});
