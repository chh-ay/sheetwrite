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
    file: "Deals.tsx",
    task: "One file, and the app it makes. State filters the grid, and edits in the grid come back as state.",
    packages: "@sheetwrite/react @sheetwrite/core",
    steps: [
      {
        title: "Filter with state",
        hint: "The region is a useState. The grid follows it.",
        press: { button: "Tokyo", label: "Show Tokyo" },
        lights: ["function showRegion"],
      },
      {
        title: "Select a row",
        hint: "Click another deal. The card under the sheet is a part of your React app.",
        watch: "footer h2",
        lights: ["function pickRow", "{deal && ("],
      },
      {
        title: "Write from a button",
        hint: "It sets one cell. In the sheet, Ctrl+Z takes it back.",
        press: { button: "Won", label: "Mark the deal as won" },
        lights: ["function setStage"],
      },
      {
        title: "Edit in the sheet",
        hint: "Type a new amount. React adds up the total above the sheet.",
        watch: "output strong",
        lights: ["function takeEdits", "const total"],
      },
    ],
  },
};
