import type { CellScalar, Column, DocumentOp, Grid, Workbook } from "@sheetwrite/core";

import type { Layout } from "./layout.js";
import { earlier, type Match, type Score, TEAMS, TODAY, today } from "./season.js";

export const LEAGUE = "league";
export const RACE = "race";
const [MATCHES, TEAM_SHEET] = ["matches", "teams"];

type Row = readonly CellScalar[];

/** A column's letter; no sheet here has more than 26. */
export const letter = (col: number) => String.fromCharCode(65 + col);
const cellName = (row: number, col: number) => `${letter(col)}${row + 1}`;

/** The first scores are what is known; the visitor's own come back when the layout changes. */
export const knownScores: readonly Score[] = today.map(({ goals }) => goals);

// ── The formulas read these columns of the Matches sheet ──
const lastMatch = earlier.length + today.length + 1;
const matchColumn = (name: string) => `Matches!$${name}$2:$${name}$${lastMatch}`;
const [DAY, HOME, HOME_GOALS, AWAY_GOALS, AWAY, HOME_POINTS, AWAY_POINTS] = [..."ABCDEFG"].map(
  matchColumn,
);

/** Every match of the season. Today's scores are read from the League sheet. */
function matchRows({ scores, size }: Layout): Row[] {
  const entered = (row: number, col: number) => {
    const cell = `League!${cellName(row, col)}`;
    return `=IF(${cell}="","",${cell})`;
  };
  const row = ({ day, home, away }: Match, goals: Score, index: number): Row => {
    const line = index + 2;
    return [
      day,
      home,
      ...goals,
      away,
      `=IF(OR(C${line}="",D${line}=""),"",IF(C${line}>D${line},3,IF(C${line}=D${line},1,0)))`,
      `=IF(F${line}="","",IF(F${line}=1,1,3-F${line}))`,
    ];
  };
  return [
    size === "phone"
      ? ["Day", "Home", "G", "G", "Away", "P", "P"]
      : ["Matchday", "Home", "Goals", "Goals", "Away", "Points home", "Points away"],
    ...earlier.map((match, i) => row(match, match.goals, i)),
    ...today.map((match, i) => {
      const at = scores.row + 1 + i;
      const goals = [entered(at, scores.col + 1), entered(at, scores.col + 2)] as const;
      return row(match, goals, earlier.length + i);
    }),
  ];
}

/** What each team has done so far, counted from the matches. */
function teamRows({ size }: Layout): Row[] {
  const rows = TEAMS.map(({ name }, i): Row => {
    const line = i + 2;
    const count = (points: string) =>
      `=COUNTIFS(${HOME},$A${line},${HOME_POINTS},${points})` +
      `+COUNTIFS(${AWAY},$A${line},${AWAY_POINTS},${points})`;
    const goals = (atHome = "", away = "") =>
      `=SUMIFS(${atHome},${HOME},$A${line},${HOME_POINTS},">=0")` +
      `+SUMIFS(${away},${AWAY},$A${line},${AWAY_POINTS},">=0")`;
    return [
      name,
      count('">=0"'),
      count("3"),
      count("1"),
      count("0"),
      goals(HOME_GOALS, AWAY_GOALS),
      goals(AWAY_GOALS, HOME_GOALS),
      `=F${line}-G${line}`,
      `=3*C${line}+D${line}`,
    ];
  });
  const headings =
    size === "phone"
      ? ["Team", "Pl", "W", "D", "L", "F", "A", "Diff", "Pts"]
      : ["Team", "Played", "Won", "Drawn", "Lost", "For", "Against", "Diff", "Points"];
  return [headings, ...rows];
}

/** Each team's points after each matchday, for the chart. */
function raceRows(): Row[] {
  const days = Array.from({ length: TODAY }, (_, i): Row => {
    const until = `${DAY},"<="&$A${i + 2}`;
    const points = TEAMS.map((_team, col) => {
      const name = `${letter(col + 1)}$1`;
      return `=SUMIFS(${HOME_POINTS},${HOME},${name},${until})+SUMIFS(${AWAY_POINTS},${AWAY},${name},${until})`;
    });
    return [i + 1, ...points];
  });
  return [["Matchday", ...TEAMS.map(({ name }) => name)], ...days];
}

