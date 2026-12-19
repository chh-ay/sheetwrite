import type { Crumb } from "./navigation.js";

/**
 * Production origin; canonical URLs, the sitemap, social cards, structured
 * data, the llms files and IndexNow all use it. Vercel redirects the bare
 * domain and the vercel.app address here, so this is the one indexed host.
 */
export const SITE_URL = "https://www.sheetwrite.dev";

const BRAND_SUFFIX = " — Sheetwrite";
/** Search results cut titles at about 60 characters, so longer ones drop the brand. */
export const SEARCH_TITLE_LIMIT = 60;

/**
 * A page's `<title>`: its name and the brand, or the name alone when both do
 * not fit in a search result. `og:site_name` still carries the brand.
 */
export function pageTitle(name: string): string {
  const branded = `${name}${BRAND_SUFFIX}`;
  return branded.length <= SEARCH_TITLE_LIMIT ? branded : name;
}

/**
 * Sections whose pages show the card of the group above them: an API symbol
 * page its entry point's card (`/docs/api/core/from-csv/` → `/docs/api/core/`),
 * a function page its family's card. Nobody shares one of those pages on its
 * own, and a card for each of them would outgrow the deploy's upload limit.
 */
const SHARED_CARD_SECTIONS = ["/docs/api/", "/docs/reference/formula-functions/"] as const;

/** The page whose social card `href` shows: itself, or the group above it in a shared-card section. */
export function cardHref(href: string): string {
  for (const section of SHARED_CARD_SECTIONS) {
    if (!href.startsWith(section)) continue;
    const [group, page] = href.slice(section.length).split("/").filter(Boolean);
    if (group !== undefined && page !== undefined) return `${section}${group}/`;
  }
  return href;
}

/**
 * The address of a docs page's Markdown copy, beside its HTML: the page's
 * address with `.md` in place of its trailing slash (`installation/` becomes
 * `installation.md`).
 */
export function markdownTwinPath(href: string): string {
  return `${href.replace(/\/$/, "")}.md`;
}

/** Where the build writes a page's social card: `/docs/start/first-grid/` → `/og/docs/start/first-grid.png`. */
export function ogImagePath(href: string): string {
  return `/og${cardHref(href).replace(/\/$/, "")}.png`;
}

/**
 * The social-card image of a page; the root's og:image size tags hold for
 * every card. `alt` describes the card, which is the group's card on a page
 * that shares one.
 */
export function pageImageMeta(href: string, alt: string) {
  const image = `${SITE_URL}${ogImagePath(href)}`;
  return [
    { property: "og:image", content: image },
    { property: "og:image:alt", content: alt },
    { name: "twitter:image", content: image },
    { name: "twitter:image:alt", content: alt },
  ];
}

/**
 * Page title/description mirrored into the OG/Twitter card tags. Route-level
 * meta overrides the root defaults key-by-key, so every page shares one
 * social-card contract without repeating the tag list. A page with its own
 * card passes its address as `card`; others keep the root's site card.
 */
export function pageMeta(title: string, description: string, card?: string) {
  return [
    { title },
    { name: "description", content: description },
    { property: "og:title", content: title },
    { property: "og:description", content: description },
    { name: "twitter:title", content: title },
    { name: "twitter:description", content: description },
    ...(card === undefined ? [] : pageImageMeta(card, title)),
  ];
}

/**
 * Structured data for one documentation page: the article itself, and the
 * breadcrumb trail the page header shows, so search results can show where
 * the page sits. The JSON is escaped for an inline script element.
 */
export function documentStructuredData(page: {
  title: string;
  description: string;
  href: string;
  trail: readonly Crumb[];
}): string {
  const url = new URL(page.href, SITE_URL).href;
  // Search engines need a URL on every breadcrumb except the last, so a section
  // without its own page stays in the visible trail but not in the list.
  const linked_trail = page.trail.flatMap((crumb, index) => {
    if (index === page.trail.length - 1) return [{ name: crumb.label, item: url }];

    return crumb.href === undefined
      ? []
      : [{ name: crumb.label, item: new URL(crumb.href, SITE_URL).href }];
  });
  const graph = [
    {
      "@type": "TechArticle",
      "@id": `${url}#article`,
      headline: page.title,
      description: page.description,
      url,
      inLanguage: "en",
      isPartOf: { "@id": `${SITE_URL}/#website` },
      about: { "@id": `${SITE_URL}/#source` },
    },
    {
      "@type": "BreadcrumbList",
      itemListElement: linked_trail.map((crumb, index) => ({
        "@type": "ListItem",
        position: index + 1,
        ...crumb,
      })),
    },
  ];

  // "</" would end the script element early if a title ever held it.
  return JSON.stringify({ "@context": "https://schema.org", "@graph": graph }).replaceAll(
    "</",
    "<\\/",
  );
}

