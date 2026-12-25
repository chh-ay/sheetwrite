import apiNav from "../generated/api-nav.json" with { type: "json" };
// The authored pages' places, from their heads (scripts/docs-menu.ts).
import docsMenu from "../generated/docs-menu.json" with { type: "json" };
// Formula family pages; formula-nav.json is emitted by docs:generate.
import formulaNav from "../generated/formula-nav.json" with { type: "json" };
import releaseFacts from "../generated/release-facts.json" with { type: "json" };
import type { IconName } from "../icons/icon-names.js";
import type { GlyphName } from "./glyphs.js";
import { minorVersion } from "./releases.js";

interface NavigationEntry {
  label: string;
  /** The entry's icon, from the Sheetwrite sprite. */
  icon?: IconName;
  /**
   * The product glyph a group row shows in the sidebar, and a feature page
   * beside its title (lib/glyphs.ts). Page rows show none.
   */
  glyph?: GlyphName;
  /** Release that added the page; it shows "New" for each patch of that minor release. */
  added?: string;
  /** Release that changed the page substantially; it shows "Updated" likewise. */
  updated?: string;
}

/** An entry a link can point at: previous/next and cross-links need a page. */
export interface NavigationPage extends NavigationEntry {
  readonly href: string;
  items?: readonly NavigationItem[];
}

/** A group that nests entries to any depth, with no page of its own. */
interface NavigationGroup extends NavigationEntry {
  href?: undefined;
  items: readonly NavigationItem[];
}

/**
 * One sidebar entry. A page may also be a group; an entry needs a page, a
 * group or both, so a bad entry does not compile.
 */
export type NavigationItem = NavigationPage | NavigationGroup;

/**
 * The parts of the site a page belongs to: the kinds of page of
 * https://diataxis.fr, and the showcases. `releases` has no sheet tab: the
 * title bar's version leads to it.
 */
export type DocsTabId = "learn" | "howto" | "reference" | "explain" | "releases" | "showcases";

/** One of the sheet tabs: its name and the page it opens. */
export interface DocsTab {
  readonly id: DocsTabId;
  readonly label: string;
  readonly href: string;
}

/** The sheet tabs after Home, in order, the same on every page: by what a reader came to do. */
export const DOCS_TABS: readonly DocsTab[] = [
  { id: "learn", label: "Learn", href: "/docs/start/" },
  { id: "howto", label: "How to", href: "/docs/features/" },
  { id: "reference", label: "Reference", href: "/docs/reference/" },
  { id: "explain", label: "How it works", href: "/docs/concepts/" },
  { id: "showcases", label: "Showcases", href: "/showcases/" },
];

/**
 * Pages whose title names their part of the documentation, so they take no
 * eyebrow above it.
 */
export const TAB_LANDING_PAGES: ReadonlySet<string> = new Set([
  "/docs/",
  "/docs/api/",
  "/docs/reference/formula-functions/",
  releaseFacts.releasesHref,
]);

export interface NavigationSection {
  label: string;
  /** The tab whose sidebar lists this section. */
  tab: DocsTabId;
  /** The section's overview page, which lists its pages as cards. */
  href?: string;
  /** The icon of the section's overview row, when it has an overview page. */
  icon?: IconName;
  /** The product glyph beside the section's name in the sidebar (lib/glyphs.ts). */
  glyph?: GlyphName;
  items: readonly NavigationItem[];
}

/** Each API package's icon, by package name. */
const API_PACKAGE_ICONS: Readonly<Record<string, IconName>> = {
  "@sheetwrite/charts": "chart",
  "@sheetwrite/core": "sheet",
  "@sheetwrite/formula-assist": "function",
  "@sheetwrite/queries": "database",
  "@sheetwrite/react": "framework-react",
  "@sheetwrite/svelte": "framework-svelte",
  "@sheetwrite/vue": "framework-vue",
  "@sheetwrite/wasm": "bolt",
  "@sheetwrite/xlsx": "xlsx",
};

/** An API package's icon. Every package has its own; a new one must add it here. */
function api_package_icon(name: string): IconName {
  const icon = API_PACKAGE_ICONS[name];
  if (icon === undefined) throw new Error(`No sidebar icon for API package ${name}`);
  return icon;
}

