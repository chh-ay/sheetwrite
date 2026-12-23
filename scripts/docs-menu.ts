import { basename, dirname, extname, join, relative } from "node:path";

import { ICON_NAMES, type IconName } from "../docs/src/icons/icon-names.js";
import type { GlyphName } from "../docs/src/lib/glyphs.js";
import type { NavigationItem, NavigationSection } from "../docs/src/lib/navigation.js";
import { routeForContentPath } from "./docs-paths.js";
import { contentRoot, isGeneratedContent, type MarkdownDocument, posix } from "./docs-shared.js";

/**
 * The documentation's menu, made from what each page says in its head. A
 * page stands in the menu of its folder; a folder's `index` page is the
 * folder's own entry. `docs/src/lib/navigation.ts` puts the folders in order.
 */

/** The fields a page's head may have, and what each must hold. */
const HEAD_FIELDS = {
  title: "text",
  /** The browser's title, when it should differ from the heading. */
  headTitle: "text",
  description: "text",
  /** The page's name in the menu, when it should be shorter than the title. */
  menu: "text",
  /**
   * The page's place among its neighbours, lowest first. In tens, so a new
   * page fits between two. A top folder's `index` page has none:
   * `navigation.ts` puts the top folders in order.
   */
  order: "number",
  /** A list outside the page's folder, for a page that belongs elsewhere: `upgrading`. */
  section: "text",
  icon: "text",
  glyph: "text",
  /** The release that added the page, and the last one that changed much of it. */
  added: "text",
  updated: "text",
} as const;

type HeadField = keyof typeof HEAD_FIELDS;

interface MenuPage {
  /** The page's file, relative to the content root. */
  readonly path: string;
  readonly label: string;
  /** Unset for a top folder's `index` page. */
  readonly order?: number;
  readonly section?: string;
  readonly icon: IconName;
  readonly glyph?: GlyphName;
  readonly added?: string;
  readonly updated?: string;
}

interface DocsMenu {
  /** The folders at the top, by folder name, each with its `index` page as its entry. */
  readonly sections: Readonly<Record<string, Omit<NavigationSection, "tab">>>;
  /** The lists that pages name with `section`. */
  readonly lists: Readonly<Record<string, readonly NavigationItem[]>>;
}

/** The release pages: their list and its order come from the release registry. */
const RELEASES_FOLDER = "releases";

/** The entries of pages that the docs generator writes. They have no file in the repository to say it. */
const GENERATED_PAGES: readonly MenuPage[] = [
  {
    path: "performance/index.md",
    label: "Performance",
    icon: "gauge",
    glyph: "site:performance",
  },
  { path: "performance/render.md", label: "Render", order: 10, icon: "monitor" },
  { path: "performance/data-engine.md", label: "Data engine", order: 20, icon: "rows" },
  { path: "performance/core-write-path.md", label: "Core write path", order: 30, icon: "write" },
  {
    path: "performance/formula-engine.md",
    label: "Formula engine",
    order: 40,
    icon: "formula-engine",
  },
  { path: "performance/xlsx-codec.md", label: "XLSX codec", order: 50, icon: "xlsx" },
  { path: "performance/delivery-size.md", label: "Delivery size", order: 60, icon: "weight" },
  { path: "performance/memory.md", label: "Memory", order: 70, icon: "memory" },
  {
    path: "performance/release-comparison.md",
    label: "Release comparison",
    order: 80,
    icon: "versions",
  },
  {
    path: "performance/benchmark-protocol.md",
    label: "Benchmark protocol",
    order: 90,
    icon: "clock",
  },
  { path: "reference/errors.md", label: "Errors", order: 40, icon: "warning" },
  {
    path: "reference/package-entry-points.md",
    label: "Package entry points",
    order: 50,
    icon: "layers",
  },
  { path: "reference/moved-guides.md", label: "Moved pages", order: 60, icon: "arrow-right" },
  {
    path: "reference/compatibility-results.md",
    label: "Compatibility results",
    order: 20,
    section: "compatibility",
    icon: "check",
  },
  {
    path: "reference/excel-function-coverage.md",
    label: "Excel function coverage",
    order: 30,
    section: "compatibility",
    icon: "check",
  },
];

function is_head_field(name: string): name is HeadField {
  return Object.hasOwn(HEAD_FIELDS, name);
}

function is_icon(name: string): name is IconName {
  return ICON_NAMES.some((known) => known === name);
}