/** The site's name as search engines should show it, and the spellings they should match to it. */
export const SITE_NAME = "Sheetwrite";

/** The landing page's title, and the default of every page; search results cut titles at about 60 characters. */
export const SITE_TITLE = "Sheetwrite — Excel-compatible spreadsheet for web apps";

/**
 * The landing page's description, and the default of every page. The count
 * comes from the compatibility summary, so it stays true as checks are added.
 */
export function siteDescription(excelRecordedChecks: number): string {
  return `An Excel-compatible spreadsheet for web apps: formulas checked against ${excelRecordedChecks.toLocaleString("en")} results recorded in Excel, XLSX round trips, pivot tables, charts and a fast canvas grid.`;
}
const SITE_ALTERNATE_NAMES = ["SheetWrite", "sheetwrite.dev"];
const HOME_URL = `${SITE_URL}/`;
const ORGANIZATION_ID = `${SITE_URL}/#organization`;
const REPOSITORY_URL = "https://github.com/chh-ay/sheetwrite";

/**
 * Structured data every page carries: the project as an Organization, the
 * WebSite it publishes (Google's site-name source, with the spellings people
 * search for), and the source code. Naming the project as an entity, with
 * its GitHub and npm profiles, lets search engines treat "Sheetwrite" as a
 * name rather than a misspelling of "sheet write".
 */
export function siteStructuredData(site: { description: string; version: string }): string {
  const publisher = { "@id": ORGANIZATION_ID };
  return JSON.stringify({
    "@context": "https://schema.org",
    "@graph": [
      {
        "@type": "Organization",
        "@id": ORGANIZATION_ID,
        name: SITE_NAME,
        url: HOME_URL,
        logo: `${SITE_URL}/favicon.svg`,
        sameAs: [REPOSITORY_URL, "https://www.npmjs.com/org/sheetwrite"],
      },
      {
        "@type": "WebSite",
        "@id": `${SITE_URL}/#website`,
        name: SITE_NAME,
        alternateName: SITE_ALTERNATE_NAMES,
        url: HOME_URL,
        description: site.description,
        inLanguage: "en",
        publisher,
      },
      {
        "@type": "SoftwareSourceCode",
        "@id": `${SITE_URL}/#source`,
        name: SITE_NAME,
        description: site.description,
        url: HOME_URL,
        codeRepository: REPOSITORY_URL,
        license: "https://opensource.org/license/mit",
        programmingLanguage: ["TypeScript", "Rust"],
        runtimePlatform: ["Web", "WebAssembly"],
        version: site.version,
        author: publisher,
        publisher,
      },
    ],
  });
}

/**
 * The landing page's product entry: Sheetwrite as a free developer
 * application, tied to the site-wide source-code entry by its `@id`.
 */
export function landingStructuredData(site: { description: string; version: string }): string {
  return JSON.stringify({
    "@context": "https://schema.org",
    "@type": "SoftwareApplication",
    "@id": `${SITE_URL}/#application`,
    name: SITE_NAME,
    description: site.description,
    url: HOME_URL,
    applicationCategory: "DeveloperApplication",
    applicationSubCategory: "Spreadsheet",
    operatingSystem: "Any",
    softwareVersion: site.version,
    license: "https://opensource.org/license/mit",
    downloadUrl: "https://www.npmjs.com/package/@sheetwrite/core",
    offers: { "@type": "Offer", price: "0", priceCurrency: "USD" },
    isBasedOn: { "@id": `${SITE_URL}/#source` },
    publisher: { "@id": ORGANIZATION_ID },
  });
}
