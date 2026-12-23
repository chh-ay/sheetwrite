import { expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";

import { apiPageSlugs } from "../docs/src/lib/api-page-slugs.js";
import { MOVED_PAGES, REMOVED_API_PAGES } from "../docs/src/lib/moved-pages.js";

const REPOSITORY_ROOT = resolve(import.meta.dir, "..");
const PUBLIC_API = join(REPOSITORY_ROOT, "scripts/public-api");
/** The page of one export; an entry point's own page has no name. */
const EXPORT_PAGE = /^\/docs\/api\/[^/]+\/[^/]+\/$/u;
/** A declaration in a public API list, such as `interface GridOptions`. */
const DECLARATION =
  /^(?<kind>class|enum|function|interface|namespace|type|variable) (?<name>[\w$]+)/gmu;

/** `core/index.txt` is the entry `core`, and `charts/svg.txt` is `charts-svg`. */
function export_pages(list: string): string[] {
  const entry = list.replace(/(\/index)?\.txt$/u, "").replaceAll("/", "-");
  const declarations = readFileSync(join(PUBLIC_API, list), "utf8").matchAll(DECLARATION);
  const exports = new Map<string, { name: string; kind: string }>();

  for (const { groups } of declarations) {
    const { kind = "", name = "" } = groups ?? {};
    if (!exports.has(name)) exports.set(name, { name, kind });
  }

  return [...apiPageSlugs([...exports.values()]).values()].map(
    (slug) => `/docs/api/${entry}/${slug}/`,
  );
}

// docs-site-check.ts opens every published page, but only after the site is built.
it("keeps a page or a redirect for every published API page", () => {
  const lists = [...new Bun.Glob("**/*.txt").scanSync(PUBLIC_API)];
  const pages = new Set(lists.flatMap(export_pages));
  const published = readFileSync(join(REPOSITORY_ROOT, "docs/published-urls.txt"), "utf8")
    .split("\n")
    .filter((url) => EXPORT_PAGE.test(url));
  const without_page = published.filter(
    (url) => !pages.has(url) && !(url in REMOVED_API_PAGES) && !(url in MOVED_PAGES),
  );

  expect(published).not.toBeEmpty();
  expect(
    without_page,
    "add a redirect to REMOVED_API_PAGES in docs/src/lib/moved-pages.ts",
  ).toEqual([]);
});