/** The fields of a page's head; throws at a field that no page has, or one with the wrong kind of value. */
function page_head(document: MarkdownDocument): Partial<Record<HeadField, string | number>> {
  const yaml = /^---\n([\s\S]*?)\n---\n/.exec(document.content)?.[1];
  if (yaml === undefined) throw new Error("has no head");
  const head: Partial<Record<HeadField, string | number>> = {};
  for (const [name, value] of Object.entries(Bun.YAML.parse(yaml) as object)) {
    if (!is_head_field(name)) {
      throw new Error(`has "${name}" in its head; use ${Object.keys(HEAD_FIELDS).join(", ")}`);
    }
    if (typeof value !== (HEAD_FIELDS[name] === "number" ? "number" : "string")) {
      throw new Error(`needs a ${HEAD_FIELDS[name]} for "${name}" in its head`);
    }
    head[name] = value;
  }
  return head;
}

function menu_page(path: string, document: MarkdownDocument): MenuPage {
  const { title, menu, order, section, icon, glyph, added, updated } = page_head(document);
  if (title === undefined) throw new Error('needs "title" in its head');
  const is_top_folder =
    section === undefined && dirname(path) !== "." && parent_folder(path) === "";
  if (is_top_folder && order !== undefined) {
    throw new Error(
      'has "order" in its head; docs/src/lib/navigation.ts puts the top folders in order',
    );
  }
  if (!is_top_folder && order === undefined) {
    throw new Error('needs "order" in its head: its place among the pages of its folder');
  }
  if (typeof icon !== "string" || !is_icon(icon)) {
    throw new Error(`needs an "icon" of docs/src/icons/icon-names.ts in its head, not ${icon}`);
  }
  return {
    path,
    label: String(menu ?? title),
    icon,
    ...(typeof order === "number" && { order }),
    ...(section !== undefined && { section: String(section) }),
    // The glyph sheet is built with the core package; docs/test/icons.test.ts checks the names against it.
    ...(glyph !== undefined && { glyph: glyph as GlyphName }),
    ...(added !== undefined && { added: String(added) }),
    ...(updated !== undefined && { updated: String(updated) }),
  };
}

const folder_of = (path: string): string => (dirname(path) === "." ? "" : dirname(path));

/** The folder that a page has as its own: `grid` for `grid/index.md`. */
function own_folder(path: string): string | undefined {
  return basename(path, extname(path)) === "index" ? folder_of(path) : undefined;
}

/** The folder whose entries a page stands among; empty for the top. */
function parent_folder(path: string): string {
  return folder_of(own_folder(path) ?? path);
}

/** The menu of these pages. Throws when two neighbours claim one place, or a folder has no `index` page. */
function menu_of(pages: readonly MenuPage[]): DocsMenu {
  const by_parent = Map.groupBy(pages, ({ path, section }) => section ?? parent_folder(path));

  const entry = (page: MenuPage) => {
    const { label, icon, glyph, added, updated } = page;
    const folder = own_folder(page.path);
    const items = folder === undefined || folder === "" ? [] : items_of(folder);
    return {
      label,
      href: routeForContentPath(contentRoot, join(contentRoot, page.path)),
      icon,
      glyph,
      added,
      updated,
      ...(items.length > 0 && { items }),
    };
  };
  const items_of = (parent: string): NavigationItem[] => {
    const neighbours = (by_parent.get(parent) ?? []).toSorted(
      (a, b) => (a.order ?? 0) - (b.order ?? 0),
    );
    for (const [index, page] of neighbours.entries()) {
      const previous = neighbours[index - 1];
      if (previous !== undefined && previous.order === page.order) {
        throw new Error(`${previous.path} and ${page.path} both have order ${page.order}`);
      }
    }
    return neighbours.map(entry);
  };

  const folders = new Set(pages.map((page) => own_folder(page.path)));
  const named_lists = new Set(
    pages.map((page) => page.section).filter((name) => name !== undefined),
  );
  for (const [parent, [first]] of by_parent) {
    if (parent === "" || folders.has(parent) || named_lists.has(parent)) continue;
    throw new Error(`${first?.path}: its folder has no index page`);
  }
  return {
    sections: Object.fromEntries(
      (by_parent.get("") ?? []).map((page) => {
        const name = own_folder(page.path) ?? page.path;
        const { label, href, icon, glyph, items = [] } = entry(page);
        return [name, { label, href, icon, glyph, items }];
      }),
    ),
    lists: Object.fromEntries([...named_lists].sort().map((name) => [name, items_of(name)])),
  };
}

/** The menu of the documentation's pages. Reports every page whose head is wrong at once. */
export function docsMenu(documents: readonly MarkdownDocument[]): DocsMenu {
  const pages: MenuPage[] = [...GENERATED_PAGES];
  const problems: string[] = [];
  for (const document of documents) {
    const path = posix(relative(contentRoot, document.path));
    if (isGeneratedContent(document.path) || path.startsWith(`${RELEASES_FOLDER}/`)) continue;
    try {
      pages.push(menu_page(path, document));
    } catch (error) {
      if (!(error instanceof Error)) throw error;
      problems.push(`docs/src/content/docs/${path} ${error.message}`);
    }
  }
  if (problems.length > 0) throw new Error(problems.join("\n"));
  return menu_of(pages);
}
