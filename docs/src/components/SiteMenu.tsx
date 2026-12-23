import releaseFacts from "@docs/generated/release-facts.json" with { type: "json" };
import { DOCS_TABS, type DocsTabId } from "@docs/lib/navigation.js";
import { For } from "solid-js";

import { NAVIGATION_DIALOG_ID } from "../lib/shell-ids.js";
import { NavigationSections } from "./DocsNavigation.js";
import { Icon } from "./Icon.js";

export const REPOSITORY_URL = "https://github.com/chh-ay/sheetwrite";

/** The released version, as the header and the menu show it. */
export const VERSION_LABEL = `v${releaseFacts.latest.version}`;

/** Where a page sits: its section of the site and, in the documentation, its address. */
export interface SitePlace {
  /** The section the page belongs to; none on the home page. */
  readonly section?: DocsTabId;
  /** The page's address: its own links are current. */
  readonly activeHref?: string;
}

/**
 * The links of the site's parts, the same five on every page. The link of the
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
 * Contents: the button that opens the drawer, and the drawer, a modal dialog
 * (focus trap, Escape and focus restore come from the dialog). The buttons'
 * commands open and close it without script; lib/shell.ts does it in browsers
 * without commands, and brings the current page into view. It lists the pages
 * of the part the reader is in, under a row of all parts; release notes and
 * the source close the list.
 */
export function SiteMenu(props: SitePlace) {
  const listed = (): DocsTabId =>
    props.section === undefined || props.section === "showcases" ? "learn" : props.section;
  return (
    <>
      <button
        aria-controls={NAVIGATION_DIALOG_ID}
        aria-expanded="false"
        aria-haspopup="dialog"
        class="sw-contents-button"
        command="show-modal"
        commandfor={NAVIGATION_DIALOG_ID}
        type="button"
      >
        <Icon name="menu" size="md" />
        <span>Contents</span>
      </button>
      <dialog aria-label="Contents" class="sw-nav-dialog" id={NAVIGATION_DIALOG_ID}>
        <div class="sw-nav-dialog__head">
          <span>Contents</span>
          <button
            aria-label="Close contents"
            class="sw-icon-button sw-nav-dialog__close"
            command="close"
            commandfor={NAVIGATION_DIALOG_ID}
            type="button"
          >
            <Icon name="close" size="md" />
          </button>
        </div>
        {/* The parts are a row that stays put while the pages scroll. */}
        <nav aria-label="Parts" class="sw-nav-dialog__sections">
          <SectionLinks activeHref={props.activeHref} section={props.section} />
        </nav>
        <div class="sw-nav-dialog__body">
          <NavigationSections activeHref={props.activeHref} tab={listed()} />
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
