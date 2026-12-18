import { type Component, For, type JSX, Show } from "solid-js";

import { Icon } from "../../components/Icon.js";
import { SiteTopbar } from "../../components/SiteTopbar.js";
import { HUB_INDEX } from "../capability-index.js";
import { type ShowcaseCall, showcaseCalls } from "./showcase-calls.js";

/*
 * The showcase page around its island: the head with the showcase's name and
 * its task, then the code and the APIs it calls. Server only, and kept apart
 * from ShowcaseLayout.tsx, whose stage and panel pieces the islands ship.
 */

/** The code that produced the demo: an MDX snippet, highlighted at build time. */
export interface ShowcaseCode {
  readonly title: string;
  /** The default export of a `.mdx` snippet file holding one fenced code block. */
  readonly Snippet: Component;
  /** The snippet file's text (`?raw`): the aside lists the calls it makes, and long code folds. */
  readonly source: string;
  /** A picture beside the code, in place of the list of calls (an architecture diagram). */
  readonly figure?: JSX.Element;
  /**
   * What a call does in this example, by the call as written (`grid.setPivot`),
   * where its API summary says less.
   */
  readonly notes?: Readonly<Record<string, string>>;
}

/** A link from the showcase to the guide that explains it. */
export interface ShowcaseGuide {
  readonly href: string;
  readonly label: string;
}

/** What a showcase shows under its name: the task, the demo, then how it works and its code. */
interface ShowcaseBodyProps {
  /** One or two sentences: what the reader can do with the demo. */
  readonly task: JSX.Element;
  /** The page's island: the demo and its side panel, built with {@link ShowcaseStage}. */
  readonly stage: JSX.Element;
  readonly code?: ShowcaseCode;
  readonly guide?: ShowcaseGuide;
  /** How it works: {@link ShowcaseSection}s with their pictures, between the demo and the code. */
  readonly explain?: JSX.Element;
  /** Further explanation after the code, as {@link ShowcaseSection}s. */
  readonly children?: JSX.Element;
}

export interface ShowcasePageProps extends ShowcaseBodyProps {
  /**
   * The showcase's path segment, such as `spreadsheet`. The page's heading is
   * the name the showcase hub lists that address under.
   */
  readonly id: string;
}

/** One tab of a {@link ShowcaseTabsPage}: a whole showcase, opened by its own address. */
export interface ShowcaseTab extends ShowcaseBodyProps {
  /** The address fragment that opens the tab, such as `sort` for `/showcases/data-tools/#sort`. */
  readonly id: string;
  readonly label: string;
}

export interface ShowcaseTabsPageProps {
  /** The page's path segment, such as `data-tools`. */
  readonly id: string;
  /** The page's name: its heading, and the tab list's accessible name. */
  readonly label: string;
  /** The first tab is the one the page opens on. */
  readonly tabs: readonly ShowcaseTab[];
}

/**
 * A showcase's address with `?embed` shows its demo alone, as the showcase
 * hub's preview frames it (showcases/hub-preview.ts; the styles are in
 * showcase-layout.css). The mark is set before the page's first paint.
 */
const EMBED_SCRIPT = `if (new URLSearchParams(location.search).has("embed")) document.documentElement.dataset.embed = "";`;

/**
 * Sizes each demo's grid host so the demo ends at the foot of the first
 * screen (the styles are in showcase-layout.css): the window's height, less
 * where the host starts, what the demo shows under it (its steps, on a narrow
 * screen) and a margin, between the shortest grid that still reads as a
 * workbook and the tallest worth showing. Where the steps follow the app (a
 * narrow screen) the whole step shows under a grid that keeps 512 px; a
 * shorter window shows the steps' title row alone at its foot, and the grid
 * takes the rest: a chart inserted on a phone needs the cells' room for its
 * own buttons. The shortest there is 480 px: a grid under that has no room
 * for its own notices over its progress pill, so a short phone shows the
 * workbook first and its steps under the fold. It runs before the first
 * paint, and again when the window's width, the fonts or the opened tab
 * change where the host starts.
 */
