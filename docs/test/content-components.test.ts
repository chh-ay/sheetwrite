import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";

import { compile, evaluate } from "@mdx-js/mdx";
import { renderToStaticMarkup } from "react-dom/server";
import * as runtime from "react/jsx-runtime";
import remarkFrontmatter from "remark-frontmatter";
import remarkGfm from "remark-gfm";

import { contentComponents } from "../src/lib/content-components.ts";
import { renderGridResults } from "../src/lib/grid-result.ts";
import { RELEASES } from "../src/lib/releases.ts";

/** Drops the page's imports and exports, which only the docs build can resolve. */
function without_module_code() {
  return (tree: { children: Array<{ type: string }> }) => {
    tree.children = tree.children.filter((child) => child.type !== "mdxjsEsm");
  };
}

/** An MDX page rendered to HTML with only the content-components plugin. */
async function render(source: string): Promise<string> {
  const { default: Page } = await evaluate(source, {
    ...runtime,
    rehypePlugins: [contentComponents, without_module_code],
  });
  return renderToStaticMarkup(runtime.jsx(Page, {}));
}

describe("content components", () => {
  it("gives every screenshot image a width, a height and alt text", async () => {
    const html = await render(`<Screenshot name="dashboard" alt="A dashboard" size="panel" />`);
    const images = html.match(/<img [^>]*>/g) ?? [];
    expect(images.length).toBeGreaterThan(0);
    for (const image of images) {
      expect(image).toMatch(/ width="\d+"[^>]* height="\d+"|height="\d+"[^>]* width="\d+"/);
      expect(image).toContain('alt="A dashboard"');
    }
  });

  it("dates an update from the release registry", async () => {
    const html = await render(`<Update version="0.6.1">Faster edits.</Update>`);
    expect(html).toContain(
      '<time class="sw-update__date" dateTime="2026-10-30">Oct 30, 2026</time>',
    );
    // The version is the entry's heading, so the page outline lists versions.
    expect(html).toContain(
      '<h2 class="sw-update__version" id="v0-6-1"><a href="/docs/releases/0.6.1/">0.6.1</a></h2>',
    );
    const next = RELEASES.find((release) => release.unreleased === true);
    if (next !== undefined) {
      const entry = await render(`<Update version="${next.version}">Next.</Update>`);
      expect(entry).toContain('<span class="sw-update__date">Next release</span>');
      expect(entry).toContain(`>${next.version} (next)</a>`);
    }
  });

  it("splits a compare's blocks at its --- line into the before and the after", async () => {
    const html = await render(
      [
        `<Compare before="0.7" after="0.8.0">`,
        "",
        "```sh\nnpm install old\n```",
        "",
        "```js\nold();\n```",
        "",
        "---",
        "",
        "```js\nnew();\n```",
        "",
        "</Compare>",
      ].join("\n"),
    );
    const [before = "", after = ""] = html.split('data-side="after"');
    expect(before).toContain("npm install old");
    expect(before).toContain("old();");
    expect(before).not.toContain("new();");
    expect(after).toContain("new();");
    expect(html).toContain('data-kind="code"');
  });

  it("gives an MDX page's result table the grid-result treatment, as a Markdown page's", async () => {
    const source = readFileSync(
      new URL("../src/content/docs/features/analysis/pivot-tables.mdx", import.meta.url),
      "utf8",
    );
    const { default: Page } = await evaluate(source, {
      ...runtime,
      remarkPlugins: [remarkFrontmatter, remarkGfm],
      rehypePlugins: [contentComponents, renderGridResults, without_module_code],
    });
    // The page's live grid loads in the browser; here it draws nothing.
    const html = renderToStaticMarkup(runtime.jsx(Page, { components: { LiveGrid: () => null } }));
    // The result table gains its sheet frame and column letters.
    expect(html).toContain("sw-grid-result__sheet");
    expect(html).toContain("sw-grid-result__corner");
  });

  it("links the stylesheets of the components a page uses that most pages do not", async () => {
    const module_code = async (source: string) =>
      String(await compile(source, { rehypePlugins: [contentComponents] }));
    const code = await module_code(
      `<Accordion title="Why">Because.</Accordion>\n\n<Note>Plain.</Note>`,
    );
    expect(code).toContain('import stylesheet0 from "/src/styles/content/accordion.css?url";');
    expect(code).toContain("export const stylesheets = [stylesheet0];");
    expect(await module_code("<Note>Only shared styles.</Note>")).not.toContain("stylesheets");
  });
});
