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
 * header has no room for is here, each thing with its name. The sections
 * first; in the documentation, the pages of the page's own section; then
 * the version, the source and the theme.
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
          <span class="sw-nav-dialog__title">Sheetwrite</span>
          <button aria-label="Close menu" class="sw-icon-button" type="button">
            <Icon name="close" size="md" />
          </button>
        </div>
        <div class="sw-nav-dialog__body">
          <nav aria-label="Site" class="sw-nav-dialog__sections">
            <SectionLinks activeHref={props.activeHref} section={props.section} />
          </nav>
          <Show when={props.pages === true && props.section !== undefined ? props.section : null}>
            {(section) => <NavigationSections activeHref={props.activeHref} tab={section()} />}
          </Show>
        </div>
        <div class="sw-nav-dialog__settings">
          <a href={releaseFacts.releasesHref}>
            <span>Version</span>
            <strong>{VERSION_LABEL} · releases</strong>
          </a>
          <a href={REPOSITORY_URL}>
            <span>Source</span>
            <strong>GitHub</strong>
          </a>
          <div>
            <span>Theme</span>
            <ThemeToggle />
          </div>
        </div>
      </dialog>
    </>
  );
}