const FIRST_SCREEN_SCRIPT = `(() => {
  const MARGIN = 16, TALLEST = 960, ROOMY = 512, STEPS_BESIDE = matchMedia("(min-width: 72rem)");
  let width = 0;
  const size = () => {
    for (const host of document.querySelectorAll(".sw-showcase__grid")) {
      const box = host.getBoundingClientRect();
      const demo = host.closest(".sw-showcase__demo");
      if (box.width === 0 || demo === null) continue;
      const fold = document.documentElement.clientHeight - box.top - scrollY - MARGIN;
      let room = fold - (demo.getBoundingClientRect().bottom - box.bottom);
      let shortest = 384;
      if (!STEPS_BESIDE.matches) {
        shortest = 480;
        const title = demo.querySelector(".sw-showcase__try-title");
        if (room < ROOMY && title !== null) room = fold - (title.getBoundingClientRect().bottom - box.bottom);
      }
      host.style.setProperty("--sw-showcase-grid-height", Math.floor(Math.min(TALLEST, Math.max(shortest, room))) + "px");
    }
  };
  // A phone's address bar changes the height while the page scrolls; only a new width moves the host.
  addEventListener("resize", () => {
    if (innerWidth === width) return;
    width = innerWidth;
    size();
  });
  addEventListener("hashchange", size);
  document.fonts.ready.then(size);
  width = innerWidth;
  size();
})()`;

/** The way back to the list of showcases, first on every showcase page. */
function BackToShowcases() {
  return (
    <a class="sw-showcase__back" href="/showcases/">
      <Icon name="arrow-left" size="sm" />
      Showcases
    </a>
  );
}

/** The name the showcase hub lists a page under: the page a row opens has the row's name. */
function hub_name(id: string): string {
  const href = `/showcases/${id}/`;
  const row = HUB_INDEX.flatMap((group) => group.items).find((item) => item.href === href);
  if (row === undefined) throw new Error(`No row on the showcase hub opens ${href}`);

  return row.name;
}

export function ShowcasePage(props: ShowcasePageProps) {
  return (
    <div class="sw-showcase" data-showcase={props.id}>
      <script innerHTML={EMBED_SCRIPT} />
      <SiteTopbar pathname={`/showcases/${props.id}/`} />
      <main class="sw-showcase__page" id="main-content">
        <header class="sw-showcase__head">
          <BackToShowcases />
          <h1 class="sw-showcase__title">{hub_name(props.id)}</h1>
          <p class="sw-showcase__task">{props.task}</p>
        </header>
        <ShowcaseBody {...props} />
      </main>
      <script innerHTML={FIRST_SCREEN_SCRIPT} />
    </div>
  );
}

/**
 * Selects the tab the address names, before the first paint and on every
 * later change of the fragment, and moves between tabs with the arrow keys,
 * Home and End, as the ARIA tabs pattern asks. It runs as soon as the panels
 * are parsed and needs no island: a tab is a link to its own fragment. No
 * element has the fragment as its id, so opening a tab by its address neither
 * scrolls the page nor moves the focus.
 * A stage inside a hidden panel has no box, so its island (hydrate
 * `visible`, islands/client.tsx) loads only when its tab opens. The page's
 * head preloads the code of the opened tab's `open` islands
 * (islands/page-scripts.ts) as a page preloads its own.
 */
const TABS_SCRIPT = `(() => {
  const list = document.currentScript.previousElementSibling.querySelector("[role=tablist]");
  const tabs = Array.from(list.children);
  const show = (shown) => {
    for (const tab of tabs) {
      const selected = tab === shown;
      tab.setAttribute("aria-selected", String(selected));
      tab.tabIndex = selected ? 0 : -1;
      document.getElementById(tab.getAttribute("aria-controls")).hidden = !selected;
    }
    if (list.scrollWidth > list.clientWidth) shown.scrollIntoView({ block: "nearest", inline: "nearest" });
  };
  const sync = () => {
    const named = tabs.find((tab) => tab.hash === location.hash);
    if (named !== undefined) show(named);
  };
  addEventListener("hashchange", sync);
  sync();
  // The product's scroll fade (.sheetwrite-scroll-fade, primitives.css) fades
  // an end that hides tabs, once the end is marked, as core's scroll-ends.ts
  // marks a dialog's.
  const mark = () => {
    const hidden = list.scrollWidth - list.clientWidth;
    const scrolled = Math.abs(list.scrollLeft);
    const ends = [scrolled > 1 && "start", scrolled < hidden - 1 && "end"].filter(Boolean);
    if (ends.length > 0) list.dataset.more = ends.join(" ");
    else delete list.dataset.more;
  };
  list.addEventListener("scroll", mark, { passive: true });
  new ResizeObserver(mark).observe(list);
  list.addEventListener("keydown", (event) => {
    const from = tabs.indexOf(document.activeElement);
    const to = { ArrowRight: from + 1, ArrowLeft: from - 1, Home: 0, End: tabs.length - 1 }[event.key];
    if (from === -1 || (to === undefined && event.key !== " ")) return;
    event.preventDefault();
    const next = tabs[((to ?? from) + tabs.length) % tabs.length];
    next.focus();
    next.click();
  });
})()`;

