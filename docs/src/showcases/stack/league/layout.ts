import type { RibbonConfig, Theme } from "@sheetwrite/core";

/** A column of the league table that comes from the Teams sheet. */
interface Stat {
  readonly title: string;
  /** Its column on the Teams sheet, from 1. */
  readonly from: number;
  readonly width: number;
}

const stat = (title: string, from: number, width: number): Stat => ({ title, from, width });
const played = stat("Played", 2, 62);
const won = stat("Won", 3, 54);
const drawn = stat("Drawn", 4, 60);
const lost = stat("Lost", 5, 50);
const goalsFor = stat("For", 6, 50);
const against = stat("Against", 7, 68);
const difference = stat("Diff", 8, 52);
const points = stat("Points", 9, 64);

/** The place of everything on the League sheet, for one width of the window. Rows and columns count from 0. */
export interface Layout {
  readonly size: "wide" | "medium" | "narrow" | "phone";
  readonly titleSize: number;
  readonly chartTextSize: number;
  /** The columns' widths; those of 0 share the room that the others leave. */
  readonly widths: readonly number[];
  readonly stats: readonly Stat[];
  /** The coloured dot of each team; without one, the team's place has its colour. */
  readonly dot: number | undefined;
  readonly team: number;
  readonly form: { readonly col: number; readonly count: number };
  /** The heading rows and first columns of the three parts. */
  readonly table: { readonly row: number };
  readonly scores: { readonly row: number; readonly col: number };
  readonly chart: { readonly row: number; readonly col: number };
  readonly rowCount: number;
  readonly ribbon: RibbonConfig;
  readonly theme: Partial<Theme>;
}

/** A very large window has larger text, as the other showcases have. */
const isLarge = matchMedia("(min-width: 120rem) and (min-height: 70rem)").matches;
const LARGER = 16 / 13;

const PLACE = 38;
const DOT = 28;
const FORM = 32;
const GAP = 24;
const GOALS = 38;
const repeated = (width: number, count: number) => Array.from({ length: count }, () => width);

/** A low window has a ribbon of one row and lower rows, so that the chart is in view too. */
const isLow = innerHeight < 900;
const screen = {
  titleSize: isLow ? 14 : 17,
  chartTextSize: 8,
  ribbon: { mode: isLow ? "compact" : "auto" },
  theme: { rowHeight: isLow ? 24 : 28 },
} as const;

/** The table, and beside it the matches over the chart. */
function sideBySide(size: "wide" | "medium", stats: readonly Stat[]): Layout {
  const form = { col: 3 + stats.length, count: 5 };
  const col = form.col + form.count + 1;
  const table = [PLACE, DOT, 0, ...stats.map(({ width }) => width), ...repeated(FORM, form.count)];
  return {
    ...screen,
    size,
    widths: [...table, GAP, 0, GOALS, GOALS, 0],
    stats,
    dot: 1,
    team: 2,
    form,
    table: { row: 1 },
    scores: { row: 1, col },
    chart: { row: 7, col },
    rowCount: 50,
  };
}

const below = {
  table: { row: 8 },
  chart: { row: 20, col: 0 },
  ribbon: { mode: "compact" },
} as const;

const allStats = sideBySide("wide", [
  played,
  won,
  drawn,
  lost,
  goalsFor,
  against,
  difference,
  points,
]);
const wide: Layout = isLarge
  ? {
      ...allStats,
      widths: allStats.widths.map((width) => Math.round(width * LARGER)),
      titleSize: 21,
      chartTextSize: 10,
      theme: { rowHeight: 34 },
    }
  : allStats;
const medium = sideBySide("medium", [played, difference, points]);

/** The matches, the table and the chart, one over the other. */
const narrow: Layout = {
  ...screen,
  ...below,
  size: "narrow",
  rowCount: 34,
  widths: [PLACE, DOT, 0, 62, 54, 60, 50, 52, 64, ...repeated(FORM, 5)],
  stats: [played, won, drawn, lost, difference, points],
  dot: 1,
  team: 2,
  form: { col: 9, count: 5 },
  scores: { row: 1, col: 2 },
};

const phone: Layout = {
  ...below,
  size: "phone",
  titleSize: 14,
  chartTextSize: 8,
  rowCount: 29,
  widths: [32, 0, 44, 44, 44, 28, 28, 28],
  stats: [stat("Pl", 2, 44), stat("Diff", 8, 44), stat("Pts", 9, 44)],
  dot: undefined,
  team: 1,
  form: { col: 5, count: 3 },
  scores: { row: 1, col: 1 },
  theme: { rowHeight: 32, rowHeaderWidth: 0 },
};

/** The site's theme with the row height and the text size of the layout. */
export function sheetTheme(layout: Layout, theme: Partial<Theme> = {}): Partial<Theme> {
  const hasLargeText = isLarge && layout.size === "wide";
  const font = hasLargeText ? String(theme.font).replace("13px", "16px") : theme.font;
  return { ...theme, ...layout.theme, ...(font === undefined ? {} : { font }) };
}

/** The layout for the window as it is now. */
export function currentLayout(): Layout {
  if (innerWidth >= 1240) return wide;
  if (innerWidth >= 960) return medium;
  return innerWidth >= 780 ? narrow : phone;
}
