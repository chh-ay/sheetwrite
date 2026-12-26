import type {
  ChartDefinition,
  ConditionalFormatRule,
  DocumentOp,
  Grid,
  Range,
  Style,
} from "@sheetwrite/core";

import { rowGutterWidth } from "../../column-fit.js";
import { siteColorScheme } from "../../site-grid-theme.js";
import type { Layout } from "./layout.js";
import { TEAMS, TODAY, today } from "./season.js";
import { backSheets, LEAGUE, letter, RACE } from "./sheets.js";

const CHART = "race";
const GREEN = "#1f6f54";
/** Ten names beside the chart need this much. */
const LOWEST_CHART = 218;
const HIGHEST_CHART = 560;
const CHART_FRAME = 2;
/** A row that a team's name fits into from bottom to top. */
const UPRIGHT_NAMES = 100;

const palettes = {
  light: {
    ink: "#161816",
    line: "#b9c0ba",
    first: "#e3f3ea",
    last: "#fdeae5",
    entry: "#fff3bf",
    entered: "#1f5fd6",
    won: "#1a7a50",
    drawn: "#dfe4df",
    lost: "#c8402a",
  },
  dark: {
    ink: "#eef2ec",
    line: "#4a524c",
    first: "#17352a",
    last: "#3a211b",
    entry: "#4a3d14",
    entered: "#ffe9a0",
    won: "#1d6b49",
    drawn: "#3b423d",
    lost: "#8a3522",
  },
};

const area = (sheet: string, rows: [number, number], cols: [number, number]): Range => ({
  sheet,
  start: { row: rows[0], col: cols[0] },
  end: { row: rows[1], col: cols[1] },
});

/** The colours and formats of the four sheets, for the site's light or dark theme. */
export function colours(layout: Layout): DocumentOp[] {
  const { size, titleSize, stats, dot, team, form, table, scores, chart, widths } = layout;
  const scheme = siteColorScheme();
  const palette = palettes[scheme];
  const first = table.row + 1;
  const last = table.row + TEAMS.length;
  const lastForm = form.col + form.count - 1;
  const lastStat = form.col - 1;
  const match = scores.row + 1;
  const goals: [number, number] = [scores.col + 1, scores.col + 2];
  const chartEnd = chart.col === 0 ? widths.length - 1 : scores.col + 3;
  const difference = team + 1 + stats.findIndex(({ title }) => title === "Diff");

  const paint = (rows: [number, number], cols: [number, number], style: Style): DocumentOp => ({
    op: "setRangeStyle",
    range: area(LEAGUE, rows, cols),
    style,
  });
  const heading: Style = { font: { bold: true, color: "#ffffff" }, fill: { solid: GREEN } };
  const bold: Style = { font: { bold: true } };
  const centred: Style = { alignment: { horizontal: "center" } };
  const right: Style = { alignment: { horizontal: "right" } };
  const edge = { style: "thin", color: palette.line } as const;

  const styles = [
    paint([0, 0], [0, 0], { font: { bold: true, size: titleSize } }),
    paint([table.row, table.row], [0, lastForm], heading),
    paint([scores.row, scores.row], [scores.col, scores.col + 3], heading),
    paint([chart.row, chart.row], [chart.col, chartEnd], heading),

    paint([table.row, last], [team + 1, lastStat], right),
    paint([table.row, last], [0, dot ?? 0], centred),
    ...(dot === undefined ? [] : [paint([first, last], [dot, dot], { font: { size: 15 } })]),
    paint([first, last], [team, team], bold),
    paint([first, last], [lastStat, lastStat], bold),
    paint([first, last], [difference, difference], { numberFormat: { code: "+0;-0;0" } }),
    paint([first, first], [0, lastStat], { fill: { solid: palette.first } }),
    paint([last - 1, last], [0, lastStat], { fill: { solid: palette.last } }),
    paint([first, last], [form.col, lastForm], {
      ...centred,
      numberFormat: { code: '[=3]"W";[=1]"D";"L"' },
    }),

    paint([match, scores.row + today.length], [scores.col, scores.col], right),
    paint([match, scores.row + today.length], goals, { ...centred, ...bold }),
    paint([match, match], [scores.col, scores.col], bold),
    paint([match, match], [scores.col + 3, scores.col + 3], bold),
    paint([match, match], goals, {
      fill: { solid: palette.entry },
      font: { bold: true, color: palette.entered },
      borders: { top: edge, bottom: edge, left: edge, right: edge },
    }),
    ...backSheets(layout).map((sheet): DocumentOp => ({
      op: "setRangeStyle",
      range: area(sheet.id, [0, 0], [0, sheet.widths.length - 1]),
      style: heading,
    })),
  ];
  if (size !== "wide") {
    const range = area(RACE, [0, 0], [0, TEAMS.length]);
    const upright: Style = { alignment: { horizontal: "center", rotation: { degrees: 90 } } };
    styles.push({ op: "setRowMeta", sheet: RACE, row: 0, meta: { height: UPRIGHT_NAMES } });
    styles.push({ op: "setRangeStyle", range, style: upright });
  }

  const rule = (cols: [number, number], source: string, style: Style): ConditionalFormatRule => ({
    range: area(LEAGUE, [first, last], cols),
    when: { kind: "formula", source },
    style,
  });
  const result = (points: number, solid: string, color: string) =>
    rule([form.col, lastForm], `=${letter(form.col)}${first + 1}=${points}`, {
      fill: { solid },
      font: { color, bold: true },
    });
  const conditionalFormats = [
    ...TEAMS.map(({ name, [scheme]: color }) =>
      rule([dot ?? 0, dot ?? 0], `=$${letter(team)}${first + 1}="${name}"`, {
        font: { color, bold: true },
      }),
    ),
    result(3, palette.won, "#ffffff"),
    result(1, palette.drawn, palette.ink),
    result(0, palette.lost, "#ffffff"),
  ];
  return [...styles, { op: "setSheetMeta", sheet: LEAGUE, patch: { conditionalFormats } }];
}

