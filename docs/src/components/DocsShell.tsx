import {
  TAB_LANDING_PAGES,
  type DocumentNeighbours,
  documentNeighbours,
  nearestNavigationItem,
  type PageGroup,
  pageGroup,
  tabForHref,
} from "@docs/lib/navigation.js";
import type { OutlineItem } from "@docs/lib/outline.js";
import { editUrl, reportProblemUrl } from "@docs/lib/page-links.js";
import { For, type JSX, Show } from "solid-js";

import { DOCS_CARD_ART } from "../art/docs-art.js";
import { SECTION_HEADER_ART } from "../art/docs-pictures.js";
import type { IconName } from "../icons/icon-names.js";
import { Island } from "../islands/Island.js";
import { ApiSymbolFilter, MINIMUM_FILTERABLE_CARDS } from "./ApiSymbolFilter.js";
import { Glyph } from "./Glyph.js";
import { Icon } from "./Icon.js";
import { SiteFrame } from "./SiteFrame.js";
import { TableOfContents } from "./TableOfContents.js";

/*
 * The documentation page layout: the site's frame, the page head with the
 * pages of its group, the article with its outline, and the footer. It is
 * static markup; search and the API filter are islands, and lib/shell.ts adds
 * the theme toggle, Contents and the outline's current section.
 */

interface DocsShellProps {
  readonly activeHref?: string;
  readonly children: JSX.Element;
  readonly description: string;
  /** Declaration kind of an API symbol page, shown as a chip beside the title. */
  readonly kind?: string;
  /** The page's outline from the build. */
  readonly outline?: readonly OutlineItem[];
  /**
   * Include the outline: beside the text on wide screens, and in the formula
   * bar on all. Not-found pages omit it.
   */
  readonly reserveOutline?: boolean;
  /** An API entry point's exported symbol count, so its filter renders on the server. */
  readonly symbolCount?: number;
  /** The page's source file in the repository, for Edit on GitHub; generated pages have none. */
  readonly sourcePath?: string;
  readonly title: string;
}

/** Reading order: the neighbours of this page, when it sits in one. */
function DocumentPager(props: DocumentNeighbours) {
  return (
    <Show when={props.previous !== undefined || props.next !== undefined}>
      <nav aria-label="Documentation pages" class="sw-doc-pager">
        <Show
          // Keeps "Next" in its own column when it is the only neighbour.
          fallback={<span aria-hidden="true" />}
          when={props.previous}
        >
          {(previous) => (
            <a
              class="sw-doc-pager__link sw-doc-pager__link--previous"
              href={previous().href}
              rel="prev"
            >
              <span>Previous</span>
              <strong>{previous().label}</strong>
            </a>
          )}
        </Show>
        <Show when={props.next}>
          {(next) => (
            <a class="sw-doc-pager__link sw-doc-pager__link--next" href={next().href} rel="next">
              <span>Next</span>
              <strong>{next().label}</strong>
            </a>
          )}
        </Show>
      </nav>
    </Show>
  );
}

/** The eyebrow's label, and the icon its sidebar entry shows, when it has one. */
interface Eyebrow {
  readonly label: string;
  readonly icon?: IconName;
}

/**
 * The page's eyebrow: the group it sits in (the nearest group, else its
 * section), or the package of a generated symbol page, each with its sidebar
 * icon. None where it would repeat the title: on a tab's landing page, whose
 * title names the section, or when it reads the same as the title.
 */
function eyebrow_for(
  active_href: string | undefined,
  title: string,
  title_package: string | undefined,
): Eyebrow | undefined {
  const location = nearestNavigationItem(active_href);
  if (title_package !== undefined) {
    const pkg = location?.ancestors.find((item) => item.label === title_package);
    return { label: title_package, icon: pkg?.icon };
  }
  if (active_href !== undefined && TAB_LANDING_PAGES.has(active_href)) return undefined;
  if (location === undefined) return { label: "Documentation" };
  const group = location.ancestors.at(-1);
  // A group's own page is the group: the section names its place.
  const eyebrow =
    group === undefined || group.href === active_href
      ? { label: location.section, icon: location.sectionIcon }
      : { label: group.label, icon: group.icon };
  return eyebrow.label.toLowerCase() === title.toLowerCase() ? undefined : eyebrow;
}

/** A section page's illustration beside its title (art/docs-pictures.ts); nothing elsewhere. */
function SectionArt(props: { readonly href: string | undefined }) {
  const Art = DOCS_CARD_ART[SECTION_HEADER_ART[props.href ?? ""] ?? ""];
  return Art === undefined ? null : (
    <div class="sw-section-art">
      <Art />
    </div>
  );
}

/**
 * A title that is one code name (`IndexedDbPendingCommitStorageErrorCode`,
 * `@sheetwrite/react/styles/dashboard.css`) gets places to wrap: after each
 * `/` and `.`, and where a lower-case letter meets a capital. Without them a
 * name too long for the line broke at any letter, leaving "d.css" or "de"
 * alone on a line. A title with spaces wraps at its spaces.
 */
