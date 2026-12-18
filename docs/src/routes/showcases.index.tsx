import { pageMeta } from "@docs/lib/seo.js";
import { HUB_INDEX, type IndexedCapability } from "@docs/showcases/capability-index.js";
import { CAPABILITY_OWNERS } from "@docs/showcases/hub-inventory.js";
import {
  HUB_STILL_SIZE,
  hubStillAlt,
  hubStillKey,
  hubStillUrl,
} from "@docs/showcases/hub-stills.js";
import { createFileRoute } from "@tanstack/solid-router";
import { For } from "solid-js";
import { NoHydration } from "solid-js/web";

import { Glyph } from "../components/Glyph.js";
import { Icon } from "../components/Icon.js";
import { SiteTopbar } from "../components/SiteTopbar.js";

import hubStylesheet from "../styles/showcases/hub.css?url";
import targetsStylesheet from "../styles/showcases/touch-targets.css?url";

/*
 * The showcase hub: every showcase by name, under the question it answers,
 * and on a wide screen the selected one's sheet beside the list, whole. A
 * row selects; the sheet and its button open the showcase. On a narrow
 * screen there is no room for a sheet beside the list, so a row says what
 * the showcase is and opens it. The page is static; the preview's behaviour
 * is plain DOM (showcases/hub-preview.ts).
 */

export const Route = createFileRoute("/showcases/")({
  head: () => ({
    meta: pageMeta(
      "Showcases — evaluate Sheetwrite by feature",
      "Live examples of every Sheetwrite feature: editing, formulas, pivot tables and charts, million-row scale, XLSX/CSV, offline sync and collaboration.",
      "/showcases/",
    ),
    links: [
      { rel: "stylesheet", href: targetsStylesheet },
      { rel: "stylesheet", href: hubStylesheet },
    ],
  }),
  component: ShowcaseHub,
});

const ROWS = HUB_INDEX.flatMap((group) => group.items);

// Fail closed: every showcase has a row, so a new one cannot ship unlisted.
const listed = new Set(ROWS.map((row) => row.owner));
const unlisted = CAPABILITY_OWNERS.filter((owner) => !listed.has(owner.id));
if (unlisted.length > 0) {
  throw new Error(
    `No row on the showcase hub for: ${unlisted.map((owner) => owner.id).join(", ")}`,
  );
}

/** The showcase whose sheet the page opens with: a pivot table and its chart, whole in one frame. */
const OPENING_HREF = "/showcases/analysis/";

function opening_row(): IndexedCapability {
  const row = ROWS.find((candidate) => candidate.href === OPENING_HREF);
  if (row === undefined) throw new Error(`The showcase hub has no row for ${OPENING_HREF}`);
  return row;
}

/** A framework workbench is its own page, not a showcase the preview can run. */
function runs_in_preview(row: IndexedCapability): boolean {
  return row.href.startsWith("/showcases/");
}

function HubRow(props: { readonly row: IndexedCapability }) {
  return (
    <li>
      <a
        aria-current={props.row.href === OPENING_HREF ? "true" : undefined}
        class="sw-hub-row"
        data-hub-item=""
        data-owner={props.row.owner}
        data-preview={runs_in_preview(props.row) ? "" : undefined}
        data-still={hubStillKey(props.row.href)}
        data-still-alt={hubStillAlt(props.row)}
        data-summary={props.row.summary}
        href={props.row.href}
      >
        <Glyph name={props.row.glyph} />
        <span class="sw-hub-row__name">{props.row.name}</span>
        <span class="sw-hub-row__summary">{props.row.summary}</span>
        <Icon name="arrow-right" />
      </a>
    </li>
  );
}

function ShowcaseHub() {
  const opening = opening_row();
  return (
    <NoHydration>
      <div class="sw-hub-page">
        <SiteTopbar pathname="/showcases/" />
        <main class="sw-hub" id="main-content">
          <nav aria-labelledby="sw-hub-title" class="sw-hub__list">
            <h1 class="sw-hub__title" id="sw-hub-title">
              Showcases
            </h1>
            <For each={HUB_INDEX}>
              {(group) => (
                <section class="sw-hub__group">
                  <h2>{group.question}</h2>
                  <ul>
                    <For each={group.items}>{(row) => <HubRow row={row} />}</For>
                  </ul>
                </section>
              )}
            </For>
          </nav>

          <aside
            aria-label="Preview of the selected showcase"
            class="sw-hub-preview"
            data-state="still"
          >
            <header class="sw-hub-preview__head">
              <h2 data-preview-title="">{opening.name}</h2>
              <p data-preview-summary="">{opening.summary}</p>
              <a class="sw-button" data-preview-open="" data-variant="primary" href={opening.href}>
                Open showcase
                <Icon name="arrow-right" />
              </a>
            </header>
            {/* The sheet opens its showcase too; the button is the keyboard's one stop for that. */}
            <a
              class="sw-hub-preview__frame"
              data-preview-frame=""
              href={opening.href}
              tabIndex={-1}
            >
              <For each={["light", "dark"] as const}>
                {(theme) => (
                  <img
                    alt={hubStillAlt(opening)}
                    data-preview-still={theme}
                    decoding="async"
                    height={HUB_STILL_SIZE.height}
                    // Lazy, so neither the hidden theme's picture nor a hidden preview's is fetched (hub.css).
                    loading="lazy"
                    src={hubStillUrl(hubStillKey(opening.href), theme)}
                    width={HUB_STILL_SIZE.width}
                  />
                )}
              </For>
            </a>
          </aside>
        </main>
      </div>
    </NoHydration>
  );
}