/** The chart under its heading; it takes the room that is left in the window. */
function raceChart(layout: Layout, width: number, room: number): DocumentOp {
  const { chart, chartTextSize } = layout;
  const scheme = siteColorScheme();
  const height = Math.max(LOWEST_CHART, Math.min(HIGHEST_CHART, room));
  const definition: ChartDefinition = {
    id: CHART,
    kind: "line",
    legend: "right",
    text: { size: chartTextSize },
    anchor: { row: chart.row + 1, col: chart.col, offsetX: 0, offsetY: 0, width, height },
    axes: { x: { onTickMarks: true, text: { size: chartTextSize } } },
    series: TEAMS.map(({ name, [scheme]: color }, i) => ({
      name,
      values: area(RACE, [1, TODAY], [i + 1, i + 1]),
      categories: area(RACE, [1, TODAY], [0, 0]),
      line: { color, width: 2 },
    })),
  };
  return { op: "setChart", sheet: LEAGUE, chart: definition };
}

const total = (widths: readonly number[]) => widths.reduce((sum, width) => sum + width, 0);

/**
 * The widths that fill the room: the columns of width 0 share what the others
 * leave, or all of them grow together. The first that grows takes the odd pixels.
 */
function filling(widths: readonly number[], room: number): number[] {
  const free = widths.filter((width) => width === 0).length;
  const share = Math.floor((room - total(widths)) / free);
  const wider = widths.map((width) =>
    free === 0 ? Math.floor((width * room) / total(widths)) : width || share,
  );
  const first = Math.max(0, widths.indexOf(0));
  const odd = room - total(wider);
  return wider.map((width, i) => (i === first ? width + odd : width));
}

/** Fits the columns and the chart to the window as it is now. No step to undo. */
export function fitLeague(grid: Grid, layout: Layout, scroller: Element): void {
  const { rowHeaderWidth, rowHeight, headerHeight } = grid.getTheme();
  const room = (rowCount: number) =>
    scroller.clientWidth - (rowHeaderWidth === 0 ? 0 : rowGutterWidth(rowCount, rowHeaderWidth));
  if (scroller.clientWidth === 0) return;

  const patches: DocumentOp[] = [];
  const resize = (sheet: string, widths: readonly number[]) =>
    widths.forEach((width, col) => patches.push({ op: "setColumn", sheet, col, patch: { width } }));
  const league = filling(layout.widths, room(layout.rowCount));
  resize(LEAGUE, league);
  for (const sheet of backSheets(layout)) {
    resize(sheet.id, filling(sheet.widths, room(sheet.rowCount)));
  }

  const { row, col } = layout.chart;
  const width = total(league.slice(col)) - 1;
  const above = headerHeight + (row + 1) * rowHeight + CHART_FRAME;
  patches.push(raceChart(layout, width, scroller.clientHeight - above));
  grid.store.applyTransaction({ patches });
}
