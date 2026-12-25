import type { Theme } from "@sheetwrite/core";

/** The apps under "Does it fit our stack?": one real app for each framework. */
export type StackAppId = "react" | "vue" | "svelte" | "vanilla";

/** Starts an app in `host`; the page calls `setTheme` when the reader changes the site's theme. */
export type MountStackApp = (
  host: HTMLElement,
  theme: Partial<Theme>,
) => { setTheme(theme: Partial<Theme>): void; unmount(): void };
