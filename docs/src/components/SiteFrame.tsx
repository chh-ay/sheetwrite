import type { DocsTabId } from "@docs/lib/navigation.js";
import { MIN_OUTLINE_ENTRIES, type OutlineItem } from "@docs/lib/outline.js";
import { Show } from "solid-js";

import { Island } from "../islands/Island.js";
import { BrandMark } from "./BrandMark.js";
import { DocsSearch } from "./DocsSearch.js";
import { SectionLinks, SiteMenu, VersionLink } from "./SiteMenu.js";
import { OutlineLinks } from "./TableOfContents.js";
import { ThemeToggle } from "./ThemeToggle.js";

interface SiteFrameProps {
  /** The part of the site the page belongs to; none on the 404 page. */
  readonly section?: DocsTabId | "home";
  /** The page's address: its own links in the tabs and in Contents are current. */
  readonly activeHref?: string;
  /** The page's outline: with it the formula bar says where the reader is, and opens the outline. */
  readonly outline?: readonly OutlineItem[];
}

/**
 * The frame around every page, as a spreadsheet has it: the title bar, the
 * formula bar and, at the lower edge, the sheet tabs. It is static markup;
 * lib/shell.ts gives Contents, the theme and the formula bar their behaviour,
 * and search is an island. Its first stop is the skip link: every page has
 * its main region at `#main-content`.
 */
export function SiteFrame(props: SiteFrameProps) {
  const outline = () => props.outline ?? [];
  const section = () => (props.section === "home" ? undefined : props.section);
  return (
    <>
      <a class="sw-skip-link" href="#main-content">
        Skip to content
      </a>
      <header class="sw-site-frame">
        <div class="sw-title-bar">
          <a aria-label="Sheetwrite home" class="sw-title-bar__brand" href="/">
            <BrandMark />
            <span>Sheetwrite</span>
          </a>
          <SiteMenu activeHref={props.activeHref} section={section()} />
          <div class="sw-title-bar__actions">
            <Island component={DocsSearch} hydrate="use" name="search" props={{}} />
            <VersionLink class="sw-title-bar__version" section={section()} />
            <ThemeToggle />
          </div>
        </div>
        <Show when={outline().length >= MIN_OUTLINE_ENTRIES}>
          <FormulaBar outline={outline()} />
        </Show>
      </header>
      <nav aria-label="Site" class="sw-sheet-tabs">
        <a aria-current={props.section === "home" ? "page" : undefined} href="/">
          Home
        </a>
        <SectionLinks activeHref={props.activeHref} section={section()} />
      </nav>
    </>
  );
}

/**
 * The formula bar of a page: the number and the name of the section being
 * read, as a sheet's bar shows the selected cell. It opens the outline.
 * While a sheet on the page has the focus, it shows that sheet's cell.
 */
function FormulaBar(props: { readonly outline: readonly OutlineItem[] }) {
  return (
    <details class="sw-formula-bar" data-pagefind-ignore>
      <summary>
        <span class="sw-formula-bar__name" data-bar-name>
          1
        </span>
        <span aria-hidden="true" class="sw-formula-bar__fx">
          fx
        </span>
        <span class="sw-visually-hidden">On this page: </span>
        <span class="sw-formula-bar__text" data-bar-text>
          {props.outline[0]?.label}
        </span>
      </summary>
      <nav aria-label="On this page" class="sw-formula-bar__outline">
        <OutlineLinks items={props.outline} />
      </nav>
    </details>
  );
}