/** Each formula family page's icon, by the family's route slug. */
const FORMULA_FAMILY_ICONS: Readonly<Record<string, IconName>> = {
  array: "spill",
  database: "database",
  "date-time": "clock",
  engineering: "sliders",
  financial: "currency",
  "information-error": "info",
  "logical-control": "logic",
  "lookup-reference": "search",
  math: "plus",
  statistical: "chart",
  text: "type",
};

/** A formula family page's icon. Every family has its own; a new one must add it here. */
function formula_family_icon(href: string): IconName {
  const slug = /\/formula-functions\/([^/]+)\/$/.exec(href)?.[1] ?? "";
  const icon = FORMULA_FAMILY_ICONS[slug];
  if (icon === undefined) throw new Error(`No sidebar icon for formula family ${slug}`);
  return icon;
}

/** Narrows a linkable entry without copying its authored metadata. */
function is_page(item: NavigationItem): item is NavigationPage {
  return item.href !== undefined;
}

/** The one generated section; the authored sections leave it out. */
const API_PACKAGES_LABEL = "API packages";

/**
 * The newest release the docs describe, published or next: only pages it
 * added carry "New". The release links list the newest release first.
 */
export const CURRENT_RELEASE: string =
  /\/releases\/([^/]+)\/$/.exec(releaseFacts.links[1]?.href ?? "")?.[1] ??
  releaseFacts.latest.version;

/** A folder's section: its `index` page and the folder's pages, as their heads say. */
function folder_section(name: keyof typeof docsMenu.sections, tab: DocsTabId): NavigationSection {
  return { ...(docsMenu.sections[name] as Omit<NavigationSection, "tab">), tab };
}

/** The pages that name this list as their `section`. */
function listed_pages(name: keyof typeof docsMenu.lists): readonly NavigationItem[] {
  return docsMenu.lists[name] as readonly NavigationItem[];
}

export const DOCS_NAVIGATION: readonly NavigationSection[] = [
  { label: "Overview", tab: "learn", items: listed_pages("overview") },
  folder_section("start", "learn"),
  folder_section("frameworks", "learn"),
  folder_section("concepts", "explain"),
  folder_section("features", "howto"),
  folder_section("import-export", "howto"),
  folder_section("tutorials", "learn"),
  folder_section("performance", "explain"),
  folder_section("reference", "reference"),
  {
    // Generated from package exports; api-nav.json is emitted by docs:generate.
    label: API_PACKAGES_LABEL,
    tab: "reference",
    glyph: "site:packages",
    items: [
      { label: "All entry points", href: "/docs/api/", icon: "package" },
      ...apiNav.map((entry) => ({ ...entry, icon: api_package_icon(entry.label) })),
    ],
  },
  {
    label: "Formula functions",
    tab: "reference",
    glyph: "autoSum",
    items: [
      { label: "Overview", href: "/docs/reference/formula-functions/", icon: "formula" },
      ...formulaNav.map((entry) => ({ ...entry, icon: formula_family_icon(entry.href) })),
    ],
  },
  {
    // What matches Excel, what differs and how it is checked, in one place.
    label: "Compatibility with Excel",
    tab: "reference",
    glyph: "site:compatibility",
    items: listed_pages("compatibility"),
  },
  {
    label: "Releases",
    tab: "releases",
    glyph: "site:releases",
    // "All releases" leads; each release has the release glyph.
    items: releaseFacts.links.map((link, index) => ({
      ...link,
      icon: index === 0 ? ("history" as const) : ("release" as const),
    })),
  },
  {
    // The upgrade guides sit with the releases they belong to, newest first.
    label: "Upgrading",
    tab: "releases",
    glyph: "site:upgrading",
    items: listed_pages("upgrading"),
  },
];

/** The sections of a tab, as Contents lists them. */
export function tabSections(tab: DocsTabId): readonly NavigationSection[] {
  return DOCS_NAVIGATION.filter((section) => section.tab === tab);
}