/**
 * Several showcases on one page, one per tab. The tabs are the product's
 * dialog tab strip (`.sheetwrite-dialog-tabs`, which every showcase page
 * already loads with its demo's styles), so a phone scrolls them sideways.
 * They are the page's navigation, so the strip takes the touch density (a
 * 44 px row) and the page's body text size, through the product's settings.
 * Every panel is in the page, with its own task, facts, demo and code.
 */
export function ShowcaseTabsPage(props: ShowcaseTabsPageProps) {
  // Read once: the prop is a getter, and each read would render every tab's islands again.
  const tabs = props.tabs;
  const opening = tabs[0]?.id;
  return (
    <div class="sw-showcase" data-showcase={props.id}>
      <script innerHTML={EMBED_SCRIPT} />
      <SiteTopbar pathname={`/showcases/${props.id}/`} />
      <main class="sw-showcase__page" id="main-content">
        <header class="sw-showcase__head sw-showcase__tabs">
          <BackToShowcases />
          <h1 class="sw-showcase__title">{props.label}</h1>
          <div
            aria-label={props.label}
            class="sheetwrite-scope sheetwrite-dialog-tabs sheetwrite-scroll-fade"
            data-density="touch"
            role="tablist"
          >
            <For each={tabs}>
              {(tab) => (
                <a
                  aria-controls={`${tab.id}-panel`}
                  aria-selected={tab.id === opening}
                  class="sheetwrite-dialog-tab"
                  href={`#${tab.id}`}
                  id={`${tab.id}-tab`}
                  role="tab"
                  tabIndex={tab.id === opening ? 0 : -1}
                >
                  {tab.label}
                </a>
              )}
            </For>
          </div>
        </header>
        <For each={tabs}>
          {(tab) => (
            <section
              aria-labelledby={`${tab.id}-tab`}
              class="sw-showcase__panel"
              hidden={tab.id !== opening}
              id={`${tab.id}-panel`}
              role="tabpanel"
            >
              <p class="sw-showcase__task">{tab.task}</p>
              <ShowcaseBody {...tab} codeTitleId={`${tab.id}-code-title`} />
            </section>
          )}
        </For>
      </main>
      <script innerHTML={TABS_SCRIPT} />
      <script innerHTML={FIRST_SCREEN_SCRIPT} />
    </div>
  );
}

/** What follows a showcase's head: the demo, how it works, the code and the rest. */
function ShowcaseBody(
  props: ShowcaseBodyProps & {
    /** The id of the code block's heading, which must differ between the tabs of one page. */
    readonly codeTitleId?: string;
  },
) {
  return (
    <>
      {props.stage}
      {props.explain}
      <Show when={props.code}>
        {(code) => (
          <ShowcaseCodeBlock code={code()} guide={props.guide} titleId={props.codeTitleId} />
        )}
      </Show>
      {props.children}
    </>
  );
}

/**
 * Code longer than this folds to about its first 26 lines (26rem in
 * showcase-layout.css), with a control to show it all; shorter code shows
 * whole rather than hide a few lines behind the control.
 */
const FOLDED_LINES = 34;

