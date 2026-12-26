import type { Theme } from "@sheetwrite/core";

/** The showcases that are one small app over one sheet: one for each framework, and those of a feature. */
export type StackAppId =
  | "react"
  | "vue"
  | "svelte"
  | "vanilla"
  | "weather"
  | "bakery"
  | "flats"
  | "league"
  | "flowers"
  | "signups"
  | "ice"
  | "lisbon"
  | "shopping";

/** Starts an app in `host`; the page calls `setTheme` when the reader changes the site's theme. */
export type MountStackApp = (
  host: HTMLElement,
  theme: Partial<Theme>,
) => { setTheme(theme: Partial<Theme>): void; unmount(): void };
