/*
 * The pictures of the showcases' sheets that the showcase hub shows: each
 * showcase as it opens, its sheet alone and whole, as the hub frames it
 * live. figures/capture-hub-stills.ts writes them, in the site's two themes;
 * hub-preview.ts loads the picture of the site's theme. A framework
 * workbench is a page of its own with no sheet-alone form, so its picture is
 * its demo as it opens.
 */
import type { SiteTheme } from "@docs/lib/design-tokens.js";

import type { CapabilityOwnerId } from "./capabilities.js";
import type { IndexedCapability } from "./capability-index.js";

/** The size a picture is drawn at, in CSS pixels: the shape of the hub's frame on a laptop's window, 3:2. */
export const HUB_STILL_SIZE = { width: 960, height: 640 } as const;

/** Pictures are captured at twice their CSS size, so they stay sharp on a dense screen. */
export const HUB_STILL_SCALE = 2;

/** What each framework workbench's picture shows, by its row's owner. */
const WORKBENCH_STILLS: Readonly<Partial<Record<CapabilityOwnerId, string>>> = {
  react:
    "The React showcase as it opens: Pipeline analytics, with market and segment filters over a grid of 100,000 sales accounts.",
  vue: "The Vue showcase as it opens: a purchase order review, acting as the reviewer, over a grid of purchase orders with a formula total column.",
  svelte:
    "The Svelte showcase as it opens: a dispatch grid of field tickets, online with no edits waiting, and a colleague's cursor in the sheet.",
  vanilla:
    "The plain TypeScript showcase as it opens: an editable revenue pipeline grid of 100,000 rows, with a button that destroys the grid.",
};

/** A row's picture's name: its address without the slashes, so a tab of a page has its own. */
export function hubStillKey(href: string): string {
  return href.replaceAll(/^\/(showcases\/)?|\/$/g, "").replaceAll(/\/?#/g, "-");
}

/** The alt text of a row's picture. */
export function hubStillAlt(row: IndexedCapability): string {
  return row.href.startsWith("/showcases/")
    ? `The ${row.name} showcase's sheet as it opens.`
    : (WORKBENCH_STILLS[row.owner] ?? `The ${row.name} showcase as it opens.`);
}

/** A row's picture in one theme. */
export function hubStillUrl(key: string, theme: SiteTheme): string {
  return `/figures/hub/${key}-${theme}.avif`;
}
