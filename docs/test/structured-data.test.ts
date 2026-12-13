import { describe, expect, it } from "bun:test";

import { documentStructuredData, siteStructuredData } from "../src/lib/seo.js";

interface ListItem {
  readonly position: number;
  readonly name: string;
  readonly item?: string;
}

function breadcrumbs(json: string): ListItem[] {
  const parsed = JSON.parse(json) as { "@graph": Array<Record<string, unknown>> };
  const list = parsed["@graph"].find((node) => node["@type"] === "BreadcrumbList");
  return (list?.itemListElement ?? []) as ListItem[];
}

describe("documentation breadcrumb structured data", () => {
  it("gives every breadcrumb a URL when a section in the trail has no page", () => {
    const items = breadcrumbs(
      documentStructuredData({
        title: "ColumnarData",
        description: "Columnar data type.",
        href: "/docs/api/core/columnar-data/",
        trail: [
          { label: "Docs", href: "/docs/" },
          { label: "API" },
          { label: "Core", href: "/docs/api/core/" },
          { label: "ColumnarData" },
        ],
      }),
    );

    expect(items.map((item) => [item.position, item.name, item.item])).toEqual([
      [1, "Docs", "https://www.sheetwrite.dev/docs/"],
      [2, "Core", "https://www.sheetwrite.dev/docs/api/core/"],
      [3, "ColumnarData", "https://www.sheetwrite.dev/docs/api/core/columnar-data/"],
    ]);
  });
});

function site_graph(): Array<Record<string, unknown>> {
  const parsed = JSON.parse(siteStructuredData({ description: "Engine.", version: "1.2.3" })) as {
    "@graph": Array<Record<string, unknown>>;
  };
  return parsed["@graph"];
}

describe("site-wide structured data", () => {
  it("names Sheetwrite as an Organization that publishes the WebSite and the source", () => {
    const graph = site_graph();
    const node = (type: string) => graph.find((item) => item["@type"] === type);
    const organization = node("Organization");
    expect(organization).toMatchObject({
      "@id": "https://www.sheetwrite.dev/#organization",
      name: "Sheetwrite",
      url: "https://www.sheetwrite.dev/",
      logo: "https://www.sheetwrite.dev/favicon.svg",
      sameAs: ["https://github.com/chh-ay/sheetwrite", "https://www.npmjs.com/org/sheetwrite"],
    });
    const publisher = { "@id": "https://www.sheetwrite.dev/#organization" };
    expect(node("WebSite")).toMatchObject({
      name: "Sheetwrite",
      alternateName: ["SheetWrite", "sheetwrite.dev"],
      url: "https://www.sheetwrite.dev/",
      publisher,
    });
    expect(node("SoftwareSourceCode")).toMatchObject({
      name: "Sheetwrite",
      codeRepository: "https://github.com/chh-ay/sheetwrite",
      programmingLanguage: ["TypeScript", "Rust"],
      version: "1.2.3",
      author: publisher,
      publisher,
    });
  });
});