function WrappableTitle(props: { readonly title: string }): JSX.Element {
  if (/\s/.test(props.title)) return props.title;
  return (
    <For each={props.title.split(/(?<=[/.])|(?<=[a-z])(?=[A-Z])/)}>
      {(part, index) => (
        <>
          {index() > 0 ? <wbr /> : null}
          {part}
        </>
      )}
    </For>
  );
}

/** The pages of the page's own group as cells beside its title; Contents opens the rest. */
function Neighbours(props: { readonly group: PageGroup; readonly activeHref?: string }) {
  return (
    <nav aria-label={props.group.label} class="sw-neighbours" data-pagefind-ignore>
      <details>
        <summary>More in {props.group.label}</summary>
        <ul>
          <For each={props.group.pages}>
            {(page) => (
              <li>
                <a
                  aria-current={page.href === props.activeHref ? "page" : undefined}
                  href={page.href}
                >
                  {page.label}
                </a>
              </li>
            )}
          </For>
          <Show when={props.group.hidden > 0}>
            <li>
              <button data-open-contents type="button">
                {props.group.hidden} more
              </button>
            </li>
          </Show>
        </ul>
      </details>
    </nav>
  );
}

export function DocsShell(props: DocsShellProps) {
  // API page titles arrive as "Symbol | @sheetwrite/pkg"; the package reads
  // better as the eyebrow than as part of a display-size heading.
  const [title_main = props.title, title_package] = props.title.split(" | ", 2);
  const tab = tabForHref(props.activeHref);
  // A feature's page shows the feature's product glyph beside its title.
  const glyph = nearestNavigationItem(props.activeHref)?.glyph;
  const outline = props.outline ?? [];
  const symbol_count = props.symbolCount ?? 0;

  return (
    <div class={`sw-docs${props.kind === undefined ? "" : " sw-docs--api"}`}>
      <SiteFrame
        activeHref={props.activeHref}
        outline={props.reserveOutline === true ? outline : []}
        section={tab}
      />
      <main
        class="sw-document"
        data-pagefind-body
        // Attribute-value meta works regardless of element nesting; the h1
        // span below captures the clean symbol title.
        data-pagefind-meta={title_package ? `package:${title_package}` : undefined}
        id="main-content"
      >
        <header class="sw-document__header">
          <div class="sw-document__title">
            <Show when={eyebrow_for(props.activeHref, title_main, title_package)}>
              {(eyebrow) => (
                <p class="sw-document__eyebrow" data-pagefind-ignore>
                  {/* One mark per head: a feature's glyph by its title replaces the eyebrow's icon. */}
                  <Show when={glyph === undefined && eyebrow().icon}>
                    {(icon) => <Icon name={icon()} />}
                  </Show>
                  {eyebrow().label}
                </p>
              )}
            </Show>
            <SectionArt href={props.activeHref} />
            <h1>
              <Show when={glyph}>
                {(name) => <Glyph class="sw-document__glyph" name={name()} />}
              </Show>
              <span data-pagefind-meta="title">
                <WrappableTitle title={title_main} />
              </span>
              <Show when={props.kind}>
                {(kind) => (
                  <span class="api-status" data-kind={kind()} data-pagefind-ignore>
                    {kind()}
                  </span>
                )}
              </Show>
            </h1>
            {/* Symbol pages repeat this sentence as the body's opening summary. */}
            <Show when={title_package === undefined}>
              <p class="sw-document__lead">{props.description}</p>
            </Show>
          </div>
          <Show when={pageGroup(props.activeHref)}>
            {(group) => <Neighbours activeHref={props.activeHref} group={group()} />}
          </Show>
        </header>
        <Show when={symbol_count >= MINIMUM_FILTERABLE_CARDS}>
          <Island
            component={ApiSymbolFilter}
            hydrate="interaction"
            name="api-symbol-filter"
            props={{ symbolCount: symbol_count }}
          />
        </Show>
        <article
          class={`sw-prose${props.activeHref === "/docs/reference/compatibility-limits/" ? " sw-prose--resource-limits" : ""}`}
        >
          {props.children}
        </article>
        <Show when={props.reserveOutline === true}>
          <TableOfContents items={outline} />
        </Show>
        <footer class="sw-document__footer" data-pagefind-ignore>
          <DocumentPager {...documentNeighbours(props.activeHref)} />
          {/* The page's upkeep: after the reading, not before it. */}
          <Show when={props.activeHref}>
            {(active_href) => (
              <p class="sw-page-actions">
                <Show when={props.sourcePath}>
                  {(source_path) => (
                    <a class="sw-button" data-size="sm" href={editUrl(source_path())}>
                      <Icon name="edit" />
                      Edit on GitHub
                    </a>
                  )}
                </Show>
                <a
                  class="sw-button"
                  data-size="sm"
                  href={reportProblemUrl(props.title, active_href())}
                >
                  <Icon name="flag" />
                  Report a problem
                </a>
              </p>
            )}
          </Show>
          <div class="sw-document__colophon">
            <span>Sheetwrite is MIT licensed.</span>
            <a href="/llms.txt">llms.txt</a>
          </div>
        </footer>
      </main>
    </div>
  );
}
