/**
 * What the head of an API page shows. The generator (scripts/docs-api.ts)
 * writes it into the page's frontmatter; components/DocsShell.tsx draws it.
 */
export interface ApiHead {
  /** What the symbol is, as HTML: its comment's first paragraph. */
  readonly lead: string;
  /** A function's name, arguments and what it gives back, as HTML. */
  readonly syntax?: string;
  /** What the formula bar holds before the reader moves on: a name, and the symbol in TypeScript. */
  readonly bar: { readonly name: string; readonly text: string };
  /** The word for one row, on a page whose formula bar searches its rows: "operation". */
  readonly find?: string;
  /** The cells beside the title: related symbols, or the groups of a long table. */
  readonly nearby: {
    readonly label: string;
    readonly links: readonly ApiHeadLink[];
  };
}

export interface ApiHeadLink {
  readonly label: string;
  readonly href: string;
  /** How many rows a group has. */
  readonly count?: number;
}