/**
 * The tab a documentation page belongs to: the tab of its navigation section,
 * or, for pages outside the navigation (generated API symbols, moved pages),
 * the tab whose landing path prefixes it.
 */
export function tabForHref(activeHref: string | undefined): DocsTabId {
  const section = nearestNavigationItem(activeHref)?.section;
  const tab = DOCS_NAVIGATION.find((entry) => entry.label === section)?.tab;
  if (tab !== undefined) return tab;
  if (activeHref?.startsWith("/docs/api/") || activeHref?.startsWith("/docs/reference/")) {
    return "reference";
  }
  if (activeHref?.startsWith(releaseFacts.releasesHref)) return "releases";
  return "howto";
}

/** Depth-first pages of a tree, in the order a reader sees them in the sidebar. */
export function navigationPages(items: readonly NavigationItem[]): NavigationPage[] {
  const pages: NavigationPage[] = [];
  const visit = (item: NavigationItem): void => {
    if (is_page(item)) pages.push(item);
    for (const child of item.items ?? []) visit(child);
  };
  for (const item of items) visit(item);
  return pages;
}

/**
 * The authored sections, in sidebar order. The generated API packages are
 * left out, so a reader never gets a "Next" link that hops between hundreds of
 * generated entry points, and llms.txt lists only authored guides.
 */
export const AUTHORED_NAVIGATION: readonly NavigationSection[] = DOCS_NAVIGATION.filter(
  (section) => section.label !== API_PACKAGES_LABEL,
);

/**
 * Reading order for previous/next links: every authored page in sidebar
 * order, with a section's overview page before the pages it lists.
 */
const READING_ORDER: readonly NavigationPage[] = navigationPages(
  AUTHORED_NAVIGATION.flatMap((section) =>
    section.href === undefined
      ? section.items
      : [{ label: section.label, href: section.href }, ...section.items],
  ),
);

export type NavigationBadge = "new" | "updated";

/**
 * Badge for an entry in the given release. A group shows the strongest badge
 * of its pages, so a collapsed group still tells the reader something inside
 * it changed. Badges compare minor versions, so patch releases keep them and
 * the next minor release removes them.
 */
export function navigationBadge(
  item: NavigationItem,
  release: string,
): NavigationBadge | undefined {
  const minor = minorVersion(release);
  const same_minor = (version: string | undefined) =>
    version !== undefined && minorVersion(version) === minor;

  if (same_minor(item.added)) return "new";

  let badge: NavigationBadge | undefined = same_minor(item.updated) ? "updated" : undefined;
  for (const child of item.items ?? []) {
    const child_badge = navigationBadge(child, release);
    if (child_badge === "new") return "new";
    badge ??= child_badge;
  }
  return badge;
}

/** A page's group: the pages that stand beside its title. */
export interface PageGroup {
  readonly label: string;
  readonly pages: readonly NavigationPage[];
  /** Pages of the group that `pages` leaves out. */
  readonly hidden: number;
}

/** More cells than this make the head of a page taller than its title. */
const MOST_NEIGHBOURS = 8;

/**
 * The pages of a page's own group, in order; of a long group those around
 * the page. A group inside it stands for itself, with its first page's address.
 */
export function pageGroup(activeHref: string | undefined): PageGroup | undefined {
  const location = nearestNavigationItem(activeHref);
  if (location === undefined) return undefined;
  const group = location.ancestors.at(-1);
  const section = DOCS_NAVIGATION.find(({ label }) => label === location.section);
  const items = group?.items ?? section?.items ?? [];
  const pages = items.flatMap((item) => {
    const href = is_page(item) ? item.href : navigationPages([item])[0]?.href;
    return href === undefined ? [] : [{ label: item.label, href }];
  });
  if (pages.length < 2) return undefined;
  const at = Math.max(
    0,
    pages.findIndex(({ href }) => href === location.href),
  );
  const first = Math.min(
    Math.max(0, at - MOST_NEIGHBOURS / 2 + 1),
    Math.max(0, pages.length - MOST_NEIGHBOURS),
  );
  return {
    label: group?.label ?? location.section,
    pages: pages.slice(first, first + MOST_NEIGHBOURS),
    hidden: Math.max(0, pages.length - MOST_NEIGHBOURS),
  };
}

