import releaseFacts from "@docs/generated/release-facts.json" with { type: "json" };
import { DOCS_TABS, type DocsTabId } from "@docs/lib/navigation.js";
import { For, Show } from "solid-js";

import { NAVIGATION_DIALOG_ID } from "../lib/shell-ids.js";
import { NavigationSections } from "./DocsNavigation.js";
import { Icon } from "./Icon.js";
import { ThemeToggle } from "./ThemeToggle.js";

export const REPOSITORY_URL = "https://github.com/chh-ay/sheetwrite";

/** The released version, as the header and the menu show it. */
export const VERSION_LABEL = `v${releaseFacts.latest.version}`;

/** Where a page sits: its section of the site and, in the documentation, its address. */
export interface SitePlace {
  /** The section the page belongs to; none on the home page. */
  readonly section?: DocsTabId;
  /** The page's address, when it is one of the documentation's pages. */
  readonly activeHref?: string;
}

/**
 * The header's section links, the same five on every page. The link of the
 * page's own section is current: `page` on the section's first page, `true`
 * deeper in.
 */
export function SectionLinks(props: SitePlace) {
  return (
    <For each={DOCS_TABS}>
      {(tab) => (
        <a
          aria-current={
            tab.id !== props.section ? undefined : props.activeHref === tab.href ? "page" : "true"
          }
          href={tab.href}
        >
          {tab.label}
        </a>
      )}
    </For>
  );
}

/** The version, as a link to the releases; current on the releases' own pages. */
export function VersionLink(props: SitePlace & { readonly class: string }) {
  return (
    <a
      aria-current={props.section === "releases" ? "true" : undefined}
      aria-label={`Version ${releaseFacts.latest.version}: releases`}
      class={props.class}
      href={releaseFacts.releasesHref}
    >
      {VERSION_LABEL}
    </a>
  );
}

/**
 * The site's menu: the button that opens the drawer, and the drawer, a modal
 * dialog (focus trap, Escape and focus restore come from the dialog;
 * lib/shell.ts opens and closes it). The header never wraps: what a narrow
 * header has no room for is here. The drawer's head is the page header's
 * row again: its brand, the theme where search was, and the close button
 * where the menu button was (lib/shell.ts copies the brand and places them).
 * In the documentation the section's pages lead, under a row of the site's
 * sections to switch to; elsewhere the sections are the list. Release notes
 * and the source close the list.
 */
export function SiteMenu(props: SitePlace & { readonly pages?: boolean }) {
  return (
    <>
      <button
        aria-controls={NAVIGATION_DIALOG_ID}
        aria-expanded="false"
        aria-haspopup="dialog"
        class="sw-icon-button sw-nav-toggle"
        type="button"
      >
        <Icon name="menu" size="md" />
        <span class="sw-visually-hidden">Menu</span>
      </button>
      <dialog aria-label="Menu" class="sw-nav-dialog" id={NAVIGATION_DIALOG_ID}>
        <div class="sw-nav-dialog__head">
          <ThemeToggle />
          <button aria-label="Close menu" class="sw-icon-button sw-nav-dialog__close" type="button">
            <Icon name="close" size="md" />
          </button>
        </div>
        {/* Over the section's pages the sections are a row that stays put while
            the pages scroll, so switching never needs a scroll back up. */}
        <Show when={props.pages === true}>
          <nav aria-label="Site" class="sw-nav-dialog__sections sw-nav-dialog__sections--row">
            <SectionLinks activeHref={props.activeHref} section={props.section} />
          </nav>
        </Show>
        <div class="sw-nav-dialog__body">
          <Show when={props.pages !== true}>
            <nav aria-label="Site" class="sw-nav-dialog__sections">
              <SectionLinks activeHref={props.activeHref} section={props.section} />
            </nav>
          </Show>
          <Show when={props.pages === true && props.section !== undefined ? props.section : null}>
            {(section) => <NavigationSections activeHref={props.activeHref} tab={section()} />}
          </Show>
          <div class="sw-nav-dialog__more">
            <a href={releaseFacts.releasesHref}>
              Release notes
              <span>{VERSION_LABEL}</span>
            </a>
            <a href={REPOSITORY_URL}>
              Source code on GitHub
              <Icon name="external" />
            </a>
          </div>
        </div>
      </dialog>
    </>
  );
}
