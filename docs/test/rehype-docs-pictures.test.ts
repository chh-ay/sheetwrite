import { expect, test } from "bun:test";

import { compile } from "@mdx-js/mdx";

import { SOLID_MDX_OPTIONS } from "../src/lib/recma-solid-elements.ts";
import { rehypeDocsPictures } from "../src/lib/rehype-docs-pictures.ts";

interface Heading {
  tagName?: string;
  properties?: Record<string, unknown>;
  children?: { value?: string }[];
}

/** Gives each h2 the id rehype-slug would: its lowercased words joined by hyphens. */
const slug_headings = () => (tree: { children: Heading[] }) => {
  for (const node of tree.children) {
    if (node.tagName !== "h2") continue;
    const text = (node.children ?? []).map((child) => child.value ?? "").join("");
    node.properties = { ...node.properties, id: text.toLowerCase().replaceAll(" ", "-") };
  }
};

/** Compiles `source` as the docs page at `page` (a path under docs/src/content/docs/). */
async function compile_page(page: string, source: string): Promise<string> {
  const file = await compile(
    { value: source, path: `/repo/docs/src/content/docs/${page}` },
    { ...SOLID_MDX_OPTIONS, rehypePlugins: [slug_headings, rehypeDocsPictures] },
  );
  return String(file);
}

test("a placed picture follows its heading, and the page imports the picture and its stylesheet", async () => {
  const output = await compile_page(
    "concepts/calculation-engine.md",
    [
      "Lead.",
      "## What happens on an edit",
      "## Spills",
      "Text.",
      "## Paged data and values still loading",
      "## Errors are values",
      "## Volatile functions",
    ].join("\n\n"),
  );
  expect(output).toContain('<h2 id="spills">{"Spills"}</h2><CellPicture name="spill" />');
  expect(output).toMatch(/import CellPicture from ".*\/cell\/CellPicture\.tsx"/);
  expect(output).toMatch(/import artStylesheet from ".*\/art\/art\.css\?url"/);
  expect(output).toContain("export const stylesheets = [artStylesheet]");
});

test("a lead placement follows the first paragraph", async () => {
  const output = await compile_page("import-export/index.md", "Lead.\n\nMore.");
  expect(output).toContain('<p>{"Lead."}</p><CellPicture name="airport" />');
});

test("a placement whose heading is gone fails the build", async () => {
  await expect(
    compile_page("concepts/runtime-ownership.md", "## Architecture at a glance"),
  ).rejects.toThrow(
    "/docs/concepts/runtime-ownership/: no heading #virtualization--scaled-scroll for the scrolling picture",
  );
});

test("a screenshot placement adds the framed capture, beside the page's picture, and links both stylesheets", async () => {
  const output = await compile_page(
    "features/formatting/number-formats.md",
    "Lead.\n\n## Format codes",
  );
  expect(output).toMatch(/<p>\{"Lead\."\}<\/p><figure class="sw-frame">/);
  expect(output).toContain('src="/figures/shots/number-formats-light-1x.avif"');
  expect(output).toContain('src="/figures/shots/number-formats-dark-1x.avif"');
  expect(output).toContain(
    '<h2 id="format-codes">{"Format codes"}</h2><CellPicture name="mirrors" />',
  );
  expect(output).toMatch(/import shotStylesheet from ".*figures\.css\?url"/);
  expect(output).toContain("export const stylesheets = [artStylesheet, shotStylesheet]");
});

test("a screenshot placement with narrow crops shows each crop with its own caption", async () => {
  const output = await compile_page("features/grid/index.md", "Cards.");
  expect(output).toContain('src="/figures/shots/grid-overview-tablet-light-1x.avif"');
  expect(output).toContain('src="/figures/shots/grid-overview-phone-light-1x.avif"');
  expect(output).toContain("sw-frame__caption--narrow");
});

test("a start placement goes before the first element of the body", async () => {
  const output = await compile_page("features/grid/index.md", "Cards.");
  expect(output).toMatch(/<figure class="sw-frame">.*<p>\{"Cards\."\}<\/p>/s);
  expect(output).toContain('src="/figures/shots/grid-overview-light-1x.avif"');
});

test("a page without art compiles unchanged", async () => {
  const output = await compile_page("reference/compatibility-results.md", "## Results");
  expect(output).not.toContain("CellPicture");
  expect(output).not.toContain("Stylesheet");
});