/** The fenced code of a snippet file, without the fences, and the hover prelude its fence names. */
function fenced_code(source: string): { readonly code: string; readonly prelude?: string } {
  const fence = source.match(/^(`{3,}|~{3,})(.*)\n([\s\S]*?)^\1\s*$/m);
  const prelude = /\bprelude="([^"]+)"/.exec(fence?.[2] ?? "")?.[1];
  return { code: fence?.[3] ?? source, prelude };
}

/**
 * The code behind a demo beside the APIs it calls, or beside its figure.
 * Styles: showcase-layout.css.
 */
export function ShowcaseCodeBlock(props: {
  readonly code: ShowcaseCode;
  readonly guide: ShowcaseGuide | undefined;
  /** The id of the block's heading; two blocks on one page need two ids. */
  readonly titleId?: string;
}) {
  const title_id = props.titleId ?? "showcase-code-title";
  const Snippet = props.code.Snippet;
  const { code, prelude } = fenced_code(props.code.source);
  const lines = code.trimEnd().split("\n").length;
  // The client build compiles route modules too; the guard keeps the API
  // manifest out of it.
  const calls = import.meta.env.SSR
    ? showcaseCalls(code, { prelude, notes: props.code.notes })
    : [];
  const has_figure = "figure" in props.code;
  return (
    <div class="sw-showcase__code-row" data-figure={has_figure ? "" : undefined}>
      <section aria-labelledby={title_id} class="sw-showcase__code">
        <header class="sw-showcase__section-header">
          <h2 class="sw-showcase__section-title" id={title_id}>
            <Icon name="code" size="md" />
            {props.code.title}
          </h2>
        </header>
        <div class="sw-showcase__code-body" data-folded={lines > FOLDED_LINES ? "" : undefined}>
          <Snippet />
          <Show when={lines > FOLDED_LINES}>
            {/* Opening it unfolds the code above (showcase-layout.css). */}
            <details class="sw-showcase__code-more">
              <summary class="sw-button">
                <span data-when="closed">Show all {lines} lines</span>
                <span data-when="open">Show the first lines</span>
              </summary>
            </details>
          </Show>
        </div>
      </section>
      <aside aria-label="What this code uses" class="sw-showcase__code-aside">
        <Show
          fallback={
            <>
              <h3 class="sw-showcase__aside-title">APIs in this example</h3>
              <ul class="sw-showcase__calls">
                <For each={calls}>{(call) => <ShowcaseCallRow call={call} />}</For>
              </ul>
              {/* Pointing at or focusing a call tints the code lines that use it. */}
              <style>{call_highlight_rules(calls)}</style>
            </>
          }
          when={has_figure}
        >
          {props.code.figure}
        </Show>
        <Show when={props.guide}>
          {(guide) => (
            <a class="sw-link-arrow" href={guide().href}>
              <Icon name="book" />
              {guide().label}
              <Icon name="arrow-right" />
            </a>
          )}
        </Show>
      </aside>
    </div>
  );
}

/** A call beside the code: its name, linked to its reference, and what it does. */
function ShowcaseCallRow(props: { readonly call: ShowcaseCall }) {
  const name = <code>{props.call.label}</code>;
  return (
    <li class="sw-showcase__call" data-symbol={props.call.symbol}>
      <Show fallback={<span class="sw-showcase__call-name">{name}</span>} when={props.call.href}>
        {(href) => (
          <a class="sw-showcase__call-name" href={href()}>
            {name}
          </a>
        )}
      </Show>
      <Show when={props.call.summary}>
        {(summary) => (
          <p class="sw-showcase__call-summary">
            <For each={summary().split("`")}>
              {(part, index) => (index() % 2 === 1 ? <code>{part}</code> : part)}
            </For>
          </p>
        )}
      </Show>
    </li>
  );
}

/**
 * A listed call's row, focused or pointed at, tints the code lines naming it:
 * one rule per state, the pointer's only on screens that hover, since a touch
 * screen keeps `:hover` on a tapped row.
 */
function call_highlight_rules(calls: readonly ShowcaseCall[]): string {
  if (calls.length === 0) return "";
  const rule = (state: string) =>
    `${calls
      .map(
        ({ symbol }) =>
          `.sw-showcase__code-row:has([data-symbol="${symbol}"]${state}) .ec-line:has([data-sw-symbol="${symbol}"])`,
      )
      .join(",\n")} { background: var(--sw-code-symbol-highlight); }`;
  return `${rule(":focus-within")}\n@media (hover: hover) {\n${rule(":hover")}\n}`;
}