/** The sheet that people see first: the scores, and the table that sorts itself. */
function leagueRows(layout: Layout, known: readonly Score[]): Row[] {
  const { widths, stats, dot, team, form, table, scores, chart, rowCount } = layout;
  const rows = Array.from({ length: rowCount }, () => widths.map((): CellScalar => null));
  const write = (row: number, col: number, ...cells: Row) =>
    rows[row]?.splice(col, cells.length, ...cells);

  write(0, 0, "Town League");
  write(scores.row, scores.col, `Saturday, matchday ${TODAY}`);
  today.forEach(({ home, away }, i) => {
    const goals = known[i] ?? [null, null];
    write(scores.row + 1 + i, scores.col, home, ...goals, away);
  });
  write(chart.row, chart.col, "Points after each matchday");

  write(table.row, 0, "#");
  write(table.row, team, "Team", ...stats.map(({ title }) => title), "Form");
  const columns = [1, ...stats.map(({ from }) => from)].join(",");
  const first = table.row + 1;
  TEAMS.forEach((_, i) => {
    const row = first + i;
    write(row, 0, i + 1);
    if (dot !== undefined) write(row, dot, "●");
    const name = `$${cellName(row, team)}`;
    const results =
      `FILTER(IF(${HOME}=${name},${HOME_POINTS},${AWAY_POINTS}),` +
      `((${HOME}=${name})+(${AWAY}=${name}))*(${HOME_POINTS}<>""))`;
    const last = Array.from(
      { length: form.count },
      (_result, col) => `=INDEX(TAKE(${results},-${form.count}),${col + 1})`,
    );
    write(row, form.col, ...last);
  });
  // One formula writes the whole table: most points first, then the goal difference, then the goals.
  const ranked = `CHOOSECOLS(Teams!$A$2:$I$11,${columns})`;
  const order = "Teams!$I$2:$I$11,-1,Teams!$H$2:$H$11,-1,Teams!$F$2:$F$11,-1";
  write(first, team, `=SORTBY(${ranked},${order})`);
  return rows;
}

function fill(sheet: string, rows: readonly Row[]): DocumentOp {
  const colCount = rows[0]?.length ?? 0;
  const formulas: [number, string][] = [];
  const values = rows.flat().map((content, i) => {
    if (typeof content !== "string" || !content.startsWith("=")) return content;
    formulas.push([i, content]);
    return null;
  });
  const end = { row: rows.length - 1, col: colCount - 1 };
  return {
    op: "setBlock",
    range: { sheet, start: { row: 0, col: 0 }, end },
    block: { rowCount: rows.length, colCount, values, formulas },
  };
}

/** Everything that the four sheets say. */
export const contents = (layout: Layout, known: readonly Score[]): DocumentOp[] => [
  fill(MATCHES, matchRows(layout)),
  fill(TEAM_SHEET, teamRows(layout)),
  fill(RACE, raceRows()),
  fill(LEAGUE, leagueRows(layout, known)),
];

/** The scores on the sheet, with those that a visitor typed. */
export function readScores({ store }: Grid, { scores }: Layout): Score[] {
  const goals = (row: number, col: number) => store.getCell({ sheet: LEAGUE, row, col }).resolved;
  return today.map((_, i) => {
    const row = scores.row + 1 + i;
    return [goals(row, scores.col + 1), goals(row, scores.col + 2)];
  });
}

/** The three sheets behind the table. Columns of width 0 share the room that the others leave. */
export function backSheets({ size }: Layout) {
  const isPhone = size === "phone";
  const race = size === "wide" ? [84, ...TEAMS.map(() => 104)] : [36, ...TEAMS.map(() => 0)];
  return [
    {
      id: MATCHES,
      name: "Matches",
      rowCount: lastMatch,
      widths: isPhone ? [40, 0, 28, 28, 0, 32, 32] : [80, 110, 60, 60, 110, 100, 100],
    },
    {
      id: TEAM_SHEET,
      name: "Teams",
      rowCount: TEAMS.length + 1,
      widths: isPhone ? [0, 30, 30, 30, 30, 32, 32, 40, 36] : [110, 66, 54, 62, 54, 54, 72, 54, 66],
    },
    { id: RACE, name: "Race", rowCount: TODAY + 1, widths: race },
  ];
}

const columns = (widths: readonly number[]): Column[] =>
  widths.map((width, i) => ({ key: letter(i), header: "", width: width || 100 }));

/** The workbook without its contents. */
export const workbook = (layout: Layout): Workbook => ({
  activeSheet: LEAGUE,
  sheets: [
    {
      id: LEAGUE,
      name: "League",
      rowCount: layout.rowCount,
      columns: columns(layout.widths),
    },
    ...backSheets(layout).map(({ id, name, rowCount, widths }) => ({
      id,
      name,
      rowCount,
      columns: columns(widths),
      frozenRows: 1,
    })),
  ],
});
