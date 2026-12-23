import { expect, it } from "bun:test";

import { compile } from "@mdx-js/mdx";

import { refuseMarkupAsText } from "../src/lib/markup-as-text.js";

const built = (value: string) =>
  compile({ path: "start/page.mdx", value }, { rehypePlugins: [refuseMarkupAsText] });

it.each([
  // Markdown takes no backtick in an opening line, so this is a paragraph and
  // the closing line opens a block that swallows the rest of the page.
  [
    "a fence that Markdown rejects",
    'Lead.\n\n```sheet label="Use `A1`"\n| 1 |\n```\n\n## Next',
    "```sheet",
  ],
  ["a component's tag", "Lead.\n\n\\<Card title='A'>", "<Card"],
])("%s as text stops the build with the page and line", async (_, page, markup) => {
  await expect(built(page)).rejects.toThrow("start/page.mdx:3");
  await expect(built(page)).rejects.toThrow(markup);
});

it("code may show markup, and text may hold tags that are no component", async () => {
  await built("`<Card>` and \\<A id='1'>\n\n```mdx\n<Card />\n```");
});
