/*
 * The pictures the showcase hub's preview shows for the framework
 * workbenches, which are pages of their own with no embedded form: each
 * workbench's demo as it opens, framed as the preview frames a live showcase.
 * figures/capture-hub-stills.ts writes them; the hub's rows carry the alt
 * text and hub-preview.ts loads the picture of the site's theme.
 */
import type { SiteTheme } from "@docs/lib/design-tokens.js";

import type { CapabilityOwnerId } from "./capabilities.js";

/** The preview's frame on a 1440×900 window, in CSS pixels: the size a picture is drawn for. */
export const HUB_STILL_SIZE = { width: 896, height: 676 } as const;

/** Pictures are captured at twice their CSS size, so they stay sharp on a dense screen. */
export const HUB_STILL_SCALE = 2;

/** What each framework workbench's picture shows, by its row's owner: the picture's alt text. */
export const HUB_STILLS: Readonly<Partial<Record<CapabilityOwnerId, string>>> = {
  react:
    "The React showcase as it opens: Pipeline analytics, with market and segment filters over a grid of 100,000 sales accounts.",
  vue: "The Vue showcase as it opens: a purchase order review, acting as the reviewer, over a grid of purchase orders with a formula total column.",
  svelte:
    "The Svelte showcase as it opens: a dispatch grid of field tickets, online with no edits waiting, and a colleague's cursor in the sheet.",
  vanilla:
    "The plain TypeScript showcase as it opens: an editable revenue pipeline grid of 100,000 rows, with a button that destroys the grid.",
};

/** A framework workbench's picture in one theme. */
export function hubStillUrl(owner: string, theme: SiteTheme): string {
  return `/figures/hub/${owner}-${theme}.avif`;
}
