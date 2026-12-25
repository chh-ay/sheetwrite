import type { Theme } from "@sheetwrite/core";

/*
 * The apps under "Does it fit our stack?": each page shows one short file and
 * runs that same file beside it. A step names the code that does it, and those
 * lines light up while the reader points at the step or after they did it.
 */

export type StackAppId = "react";

/** Starts an app in `host`; the page calls `setTheme` when the reader changes the site's theme. */
export type MountStackApp = (
  host: HTMLElement,
  theme: Partial<Theme>,
) => { setTheme(theme: Partial<Theme>): void; unmount(): void };

export interface StackStep {
  readonly title: string;
  readonly hint: string;
  /** The app's own button that does the step, by its text, and what the step's button says. */
  readonly press?: { readonly button: string; readonly label: string };
  /** What in the app shows that the reader did it: the step is done once this text changes. */
  readonly watch?: string;
  /** Each lights a block of the code: the line that has this text, and what is indented under it. */
  readonly lights: readonly string[];
}

export interface StackApp {
  /** The file the page shows and runs. */
  readonly file: string;
  readonly task: string;
  readonly packages: string;
  readonly steps: readonly StackStep[];
}

export const STACK_APPS: Readonly<Record<StackAppId, StackApp>> = {
  react: {
    file: "Shelf.tsx",
    task: "The shelf is React, and its price is a spreadsheet. Each number on the page is a cell.",
    packages: "@sheetwrite/react @sheetwrite/core",
    steps: [
      {
        title: "Pull the shelf",
        hint: "Take its green corner. React writes two cells, and the formulas give its price.",
        press: { button: "Wide", label: "Make it wide" },
        watch: "svg text",
        lights: ["function resize"],
      },
      {
        title: "Change the price rule",
        hint: "Type 60 in B5, or a formula of your own in B8.",
        watch: "output strong",
        lights: ["function useCell"],
      },
      {
        title: "Write a formula from React",
        hint: "The button puts =IF(B3>2,20,0) in B7. In the sheet, Ctrl+Z takes it back.",
        press: { button: "Start the sale", label: "Start the sale" },
        lights: ["function startSale"],
      },
    ],
  },
};
