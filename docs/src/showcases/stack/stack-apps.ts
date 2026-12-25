import type { Grid, Theme } from "@sheetwrite/core";

/*
 * The apps under "Does it fit our stack?". Each page proves one sentence with
 * a running app. Its guide always holds one next thing to do; then it says
 * what happened, and which lines of the shown file did it.
 */

export type StackAppId = "react";

/** Starts an app in `host`; the page calls `setTheme` when the reader changes the site's theme. */
export type MountStackApp = (
  host: HTMLElement,
  theme: Partial<Theme>,
  onGrid: (grid: Grid) => void,
) => { setTheme(theme: Partial<Theme>): void; unmount(): void };

export interface StackStep {
  readonly title: string;
  readonly hint: string;
  /** Shows the reader the place, such as a selected cell. */
  readonly start?: (grid: Grid) => void;
  /** The reader pulls the corner of the selected cells, so it beckons. */
  readonly isPull?: boolean;
  /** Does the step for a reader who only watches. */
  readonly act?: (grid: Grid) => void;
  readonly isDone: (grid: Grid) => boolean;
  /** What happened, once the step is done. */
  readonly result: string;
  readonly why: string;
  /** The block of the file that did it, by its first line; without one the sheet did it. */
  readonly lines?: string;
  /** What the button to the next step says and does. */
  readonly next?: { readonly label: string; readonly act: (grid: Grid) => void };
}

export interface StackApp {
  /** The sentence the page proves. */
  readonly claim: string;
  /** The file the page runs and shows. */
  readonly file: string;
  readonly packages: string;
  readonly steps: readonly StackStep[];
  readonly end: string;
}
