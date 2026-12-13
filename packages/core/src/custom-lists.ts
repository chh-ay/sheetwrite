// Excel's custom lists: the day and month lists Excel has built in, and the
// lists a user adds in its Custom Lists dialog. AutoFill continues an entry
// of any of them, and the Sort dialog's Order › Custom List… sorts by one.

/** One custom list: its entries in order. */
export type CustomList = readonly string[];

/** Excel's built-in custom lists, in the order its Custom Lists dialog shows them (en-US). */
export const BUILT_IN_CUSTOM_LISTS: readonly CustomList[] = [
  ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"],
  ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"],
  ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
  [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
  ],
];

/** Every custom list, the built-in ones first and then the user's, as Excel lists them. */
export function allCustomLists(user: readonly CustomList[] | undefined): readonly CustomList[] {
  return user === undefined || user.length === 0
    ? BUILT_IN_CUSTOM_LISTS
    : [...BUILT_IN_CUSTOM_LISTS, ...user];
}
