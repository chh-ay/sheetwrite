const DAYS = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const PEOPLE = ["Ana", "Ben", "Carla", "David", "Emma", "Farid", "Grace", "Hugo", "Ines", "Jonas"];
/** A day's shifts, from the first coffee to closing time. */
const HOURS = [
  [7, 13],
  [7.5, 15],
  [9, 17],
  [11, 16],
  [12, 20],
  [15, 21],
] as const;

/** A café's week. A time is a part of a day, as in Excel. */
export const shifts = DAYS.flatMap((day, d) =>
  HOURS.map(([from, to], h) => ({
    day,
    person: PEOPLE[(d * 3 + h) % PEOPLE.length] ?? "",
    from: from / 24,
    to: to / 24,
    hours: null,
  })),
);

const text = { headerStyle: { font: { bold: true }, alignment: { horizontal: "left" } } } as const;
const number = {
  headerStyle: { font: { bold: true }, alignment: { horizontal: "right" } },
} as const;

/** The widths are proportions: the columns fill the sheet. */
export const columns = [
  { key: "day", title: "Day", width: 110, ...text },
  { key: "person", title: "Person", width: 90, ...text },
  { key: "from", title: "From", width: 70, numberFormat: "h:mm", ...number },
  { key: "to", title: "To", width: 70, numberFormat: "h:mm", ...number },
  { key: "hours", title: "Hours", width: 70, numberFormat: "0.0", ...number },
] as const;
