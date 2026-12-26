import { readFileSync } from "node:fs";
import { join, relative, sep } from "node:path";

import { element, type HastNode } from "./build-hast.js";
import { docCard, glyphElement, RELATED_CLASS, spriteIcon } from "./content-components.js";
import type { GlyphName } from "./glyphs.js";
import {
  CURRENT_RELEASE,
  DOCS_NAVIGATION,
  type NavigationItem,
  navigationBadge,
} from "./navigation.js";

/**
 * Group overview pages. `<div class="sw-section-cards"></div>` on the page of
 * a sidebar group becomes one card per page in that group, with the page's
 * description and, for a page added in the current release, a New badge, all read at build time from the
 * sidebar tree and each page's frontmatter. The sidebar stays the only list.
 */
const CARDS_TAG = "sw-section-cards";

/** The picture (cell/pictures.ts) on the card of a page. Other cards show the page's sidebar icon. */
const SECTION_PICTURES: Readonly<Record<string, string>> = {
  "/docs/features/grid/": "selection",
  "/docs/features/formatting/": "formatting",
  "/docs/features/data/": "filter",
  "/docs/features/formulas/": "dominoes",
  "/docs/features/analysis/": "groups",
  "/docs/features/collaboration/": "bottles",
  "/docs/features/worker-rendering/": "two-floors",
  "/docs/features/accessibility/": "radio",
  "/docs/tutorials/spreadsheet-app-with-ribbon/": "building",
};

/**
 * The pages listed directly under the sidebar section or group whose own page
 * is `href`.
 */
export function sectionPages(href: string): Array<NavigationItem & { href: string }> {
  const find = (items: readonly NavigationItem[]): NavigationItem | undefined => {
    for (const item of items) {
      if (item.href === href && item.items !== undefined) return item;
      const nested = find(item.items ?? []);
      if (nested !== undefined) return nested;
    }
    return undefined;
  };
  const children =
    DOCS_NAVIGATION.find((section) => section.href === href)?.items ??
    find(DOCS_NAVIGATION.flatMap((section) => section.items))?.items;
  if (children === undefined)
    throw new Error(`${href} is not the page of a sidebar section or group`);
  return children.flatMap((item) => {
    // A child group is shown through its own page.
    const page = item.href ?? item.items?.find((child) => child.href !== undefined)?.href;
    return page === undefined ? [] : [{ ...item, href: page }];
  });
}

