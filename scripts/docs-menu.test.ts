import { describe, expect, test } from "bun:test";
import { join } from "node:path";

import { docsMenu } from "./docs-menu.js";
import { contentRoot, type MarkdownDocument } from "./docs-shared.js";

function page(path: string, ...head: string[]): MarkdownDocument {
  const lines = ["title: A page", "description: What it is about.", ...head];
  return { path: join(contentRoot, path), content: `---\n${lines.join("\n")}\n---\n\nText.\n` };
}

/** The generated reference pages stand in this folder, so every menu needs it. */
const REFERENCE = page("reference/index.md", "icon: book");

describe("docsMenu", () => {
  test("a page stands in its folder by order, under its short name, or in the list it names", () => {
    const menu = docsMenu([
      REFERENCE,
      page("start/index.md", "icon: play"),
      page("start/second.md", "order: 20", "icon: table"),
      page("start/first.mdx", "order: 10", "icon: table", "menu: Short name"),
      page("start/upgrade.md", "order: 10", "icon: arrow-up", "section: upgrading"),
      page("start/group/index.md", "order: 30", "icon: sheet"),
      page("start/group/inner.md", "order: 10", "icon: sheet"),
    ]);

    expect(menu.sections.start).toMatchObject({
      href: "/docs/start/",
      items: [
        { label: "Short name", href: "/docs/start/first/" },
        { label: "A page", href: "/docs/start/second/" },
        { href: "/docs/start/group/", items: [{ href: "/docs/start/group/inner/" }] },
      ],
    });
    expect(menu.lists.upgrading).toMatchObject([{ href: "/docs/start/upgrade/" }]);
  });

  test("names every page whose head is wrong in one run", () => {
    const wrong = [
      page("start/index.md", "icon: play", "order: 10"),
      page("start/typo.md", "oder: 10", "icon: table"),
      page("start/nowhere.md", "icon: table"),
      page("start/text.md", 'order: "10"', "icon: table"),
      page("start/picture.md", "order: 40", "icon: no-such-icon"),
      {
        path: join(contentRoot, "start/unnamed.md"),
        content: "---\ndescription: No title.\norder: 50\nicon: table\n---\n",
      },
    ];
    const read = () => docsMenu([REFERENCE, ...wrong]);
    for (const name of ["index", "typo", "nowhere", "text", "picture", "unnamed"]) {
      expect(read).toThrow(`start/${name}.md`);
    }
  });

  test("refuses two neighbours with one place, and a folder without its own page", () => {
    const start = page("start/index.md", "icon: play");
    const first = page("start/first.md", "order: 10", "icon: table");
    const same = page("start/same.md", "order: 10", "icon: table");
    expect(() => docsMenu([REFERENCE, start, first, same])).toThrow("both have order 10");
    expect(() => docsMenu([REFERENCE, first])).toThrow("no index page");
  });
});
