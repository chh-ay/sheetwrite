import type { DocsTabId } from "@docs/lib/navigation.js";

import { Island } from "../islands/Island.js";
import { BrandMark } from "./BrandMark.js";
import { DocsSearch } from "./DocsSearch.js";
import { REPOSITORY_URL, SectionLinks, SiteMenu, VersionLink } from "./SiteMenu.js";
import { ThemeToggle } from "./ThemeToggle.js";

/** The section of the site a page outside the documentation belongs to. */
function current_section(pathname: string): DocsTabId | undefined {
  return pathname.startsWith("/showcases/") ? "showcases" : undefined;
}

/**
 * The site header outside the documentation: the brand, the same sections,
 * search, version, GitHub and theme as the documentation's bar, and the
 * same menu. It is one row at every width: as the row narrows, GitHub
 * leaves first, then the search field becomes its button, then the sections,
 * the version and the theme move into the menu, which leaves the brand,
 * search and the menu button. The theme toggle's and the menu's behaviour are
 * in lib/shell.ts. Its first stop is the skip link: every page with this
 * header has its main region at `#main-content`, as the docs shell does.
 */
export function SiteTopbar(props: { readonly pathname: string }) {
  const section = () => current_section(props.pathname);
  return (
    <header class="sw-header">
      <a class="sw-skip-link" href="#main-content">
        Skip to content
      </a>
      <a aria-label="Sheetwrite home" class="sw-header__brand" href="/">
        <BrandMark />
        <span>Sheetwrite</span>
      </a>
      <nav aria-label="Site" class="sw-header__nav sw-site-sections">
        <SectionLinks activeHref={props.pathname} section={section()} />
      </nav>
      <div class="sw-header__actions">
        <Island component={DocsSearch} hydrate="use" name="search" props={{}} />
        <VersionLink class="sw-header__link sw-site-version" section={section()} />
        <a class="sw-header__link sw-site-source" href={REPOSITORY_URL}>
          GitHub
        </a>
        <ThemeToggle />
        <SiteMenu section={section()} />
      </div>
    </header>
  );
}
