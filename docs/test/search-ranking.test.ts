import { describe, expect, it } from "bun:test";

import { type PagefindResultData, rankEntries, searchTerms } from "../src/lib/search-ranking.js";

const page = (url: string, title: string, content = title): PagefindResultData => ({
  url,
  meta: { title },
  excerpt: "",
  content,
});

const page_urls = (pages: readonly PagefindResultData[], query: string): string[] =>
  rankEntries(pages, query).map((entry) => entry.url);

describe("docs search ranking", () => {
  it("drops question words so a question finds the pages that hold its subject", () => {
    expect(searchTerms("how do I freeze rows")).toBe("freeze rows");
    expect(searchTerms("export to Excel")).toBe("export Excel");
    expect(searchTerms("how")).toBe("how");
  });

  it("lists the guide titled with a plain word before API pages that Pagefind ranks higher", () => {
    const pages = [
      page("/docs/api/charts/chart-change-event/", "ChartChangeEvent", "charts change event"),
      page("/docs/api/charts/charts-addon/", "chartsAddon", "charts add-on"),
      page("/docs/features/analysis/charts/", "Charts", "charts from a range"),
    ];
    expect(page_urls(pages, "charts")[0]).toBe("/docs/features/analysis/charts/");
  });

  it("matches a guide title in the plural and lists it before the API type", () => {
    const pages = [
      page("/docs/api/core/data-source/", "DataSource", "datasource contract"),
      page("/docs/features/data/datasources/", "Datasources", "datasource pages"),
    ];
    expect(page_urls(pages, "datasource")[0]).toBe("/docs/features/data/datasources/");
  });

  it("ranks a title that holds every word in another order above other pages", () => {
    const pages = [
      page(
        "/docs/api/core/xlsx-table-import-backend/",
        "XlsxTableImportBackend",
        "import xlsx table",
      ),
      page("/docs/import-export/xlsx-import/", "XLSX import", "import an xlsx file"),
    ];
    expect(page_urls(pages, "import xlsx")[0]).toBe("/docs/import-export/xlsx-import/");
  });

  it("keeps the API page first for a query that names code", () => {
    const pages = [
      page("/docs/start/first-grid/", "First grid", "createGrid mounts a grid"),
      page("/docs/api/core/create-grid/", "createGrid", "createGrid"),
    ];
    expect(page_urls(pages, "createGrid")[0]).toBe("/docs/api/core/create-grid/");
  });

  it("does not lift an API page whose one-word title a question holds", () => {
    const pages = [
      page("/docs/api/core/theme/", "Theme", "dark theme tokens"),
      page("/docs/features/formatting/styles/", "Styles and themes", "a dark theme"),
    ];
    expect(page_urls(pages, "dark theme")[0]).toBe("/docs/features/formatting/styles/");
  });

  it("lists the guide whose title the question names more of first", () => {
    const pages = [
      page("/docs/features/formatting/", "Formatting", "formatting and conditional formats"),
      page(
        "/docs/features/formatting/conditional-formats/",
        "Conditional formats",
        "conditional formatting rules",
      ),
    ];
    expect(page_urls(pages, "how to use conditional formatting")[0]).toBe(
      "/docs/features/formatting/conditional-formats/",
    );
  });

  it("leaves the title out of a result's excerpt, whole or cut", () => {
    const sum: PagefindResultData = {
      ...page("/docs/reference/sum/", "SUM", "sum adds numbers"),
      excerpt: "<mark>SUM.</mark> Adds its arguments.",
      sub_results: [
        {
          url: "/docs/reference/sum/#compare",
          title: "Compared with Excel",
          excerpt: "with Excel. <mark>SUM</mark> follows Excel.",
        },
      ],
    };
    expect(rankEntries([sum], "sum").map((entry) => entry.excerpt)).toEqual([
      "Adds its arguments.",
      "<mark>SUM</mark> follows Excel.",
    ]);
  });
});