function description(content_root: string, href: string): string {
  const base = join(content_root, href.replace(/^\/docs\//, "").replace(/\/$/, ""));
  for (const path of [
    `${base}.md`,
    `${base}.mdx`,
    join(base, "index.md"),
    join(base, "index.mdx"),
  ]) {
    let source: string;
    try {
      source = readFileSync(path, "utf8");
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code === "ENOENT") continue;
      throw error;
    }
    const match = /^description:\s*(.+)$/m.exec(source);
    if (match?.[1] === undefined) throw new Error(`${path} has no description`);
    return match[1].trim().replace(/^(["'])(.*)\1$/, "$2");
  }
  throw new Error(`no docs page for ${href}`);
}

function route_of(content_root: string, path: string): string {
  const relative_path = relative(content_root, path)
    .split(sep)
    .join("/")
    .replace(/\.mdx?$/, "");
  return `/docs/${relative_path.replace(/(^|\/)index$/, "")}/`.replace(/\/+/g, "/");
}

/** A page as `<Related>` shows it: its sidebar label, its mark, and its sidebar section's label. */
interface RelatedEntry {
  readonly label: string;
  readonly section: string;
  /** The page's product glyph: its own, its nearest group's, or its section's. */
  readonly glyph?: GlyphName;
  /** The page's sidebar icon, for a page with no glyph above it. */
  readonly icon?: string;
}

function navigation_entry(href: string): RelatedEntry {
  // The glyph of the nearest entry above, passed down as the search goes deeper.
  const find = (
    items: readonly NavigationItem[],
    inherited: GlyphName | undefined,
  ): { item: NavigationItem; glyph?: GlyphName } | undefined => {
    for (const item of items) {
      const glyph = item.glyph ?? inherited;
      if (item.href === href) return { item, glyph };
      const nested = find(item.items ?? [], glyph);
      if (nested !== undefined) return nested;
    }
    return undefined;
  };
  for (const section of DOCS_NAVIGATION) {
    const found =
      section.href === href
        ? { item: section, glyph: section.glyph }
        : find(section.items, section.glyph);
    if (found !== undefined) {
      return {
        label: found.item.label,
        section: section.label,
        glyph: found.glyph,
        icon: found.item.icon ?? section.icon,
      };
    }
  }
  throw new Error(`<Related> lists ${href}, which is not in the sidebar`);
}

function related_mark(entry: RelatedEntry): HastNode[] {
  if (entry.glyph !== undefined) return [glyphElement(entry.glyph)];
  return entry.icon === undefined ? [] : [spriteIcon(entry.icon)];
}

/**
 * `<Related>`'s rows: one link per page, with its sidebar glyph, section,
 * sidebar label and description, so the list is never out of step with the
 * pages it names.
 */
function related_rows(content_root: string, pages: readonly string[]): HastNode {
  const text = (value: string): HastNode => ({ type: "text", value });
  return element(
    "nav",
    [
      element("p", [text("Read next")], { className: ["sw-related__label"] }),
      element(
        "ul",
        pages.map((href) => {
          const entry = navigation_entry(href);
          return element(
            "li",
            [
              element(
                "a",
                [
                  ...related_mark(entry),
                  element("span", [text(entry.section)], { className: ["sw-related__section"] }),
                  element("span", [text(entry.label)], { className: ["sw-related__title"] }),
                  element("span", [text(description(content_root, href))], {
                    className: ["sw-related__text"],
                  }),
                  spriteIcon("arrow-right"),
                ],
                { className: ["sw-related__link"], href },
              ),
            ],
            {},
          );
        }),
        { className: ["sw-related__list"] },
      ),
    ],
    { className: [RELATED_CLASS], ariaLabel: "Read next" },
  );
}

/** Rehype plugin; `contentRoot` is docs/src/content/docs. */
export function renderSectionCards(options: { contentRoot: string }) {
  return (tree: HastNode, file: { path?: string }): void => {
    const visit = (node: HastNode): void => {
      const children = node.children ?? [];
      for (const [index, child] of children.entries()) {
        const classes = child.properties?.className;
        const related_pages = child.properties?.dataPages;
        if (
          child.tagName === "div" &&
          Array.isArray(classes) &&
          classes.includes(RELATED_CLASS) &&
          typeof related_pages === "string"
        ) {
          children[index] = related_rows(options.contentRoot, related_pages.split(" "));
          continue;
        }
        if (child.tagName !== "div" || !Array.isArray(classes) || !classes.includes(CARDS_TAG)) {
          visit(child);
          continue;
        }
        if (file.path === undefined) throw new Error(`${CARDS_TAG} needs a source file`);
        const pages = sectionPages(route_of(options.contentRoot, file.path));
        const cards = pages.map((page) => {
          // The current release is the newest one, the next release included.
          const is_new = navigationBadge(page, CURRENT_RELEASE) === "new";
          const picture = SECTION_PICTURES[page.href];
          return docCard({
            title: page.label,
            href: page.href,
            body: [{ type: "text", value: description(options.contentRoot, page.href) }],
            picture,
            icon: picture === undefined ? sidebar_icon(page) : undefined,
            badge: is_new
              ? element("span", [{ type: "text", value: "New" }], {
                  className: ["sw-nav-badge"],
                  dataBadge: "new",
                })
              : undefined,
          });
        });
        children[index] = element("div", cards, {
          className: ["sw-card-group", CARDS_TAG],
          dataCols: "2",
        });
      }
    };
    visit(tree);
  };
}

/** The page's sidebar icon, when the sidebar gives it one. */
function sidebar_icon(page: NavigationItem): string | undefined {
  return "icon" in page && typeof page.icon === "string" ? page.icon : undefined;
}

/** The same cards as a Markdown list, for plain-text outputs. */
export function sectionCardsMarkdown(
  route: string,
  describe: (href: string) => string | undefined,
  absolute: (href: string) => string,
): string {
  return sectionPages(route)
    .map((page) => {
      const text = describe(page.href);
      return `- [${page.label}](${absolute(page.href)})${text === undefined ? "" : `: ${text}`}`;
    })
    .join("\n");
}
