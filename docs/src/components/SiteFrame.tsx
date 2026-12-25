import type { ApiHead } from "@docs/lib/api-head.js";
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
  /** An API symbol page: the bar holds the symbol, or searches its rows. */
  readonly api?: ApiHead;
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
        <Show
          fallback={
            <Show
              fallback={
                <Show when={props.api !== undefined || outline().length >= MIN_OUTLINE_ENTRIES}>
                  <FormulaBar api={props.api} outline={outline()} />
                </Show>
              }
              when={props.section === "home"}
            >
              <CellBar />
            </Show>
          }
          when={props.api?.find}
        >
          {(row_word) => <RowSearch api={props.api} rowWord={row_word()} />}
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
 * read, as a sheet's bar shows the selected cell. It opens the outline. On an
 * API page it holds the symbol until the reader moves on, or selects a row.
 */
function FormulaBar(props: { readonly outline: readonly OutlineItem[]; readonly api?: ApiHead }) {
  const line = () => (
    <>
      <span
        class="sw-formula-bar__name"
        data-bar-name={props.api?.bar.name ?? ""}
        data-fits={props.api === undefined ? undefined : ""}
      >
        {props.api?.bar.name ?? 1}
      </span>
      <span aria-hidden="true" class="sw-formula-bar__fx">
        {props.api === undefined ? "fx" : "ts"}
      </span>
      <Show when={props.api === undefined}>
        <span class="sw-visually-hidden">On this page: </span>
      </Show>
      <span class="sw-formula-bar__text" data-bar-text={props.api?.bar.text ?? ""}>
        {props.api?.bar.text ?? props.outline[0]?.label}
      </span>
    </>
  );
  return (
    <Show
      fallback={
        <div class="sw-formula-bar" data-pagefind-ignore>
          <div class="sw-formula-bar__line">{line()}</div>
        </div>
      }
      when={props.outline.length >= MIN_OUTLINE_ENTRIES}
    >
      <details class="sw-formula-bar" data-pagefind-ignore>
        <summary class="sw-formula-bar__line">{line()}</summary>
        <nav aria-label="On this page" class="sw-formula-bar__outline">
          <OutlineLinks items={props.outline} />
        </nav>
      </details>
    </Show>
  );
}

/** The home page's formula bar: the cell that the reader chose in any of its sheets (home/home.ts). */
function CellBar() {
  return (
    <div class="sw-formula-bar" data-pagefind-ignore>
      <label class="sw-formula-bar__line">
        <span class="sw-formula-bar__name" data-cell-name>
          B9
        </span>
        <span aria-hidden="true" class="sw-formula-bar__fx">
          fx
        </span>
        <span class="sw-visually-hidden">Content of the chosen cell</span>
        <input
          autocomplete="off"
          class="sw-formula-bar__text"
          data-cell-input
          spellcheck={false}
          type="text"
          value="140"
        />
      </label>
    </div>
  );
}

/** The formula bar over a long table: it finds a row, and the name box counts them (lib/type-table.ts). */
function RowSearch(props: { readonly rowWord: string; readonly api?: ApiHead }) {
  const count = () =>
    (props.api?.nearby.links ?? []).reduce((sum, link) => sum + (link.count ?? 0), 0);
  return (
    <search class="sw-formula-bar" data-pagefind-ignore>
      <label class="sw-formula-bar__line">
        <span aria-live="polite" class="sw-formula-bar__name" data-row-count>
          {count()}
        </span>
        <span aria-hidden="true" class="sw-formula-bar__fx">
          fx
        </span>
        <span class="sw-visually-hidden">Find an {props.rowWord}</span>
        <input
          autocomplete="off"
          class="sw-formula-bar__text"
          data-find-row
          placeholder={`Find an ${props.rowWord}, for example chart`}
          spellcheck={false}
          type="search"
        />
      </label>
    </search>
  );
}
