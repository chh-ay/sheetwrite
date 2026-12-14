import type { DocsTabId } from "@docs/lib/navigation.js";

import { Island } from "../islands/Island.js";
import { BrandMark } from "./BrandMark.js";
import { DocsSearch } from "./DocsSearch.js";
import { REPOSITORY_URL, SectionLinks, SiteMenu, VersionLink } from "./SiteMenu.js";
import { ThemeToggle } from "./ThemeToggle.js";

/**
 * The documentation's top bar: the site's sections on the left; search, the
 * version, GitHub and the theme on the right, as static markup (lib/shell.ts
 * gives the theme toggle and the menu their behaviour; search is an island).
 * It is one row at every width. As the row narrows, GitHub leaves first;
 * where the sidebar no longer fits, the bar is the brand, search and the
 * menu button, and the menu holds the rest.
 */
export function DocsTopbar(props: { readonly activeTab: DocsTabId; readonly activeHref?: string }) {
  return (
    <header class="sw-docs-bar">
      <a aria-label="Sheetwrite home" class="sw-docs-bar__brand" href="/">
        <BrandMark />
        <span>Sheetwrite</span>
      </a>
      <nav aria-label="Site" class="sw-docs-tabs sw-site-sections">
        <SectionLinks activeHref={props.activeHref} section={props.activeTab} />
      </nav>
      <div class="sw-docs-bar__actions">
        <Island component={DocsSearch} hydrate="use" name="search" props={{}} />
        <VersionLink class="sw-docs-bar__link sw-site-version" section={props.activeTab} />
        <a class="sw-docs-bar__link sw-site-source" href={REPOSITORY_URL}>
          GitHub
        </a>
        <ThemeToggle />
        <SiteMenu activeHref={props.activeHref} pages section={props.activeTab} />
      </div>
    </header>
  );
}