export interface DocumentNeighbours {
  previous?: NavigationPage;
  next?: NavigationPage;
}

/**
 * Neighbours of a page that is itself a sidebar entry. Generated symbol pages
 * and anything else outside the reading order have none: their neighbours
 * would be unrelated packages rather than the next step in a guide.
 */
export function documentNeighbours(activeHref: string | undefined): DocumentNeighbours {
  if (activeHref === undefined) return {};
  const index = READING_ORDER.findIndex((item) => item.href === activeHref);
  if (index === -1) return {};
  const neighbours: DocumentNeighbours = {};
  const previous = READING_ORDER[index - 1];
  const next = READING_ORDER[index + 1];
  if (previous !== undefined) neighbours.previous = previous;
  if (next !== undefined) neighbours.next = next;
  return neighbours;
}

/** Where a page sits in the navigation tree. */
export interface NavigationLocation {
  section: string;
  /** The section's overview page, when it has one. */
  sectionHref?: string;
  /** The icon of the section's overview row, when it has one. */
  sectionIcon?: IconName;
  /** Groups between the section and the page, outermost first. */
  ancestors: readonly NavigationItem[];
  label: string;
  href: string;
  /** The glyph beside the page's title: its own, or its nearest group's (a feature's). */
  glyph?: GlyphName;
}

/**
 * Deepest navigation entry whose href contains the current page, with the
 * groups above it, so the sidebar can open exactly that path and the header
 * can show it.
 */
export function nearestNavigationItem(
  activeHref: string | undefined,
): NavigationLocation | undefined {
  if (activeHref === undefined) return undefined;
  let nearest: NavigationLocation | undefined;
  const visit = (
    section: NavigationSection,
    item: NavigationItem,
    ancestors: NavigationItem[],
  ): void => {
    const { href } = item;
    if (href !== undefined) {
      const matches = activeHref === href || (href !== "/docs/" && activeHref.startsWith(href));
      if (matches && (nearest === undefined || href.length > nearest.href.length)) {
        nearest = {
          section: section.label,
          sectionHref: section.href,
          sectionIcon: section.icon,
          ancestors: [...ancestors],
          label: item.label,
          href,
          glyph: item.glyph ?? [...ancestors].reverse().find((group) => group.glyph)?.glyph,
        };
      }
    }
    if (item.items === undefined) return;
    ancestors.push(item);
    for (const child of item.items) visit(section, child, ancestors);
    ancestors.pop();
  };
  for (const section of DOCS_NAVIGATION) {
    // A section's overview matches only itself: its URL is a prefix of its
    // pages' URLs, but those belong to their own entries.
    if (section.href === activeHref) {
      return {
        section: section.label,
        sectionHref: section.href,
        sectionIcon: section.icon,
        ancestors: [],
        label: section.label,
        href: section.href,
      };
    }
    for (const item of section.items) visit(section, item, []);
  }
  return nearest;
}

/** One step of a page's trail; the page itself has no link. */
export interface Crumb {
  href?: string;
  label: string;
}

/**
 * Trail for the page header and the breadcrumb structured data. Section, group
 * and package names come from the same navigation model the sidebar renders,
 * so the two never disagree about where a page sits; the page's own name ends
 * the trail.
 */
export function breadcrumbsFor(activeHref: string | undefined, title: string): readonly Crumb[] {
  const trail: Crumb[] = [{ href: "/docs/", label: "Documentation" }];
  // The overview is the destination itself.
  if (activeHref === undefined || activeHref === "/docs/") return trail;
  const nearest = nearestNavigationItem(activeHref);
  if (nearest === undefined) return [...trail, { label: title }];
  // A section's index page carries the section's name; one crumb is enough.
  if (nearest.section === title) return [...trail, { label: title }];
  trail.push({ label: nearest.section, href: nearest.sectionHref });
  for (const group of nearest.ancestors) trail.push({ href: group.href, label: group.label });
  // The entry the page itself belongs to is not a step above it.
  if (nearest.href !== activeHref) trail.push({ href: nearest.href, label: nearest.label });
  return [...trail, { label: title }];
}
