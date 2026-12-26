import type { CellScalar } from "@sheetwrite/core";

export interface Team {
  readonly name: string;
  /** Its colour in the table and in the chart; readable as text on the table's tinted rows. */
  readonly light: string;
  readonly dark: string;
}

const team = (name: string, light: string, dark: string): Team => ({ name, light, dark });

export const TEAMS: readonly Team[] = [
  team("Harbour Town", "#1d68c5", "#6fa8f5"),
  team("Northfield", "#be3e27", "#ff8a6e"),
  team("Old Mill", "#0c784e", "#4fcf97"),
  team("Riverside", "#854cc8", "#b990f2"),
  team("Stonebridge", "#5d6670", "#aab4bd"),
  team("Westgate", "#906000", "#f2b93d"),
  team("Kingsley", "#b73778", "#f58abf"),
  team("Ash Park", "#1f7481", "#63c5d4"),
  team("Lakeview", "#7a5a3c", "#c9a27e"),
  team("Highmoor", "#47751d", "#9ccb68"),
];

/** A match: its day, its teams, and the goals of each. */
export interface Match {
  readonly day: number;
  readonly home: string;
  readonly away: string;
  readonly goals: Score;
}
export type Score = readonly [home: CellScalar, away: CellScalar];

/** One line for each matchday: the numbers of the two teams in the list above, and their goals. */
const RESULTS = [
  "54 1:1, 81 1:2, 07 1:1, 36 3:1, 92 0:2",
  "48 0:2, 57 2:1, 31 2:3, 02 3:1, 96 0:3",
  "74 2:1, 38 2:0, 52 0:1, 91 1:0, 06 2:0",
  "43 1:1, 72 0:1, 98 0:0, 56 2:1, 01 1:2",
  "24 0:2, 93 3:1, 76 1:0, 08 6:1, 51 3:2",
  "49 2:0, 26 2:2, 03 2:3, 71 4:0, 58 2:1",
  "64 0:2, 09 3:0, 21 0:6, 53 3:2, 78 0:2",
  "40 4:1, 61 3:4, 59 2:0, 28 2:0, 73 1:3",
  "14 0:2, 50 1:3, 68 1:1, 79 0:0, 23 1:0",
  "45 1:0, 18 1:0, 70 1:3, 63 2:2, 29 2:2",
  "84 1:0, 75 1:3, 13 0:3, 20 3:1, 69 1:2",
  "47 2:1, 83 0:2, 25 0:3, 19 5:0, 60 2:0",
  "34 2:1, 27 2:0, 89 1:2, 65 0:1, 10 4:1",
  "42 1:0, 39 1:0, 67 1:2, 80 0:4, 15 2:2",
  "94 2:2, 62 2:2, 30 1:0, 17 1:0, 85 1:1",
  // The last matchday: the first match has no score yet.
  "35 :, 46 2:1, 90 1:0, 12 3:2, 87 2:3",
];

const teamName = (digit: string | undefined) => TEAMS[Number(digit)]?.name ?? "";
const goalCount = (text: string | undefined) => (text ? Number(text) : null);

const matches = RESULTS.flatMap((line, index) =>
  line.split(", ").map((match): Match => {
    const [pair = "", score = ""] = match.split(" ");
    const [home, away] = score.split(":");
    return {
      day: index + 1,
      home: teamName(pair[0]),
      away: teamName(pair[1]),
      goals: [goalCount(home), goalCount(away)],
    };
  }),
);

export const TODAY = RESULTS.length;
export const earlier = matches.filter(({ day }) => day < TODAY);
export const today = matches.filter(({ day }) => day === TODAY);
