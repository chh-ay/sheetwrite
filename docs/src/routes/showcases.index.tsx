import { pageMeta } from "@docs/lib/seo.js";
import { HUB_INDEX, type IndexedCapability } from "@docs/showcases/capability-index.js";
import { CAPABILITY_OWNERS } from "@docs/showcases/hub-inventory.js";
import { HUB_STILL_SIZE, HUB_STILLS } from "@docs/showcases/hub-stills.js";
import { createFileRoute } from "@tanstack/solid-router";
import { For } from "solid-js";
import { NoHydration } from "solid-js/web";

import { Glyph } from "../components/Glyph.js";
import { Icon } from "../components/Icon.js";
import { SiteTopbar } from "../components/SiteTopbar.js";

import hubStylesheet from "../styles/showcases/hub.css?url";
import targetsStylesheet from "../styles/showcases/touch-targets.css?url";

/*
 * The showcase hub, on the same sheet as the landing: every live example as a
 * row under the question it answers and, on a wide screen, the selected
 * example running beside the list. The page is static; the preview's
 * behaviour is plain DOM (showcases/hub-preview.ts).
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

const COLUMN_LETTERS = ["A", "B", "C", "D", "E", "F", "G", "H", "I", "J"] as const;

const ROWS = HUB_INDEX.flatMap((group) => group.items);

// Fail closed: every showcase has a row, so a new one cannot ship unlisted.
const listed = new Set(ROWS.map((row) => row.owner));
const unlisted = CAPABILITY_OWNERS.filter((owner) => !listed.has(owner.id));
if (unlisted.length > 0) {
  throw new Error(
    `No row on the showcase hub for: ${unlisted.map((owner) => owner.id).join(", ")}`,
  );
}

/** The showcase whose preview the page opens with. */
const OPENING_HREF = "/showcases/analysis/";

/** The opening row: the hub's first paint names it in the preview. */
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
        class="sw-cell sw-hub-row"
        data-owner={props.row.owner}
        data-preview={runs_in_preview(props.row) ? "" : undefined}
        data-proof={props.row.proof}
        // A row the preview cannot run shows a picture instead: this is its alt text.
        data-still-alt={runs_in_preview(props.row) ? undefined : HUB_STILLS[props.row.owner]}
        href={props.row.href}
      >
        <strong>
          <Glyph name={props.row.glyph} />
          <span>{props.row.name}</span>
        </strong>
        <span class="sw-hub-row__summary">{props.row.summary}</span>
        <span class="sw-hub-row__proof">
          {props.row.proof}
          <Icon name="arrow-right" />
        </span>
      </a>
    </li>
  );
}

function ShowcaseHub() {
  const opening = opening_row();
  return (
    <NoHydration>
      <div class="sw-sheet-page sw-hub-page">
        <SiteTopbar pathname="/showcases/" />
        <div aria-hidden="true" class="sw-sheet-ruler">
          <div>
            <For each={COLUMN_LETTERS}>{(letter) => <span>{letter}</span>}</For>
          </div>
        </div>
        <main class="sw-sheet sw-hub" id="main-content">
          <div aria-hidden="true" class="sw-sheet-gap" />
          <header class="sw-cell sw-hub__head">
            <p class="sw-sheet-kicker">Showcases</p>
            <h1>Every claim, running live.</h1>
            <p class="sw-hub__lede">
              Each showcase is a real workbook on the real engine. Start from the question you came
              with.
            </p>
          </header>

          <div class="sw-hub__body">
            <div class="sw-hub__index">
              <For each={HUB_INDEX}>
                {(group) => (
                  <section class="sw-hub__group">
                    <h2 class="sw-cell">{group.question}</h2>
                    <ul>
                      <For each={group.items}>{(row) => <HubRow row={row} />}</For>
                    </ul>
                  </section>
                )}
              </For>
            </div>

            <aside
              aria-label="Preview of the selected showcase"
              class="sw-cell sw-hub-preview"
              data-state="still"
            >
              <div class="sw-hub-preview__bar">
                <strong data-preview-title="">{opening.name}</strong>
                <a
                  class="sw-button"
                  data-preview-open=""
                  data-variant="primary"
                  href={opening.href}
                >
                  Open the showcase
                </a>
              </div>
              <div class="sw-hub-preview__frame">
                <p data-preview-note="">{opening.proof}</p>
                <img
                  alt=""
                  data-preview-still=""
                  decoding="async"
                  height={HUB_STILL_SIZE.height}
                  hidden
                  width={HUB_STILL_SIZE.width}
                />
              </div>
              <p class="sw-hub-preview__status">
                <span aria-hidden="true" class="sw-hub-preview__dot" />
                <span data-preview-status="">The live workbook loads after the page.</span>
              </p>
            </aside>
          </div>
        </main>
      </div>
    </NoHydration>
  );
}
