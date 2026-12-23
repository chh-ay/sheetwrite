import { pageMeta } from "@docs/lib/seo.js";
import { HUB_INDEX, type IndexedCapability } from "@docs/showcases/capability-index.js";
import { CAPABILITY_OWNERS } from "@docs/showcases/hub-inventory.js";
import {
  HUB_STILL_SIZE,
  hubStillKey,
  hubStillUrl,
} from "@docs/showcases/hub-stills.js";
import { createFileRoute } from "@tanstack/solid-router";
import { For } from "solid-js";
import { NoHydration } from "solid-js/web";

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

function HubRow(props: { readonly row: IndexedCapability }) {
  return (
    <li>
      <a
        class="sw-hub-row"
        data-owner={props.row.owner}
        href={props.row.href}
      >
        <span class="sw-hub-row__name">{props.row.name}</span>
        <span class="sw-hub-row__summary">{props.row.summary}</span>
        <For each={["light", "dark"] as const}>
          {(theme) => (
            <img
              alt=""
              class="sw-hub-row__picture"
              data-theme-picture={theme}
              decoding="async"
              height={HUB_STILL_SIZE.height}
              // Lazy, so the hidden theme's picture is never fetched.
              loading="lazy"
              src={hubStillUrl(hubStillKey(props.row.href), theme)}
              width={HUB_STILL_SIZE.width}
            />
          )}
        </For>
      </a>
    </li>
  );
}

function ShowcaseHub() {
  return (
    <NoHydration>
      <div class="sw-hub-page">
        <SiteTopbar pathname="/showcases/" />
        <main class="sw-hub" id="main-content">
          <h1 class="sw-hub__title">Showcases</h1>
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
        </main>
      </div>
    </NoHydration>
  );
}
