import apiNav from "../generated/api-nav.json" with { type: "json" };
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
 * The parts of the site a page belongs to. Each part of the documentation
 * has its own sidebar. `releases` has no place among the header's sections:
 * the header's version link leads to it.
 */
export type DocsTabId = "start" | "guides" | "api" | "compatibility" | "releases" | "showcases";

/** One of the header's sections: its name and the page it opens. */
export interface DocsTab {
  readonly id: DocsTabId;
  readonly label: string;
  readonly href: string;
}

/**
 * The header's sections, in order, the same on every page of the site: by
 * what a visitor came to do. Showcases leaves the documentation.
 */
export const DOCS_TABS: readonly DocsTab[] = [
  { id: "start", label: "Get started", href: "/docs/start/" },
  { id: "guides", label: "Guides", href: "/docs/" },
  { id: "api", label: "API", href: "/docs/api/" },
  { id: "compatibility", label: "Compatibility", href: "/docs/reference/compatibility-limits/" },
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

/** The release that added the pages marked with it below. */
const RELEASE = "0.6.0";
/** The release that added the engine families page and its upgrade guide. */
const ENGINE_FAMILIES_RELEASE = "0.8.0";
const FIRST_LOAD_RELEASE = "0.9.0";

/**
 * The newest release the docs describe, published or next: only pages it
 * added carry "New". The release links list the newest release first.
 */
export const CURRENT_RELEASE: string =
  /\/releases\/([^/]+)\/$/.exec(releaseFacts.links[1]?.href ?? "")?.[1] ??
  releaseFacts.latest.version;

export const DOCS_NAVIGATION: readonly NavigationSection[] = [
  {
    label: "Overview",
    tab: "guides",
    items: [{ label: "Introduction", href: "/docs/", icon: "book" }],
  },
  {
    label: "Getting started",
    tab: "start",
    glyph: "site:start",
    href: "/docs/start/",
    icon: "play",
    items: [
      { label: "Installation", href: "/docs/start/installation/", icon: "package" },
      { label: "First grid", href: "/docs/start/first-grid/", icon: "table" },
      {
        label: "Formulas on demand",
        href: "/docs/start/engine-families/",
        icon: "bolt",
        added: ENGINE_FAMILIES_RELEASE,
      },
      {
        label: "Faster first load",
        href: "/docs/start/first-load/",
        icon: "bolt",
        added: FIRST_LOAD_RELEASE,
      },
    ],
  },
  {
    label: "Frameworks",
    tab: "start",
    glyph: "site:frameworks",
    href: "/docs/frameworks/",
    icon: "frameworks",
    items: [
      { label: "Vanilla", href: "/docs/frameworks/vanilla/", icon: "framework-vanilla" },
      { label: "React", href: "/docs/frameworks/react/", icon: "framework-react" },
      { label: "Vue", href: "/docs/frameworks/vue/", icon: "framework-vue" },
      { label: "Svelte", href: "/docs/frameworks/svelte/", icon: "framework-svelte" },
      { label: "Grid lifecycle", href: "/docs/frameworks/lifecycle/", icon: "lifecycle" },
    ],
  },
  {
    label: "Concepts",
    tab: "guides",
    glyph: "site:concepts",
    href: "/docs/concepts/",
    icon: "lightbulb",
    items: [
      { label: "Runtime ownership", href: "/docs/concepts/runtime-ownership/", icon: "key" },
      {
        label: "Calculation engine",
        href: "/docs/concepts/calculation-engine/",
        icon: "engine",
        updated: RELEASE,
      },
      {
        label: "Documents and operations",
        href: "/docs/concepts/documents-and-operations/",
        icon: "document-ops",
      },
      { label: "Error handling", href: "/docs/concepts/error-handling/", icon: "warning" },
    ],
  },
  {
    label: "Features",
    tab: "guides",
    glyph: "site:features",
    href: "/docs/features/",
    icon: "sparkle",
    items: [
      {
        label: "Grid",
        href: "/docs/features/grid/",
        icon: "sheet",
        glyph: "table",
        items: [
          {
            label: "Options and presentation",
            href: "/docs/features/grid/options-and-presentation/",
            icon: "sliders",
          },
          {
            label: "Toolbar and ribbon",
            href: "/docs/features/grid/toolbar-and-ribbon/",
            icon: "ribbon",
            added: RELEASE,
          },
          {
            label: "Selection and keyboard",
            href: "/docs/features/grid/selection-and-keyboard/",
            icon: "keyboard",
          },
          {
            label: "Keyboard shortcuts panel",
            href: "/docs/features/grid/keyboard-shortcuts/",
            icon: "keyboard",
            glyph: "keyboardShortcuts",
            added: RELEASE,
          },
          {
            label: "Editing and clipboard",
            href: "/docs/features/grid/editing-and-clipboard/",
            icon: "copy",
            glyph: "paste",
            updated: RELEASE,
          },
          {
            label: "Pictures",
            href: "/docs/features/grid/pictures/",
            icon: "layers",
            added: RELEASE,
          },
          { label: "Custom editors", href: "/docs/features/grid/custom-editors/", icon: "edit" },
          {
            label: "Resize, merge and fill",
            href: "/docs/features/grid/resize-merge-and-fill/",
            icon: "merge",
            glyph: "mergeAndCenter",
          },
          {
            label: "Context menu",
            href: "/docs/features/grid/context-menu/",
            icon: "context-menu",
          },
          { label: "Search", href: "/docs/features/grid/search/", icon: "search", glyph: "find" },
          {
            label: "Status bar",
            href: "/docs/features/grid/status-bar/",
            icon: "status-bar",
            added: RELEASE,
          },
          {
            label: "Notices and progress",
            href: "/docs/features/grid/notices-and-progress/",
            icon: "status-bar",
            added: RELEASE,
          },
          { label: "Touch", href: "/docs/features/grid/touch/", icon: "touch" },
          { label: "Grid methods", href: "/docs/features/grid/grid-methods/", icon: "code" },
        ],
      },
      {
        label: "Formatting",
        href: "/docs/features/formatting/",
        icon: "brush",
        glyph: "formatCells",
        items: [
          {
            label: "Styles and themes",
            href: "/docs/features/formatting/styles/",
            icon: "palette",
          },
          {
            label: "Fonts and alignment",
            href: "/docs/features/formatting/fonts-and-alignment/",
            icon: "type",
            updated: RELEASE,
          },
          {
            label: "Number formats",
            href: "/docs/features/formatting/number-formats/",
            icon: "hash",
            glyph: "currency",
          },
          {
            label: "Conditional formats",
            href: "/docs/features/formatting/conditional-formats/",
            icon: "conditional",
            glyph: "conditionalFormatting",
          },
          {
            label: "Tables and table styles",
            href: "/docs/features/formatting/table-styles/",
            icon: "table",
            glyph: "formatAsTable",
            added: RELEASE,
          },
        ],
      },
      {
        label: "Data",
        href: "/docs/features/data/",
        icon: "database",
        glyph: "sortFilter",
        items: [
          { label: "Data operations", href: "/docs/features/data/data-operations/", icon: "sort" },
          {
            label: "AutoFilter",
            href: "/docs/features/data/autofilter/",
            icon: "filter",
            glyph: "filter",
          },
          { label: "Datasources", href: "/docs/features/data/datasources/", icon: "server" },
          {
            label: "Rows in your store",
            href: "/docs/features/data/host-owned-rows/",
            icon: "link",
          },
          {
            label: "Validation, protection and notes",
            href: "/docs/features/data/validation-protection-and-notes/",
            icon: "shield",
            glyph: "dataValidation",
          },
          { label: "Persistence", href: "/docs/features/data/persistence/", icon: "save" },
        ],
      },
      {
        label: "Formulas",
        href: "/docs/features/formulas/",
        icon: "formula",
        glyph: "insertFunction",
        items: [
          {
            label: "Authoring and references",
            href: "/docs/features/formulas/authoring-and-references/",
            icon: "cell-reference",
          },
          {
            label: "Operators and reference operators",
            href: "/docs/features/formulas/operators/",
            icon: "plus",
            added: RELEASE,
          },
          {
            label: "Dynamic arrays and spills",
            href: "/docs/features/formulas/dynamic-arrays-and-spills/",
            icon: "spill",
          },
          {
            label: "OFFSET and INDIRECT",
            href: "/docs/features/formulas/offset-and-indirect/",
            icon: "arrow-right",
            added: RELEASE,
          },
          {
            label: "Volatile functions",
            href: "/docs/features/formulas/volatile-functions/",
            icon: "refresh",
            added: RELEASE,
          },
          {
            label: "Iterative calculation",
            href: "/docs/features/formulas/iterative-calculation/",
            icon: "loop",
            added: RELEASE,
          },
          {
            label: "Lookup, criteria and financial rules",
            href: "/docs/features/formulas/lookup-criteria-and-financial/",
            icon: "filter",
          },
          {
            label: "Analysis formulas",
            href: "/docs/features/formulas/analysis-formulas/",
            icon: "sigma",
          },
          {
            label: "Custom functions",
            href: "/docs/features/formulas/custom-functions/",
            icon: "function",
          },
          {
            label: "Formula help",
            href: "/docs/features/formulas/formula-help/",
            icon: "info",
          },
          {
            label: "Formula assist",
            href: "/docs/features/formulas/formula-assist/",
            icon: "function",
          },
        ],
      },
      {
        label: "Analysis",
        href: "/docs/features/analysis/",
        icon: "analysis",
        glyph: "pivotTable",
        items: [
          {
            label: "Pivot tables",
            href: "/docs/features/analysis/pivot-tables/",
            icon: "pivot",
            glyph: "pivotTable",
            added: RELEASE,
          },
          {
            label: "Charts",
            href: "/docs/features/analysis/charts/",
            icon: "chart",
            glyph: "chart",
            added: RELEASE,
          },
          {
            label: "Dashboards",
            href: "/docs/features/analysis/dashboards/",
            icon: "dashboard",
            glyph: "dashboard",
          },
          {
            label: "Data model",
            href: "/docs/features/analysis/data-model/",
            icon: "layers",
            glyph: "dataModel",
          },
        ],
      },
      { label: "Collaboration", href: "/docs/features/collaboration/", icon: "users" },
      { label: "Worker rendering", href: "/docs/features/worker-rendering/", icon: "worker" },
      { label: "Accessibility", href: "/docs/features/accessibility/", icon: "accessibility" },
    ],
  },
  {
    label: "Import and export",
    tab: "guides",
    glyph: "importXlsx",
    href: "/docs/import-export/",
    icon: "import-export",
    items: [
      { label: "XLSX import", href: "/docs/import-export/xlsx-import/", icon: "upload" },
      { label: "XLSX export", href: "/docs/import-export/xlsx-export/", icon: "download" },
      { label: "CSV and TSV", href: "/docs/import-export/csv-and-tsv/", icon: "file" },
      {
        label: "Large files and streaming",
        href: "/docs/import-export/large-files-and-streaming/",
        icon: "live",
        updated: RELEASE,
      },
    ],
  },
  {
    label: "Tutorials",
    tab: "start",
    glyph: "site:tutorials",
    href: "/docs/tutorials/",
    icon: "graduation",
    items: [
      {
        label: "Excel in JavaScript",
        href: "/docs/tutorials/excel-in-javascript/",
        icon: "framework-vanilla",
        added: RELEASE,
      },
      {
        label: "Excel in React",
        href: "/docs/tutorials/excel-in-react/",
        icon: "framework-react",
        added: RELEASE,
      },
      {
        label: "Excel in Vue",
        href: "/docs/tutorials/excel-in-vue/",
        icon: "framework-vue",
        added: RELEASE,
      },
      {
        label: "Excel in Svelte",
        href: "/docs/tutorials/excel-in-svelte/",
        icon: "framework-svelte",
        added: RELEASE,
      },
      {
        label: "Excel in Node.js",
        href: "/docs/tutorials/excel-in-nodejs/",
        icon: "terminal",
        added: RELEASE,
      },
      {
        label: "Spreadsheet app with the ribbon",
        href: "/docs/tutorials/spreadsheet-app-with-ribbon/",
        icon: "laptop",
        added: RELEASE,
      },
    ],
  },
  {
    label: "Performance",
    tab: "guides",
    glyph: "site:performance",
    href: "/docs/performance/",
    icon: "gauge",
    items: [
      { label: "Render", href: "/docs/performance/render/", icon: "monitor" },
      { label: "Data engine", href: "/docs/performance/data-engine/", icon: "rows" },
      { label: "Core write path", href: "/docs/performance/core-write-path/", icon: "write" },
      {
        label: "Formula engine",
        href: "/docs/performance/formula-engine/",
        icon: "formula-engine",
      },
      { label: "XLSX codec", href: "/docs/performance/xlsx-codec/", icon: "xlsx" },
      { label: "Delivery size", href: "/docs/performance/delivery-size/", icon: "weight" },
      { label: "Memory", href: "/docs/performance/memory/", icon: "memory" },
      {
        label: "Release comparison",
        href: "/docs/performance/release-comparison/",
        icon: "versions",
      },
      {
        label: "Benchmark protocol",
        href: "/docs/performance/benchmark-protocol/",
        icon: "clock",
      },
    ],
  },
  {
    label: "Reference",
    tab: "api",
    glyph: "site:reference",
    href: "/docs/reference/",
    icon: "book",
    items: [
      { label: "API contract", href: "/docs/reference/api-contract/", icon: "book" },
      { label: "Document operations", href: "/docs/reference/document-operations/", icon: "file" },
      { label: "Events", href: "/docs/reference/events/", icon: "live" },
      { label: "Errors", href: "/docs/reference/errors/", icon: "warning" },
      {
        label: "Package entry points",
        href: "/docs/reference/package-entry-points/",
        icon: "layers",
      },
      { label: "Moved pages", href: "/docs/reference/moved-guides/", icon: "arrow-right" },
    ],
  },
  {
    // Generated from package exports; api-nav.json is emitted by docs:generate.
    label: API_PACKAGES_LABEL,
    tab: "api",
    glyph: "site:packages",
    items: [
      { label: "All entry points", href: "/docs/api/", icon: "package" },
      ...apiNav.map((entry) => ({ ...entry, icon: api_package_icon(entry.label) })),
    ],
  },
  {
    label: "Formula functions",
    tab: "api",
    glyph: "autoSum",
    items: [
      { label: "Overview", href: "/docs/reference/formula-functions/", icon: "formula" },
      ...formulaNav.map((entry) => ({ ...entry, icon: formula_family_icon(entry.href) })),
    ],
  },
  {
    // What matches Excel, what differs and how it is checked, in one place.
    label: "Compatibility with Excel",
    tab: "compatibility",
    glyph: "site:compatibility",
    items: [
      {
        label: "Compatibility limits",
        href: "/docs/reference/compatibility-limits/",
        icon: "warning",
      },
      {
        label: "Compatibility results",
        href: "/docs/reference/compatibility-results/",
        icon: "check",
      },
      {
        label: "Excel function coverage",
        href: "/docs/reference/excel-function-coverage/",
        icon: "check",
      },
      {
        label: "Kept parts and round trips",
        href: "/docs/import-export/kept-parts-and-round-trips/",
        icon: "restore",
        added: RELEASE,
      },
      {
        label: "LibreOffice compatibility",
        href: "/docs/import-export/libreoffice-compatibility/",
        icon: "compare",
        added: RELEASE,
      },
    ],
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
    items: [
      {
        label: "Upgrade to 0.9.0",
        href: "/docs/start/upgrade-to-0-9-0/",
        icon: "arrow-up",
        added: FIRST_LOAD_RELEASE,
      },
      {
        label: "Upgrade to 0.8.0",
        href: "/docs/start/upgrade-to-0-8-0/",
        icon: "arrow-up",
        added: ENGINE_FAMILIES_RELEASE,
      },
      {
        label: "Upgrade to 0.7.0",
        href: "/docs/start/upgrade-to-0-7-0/",
        icon: "arrow-up",
      },
      {
        label: "Upgrade to 0.6.0",
        href: "/docs/start/upgrade-to-0-6-0/",
        icon: "arrow-up",
        added: RELEASE,
      },
    ],
  },
];

/** The sections a tab's sidebar lists. */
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
  if (activeHref?.startsWith("/docs/api/")) return "api";
  if (activeHref?.startsWith("/docs/reference/formula-functions/")) return "api";
  if (activeHref?.startsWith(releaseFacts.releasesHref)) return "releases";
  return "guides";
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
