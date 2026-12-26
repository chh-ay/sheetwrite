/*
 * The pictures of the showcases' sheets that the showcase hub shows: each
 * showcase as it opens, its sheet or its app alone and whole.
 * figures/capture-hub-stills.ts writes them, in the site's two themes.
 */
import type { SiteTheme } from "@docs/lib/design-tokens.js";

import type { CapabilityOwnerId } from "./capabilities.js";
import type { IndexedCapability } from "./capability-index.js";

/** The size a picture is drawn at, in CSS pixels: the shape of the hub's frame on a laptop's window, 3:2. */
export const HUB_STILL_SIZE = { width: 960, height: 640 } as const;

/** Pictures are captured at twice their CSS size, so they stay sharp on a dense screen. */
export const HUB_STILL_SCALE = 2;

/** What an app's picture shows, by its row's owner. */
const STACK_STILLS: Readonly<Partial<Record<CapabilityOwnerId, string>>> = {
  react:
    "The React showcase as it opens: a bar for each city's revenue, over a sheet of customers.",
  vue: "The Vue showcase as it opens: a square for everybody who works in each half hour of a café's Monday, over the sheet of their shifts.",
  svelte:
    "The Svelte showcase as it opens: a coloured field for each thing a family spent money on, beside the sheet of the month.",
  vanilla:
    "The plain TypeScript showcase as it opens: an invoice's items and prices in a sheet, and beside it the letter with small drawings of the furniture.",
  "data-tools":
    "The filter showcase as it opens: a map of a town with a dot for each flat to rent, beside the sheet of the flats.",
  performance:
    "The performance showcase as it opens: two years of temperatures as one coloured picture, over a sheet with a row for each minute.",
  "host-rows":
    "The showcase of your own rows as it opens: a bakery's cakes in three steps, over the sheet of their orders.",
};

/** A row's picture's name: its address without the slashes, so a tab of a page has its own. */
export function hubStillKey(href: string): string {
  return href.replaceAll(/^\/(showcases\/)?|\/$/g, "").replaceAll(/\/?#/g, "-");
}

/** The alt text of a row's picture. */
export function hubStillAlt(row: IndexedCapability): string {
  return STACK_STILLS[row.owner] ?? `The ${row.name} showcase's sheet as it opens.`;
}

/** A row's picture in one theme. */
export function hubStillUrl(key: string, theme: SiteTheme): string {
  return `/figures/hub/${key}-${theme}.avif`;
}
