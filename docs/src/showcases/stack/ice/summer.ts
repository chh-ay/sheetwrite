import type {
  CellScalar,
  CellValue,
  ChartDefinition,
  Grid,
  PivotDefinition,
  Theme,
  Workbook,
} from "@sheetwrite/core";

interface Flavour {
  readonly name: string;
  /** The scoops of a usual day. */
  readonly usual: number;
  /** How much of that is left on a rainy day. */
  readonly rain: number;
}

export const FLAVOURS: readonly Flavour[] = [
  { name: "Chocolate", usual: 34, rain: 0.75 },
  { name: "Strawberry", usual: 30, rain: 0.4 },
  { name: "Vanilla", usual: 27, rain: 0.6 },
  { name: "Mint", usual: 18, rain: 0.25 },
  { name: "Lemon", usual: 22, rain: 0.15 },
  { name: "Blueberry", usual: 15, rain: 0.5 },
];

export const WEATHERS = ["Sunny", "Cloudy", "Rainy"] as const;
export type Weather = (typeof WEATHERS)[number];

/** Each month's first day, counted from June 1, and how well ice cream sells in it. */
const MONTHS = [
  { start: 0, demand: 0.8 },
  { start: 30, demand: 1.15 },
  { start: 61, demand: 1 },
];
const DAYS = 92;
/** June 1, 2027, as Excel counts days. */
const JUNE = 46_539;
const WEEKEND_DEMAND = 1.5;
const SUNNY_DEMAND = 1.3;
const CLOUDY_DEMAND = 0.8;

/** Numbers between 0 and 1, the same ones on every visit. */
function dice(seed: number): () => number {
  let state = seed;
  return () => {
    state = (state + 0x6d2b79f5) | 0;
    let bits = Math.imul(state ^ (state >>> 15), 1 | state);
    bits = (bits + Math.imul(bits ^ (bits >>> 7), 61 | bits)) ^ bits;
    return ((bits ^ (bits >>> 14)) >>> 0) / 2 ** 32;
  };
}

const HEADINGS = ["Date", "Month", "Weather", "Flavour", "Scoops", "Sales"];
const [DATE, MONTH, WEATHER, FLAVOUR, SCOOPS, SALES] = [0, 1, 2, 3, 4, 5];

function rows_of_summer(): CellScalar[][] {
  const roll = dice(23);
  const rows: CellScalar[][] = [];
  for (let day = 0; day < DAYS; day++) {
    const sky = roll();
    const weather: Weather = sky < 0.52 ? "Sunny" : sky < 0.8 ? "Cloudy" : "Rainy";
    const month = MONTHS.findLast(({ start }) => day >= start) ?? { start: 0, demand: 1 };
    const is_weekend = (JUNE + day) % 7 < 2;
    for (const { name, usual, rain } of FLAVOURS) {
      const by_weather = { Sunny: SUNNY_DEMAND, Cloudy: CLOUDY_DEMAND, Rainy: rain }[weather];
      const expected = usual * (is_weekend ? WEEKEND_DEMAND : 1) * month.demand * by_weather;
      const scoops = Math.round(expected * (0.75 + roll() * 0.5));
      rows.push([JUNE + day, JUNE + month.start, weather, name, scoops]);
    }
  }
  return rows;
}

const sold = rows_of_summer();
/** Each column's cells under its heading; the sheet calculates the sales. */
const cells = (col: number): (CellScalar | CellValue)[] =>
  col === SALES
    ? sold.map((_, i) => ({ kind: "formula", src: `=E${i + 2}*2.5` }))
    : sold.map((row) => row[col] ?? null);

export const [SALES_SHEET, SUMMER_SHEET] = ["sales", "summer"];
const FORMATS: Readonly<Record<number, string>> = {
  [DATE]: "mmm d",
  [MONTH]: "mmmm",
  [SCOOPS]: "#,##0",
  [SALES]: "$#,##0.00",
};
/** The widths are proportions: the columns fill the sheet. */
const SALES_WIDTHS = [110, 100, 100, 120, 90, 100];
const SUMMER_WIDTHS = [126, 100, 100, 100, 118];
/** The columns of the sales that a small screen leaves out, the first one first. */
export const leaving = [MONTH, SALES];
/** Each column's longest text in the pivot table; the second column also needs room for its filter button. */
export const longest = ["Grand Total.", "Cloudy ___", "6,701.", "August.", "Grand Total."];

/** The rows that a pivot table's filter takes above it. */
const FILTER_ROWS = 2;
const PIVOT = "scoops";
/** The pivot table stays where it is: without a filter, the filter's rows are free. */
const pivot = (weathers: readonly Weather[]): PivotDefinition => ({
  id: PIVOT,
  name: "Scoops",
  source: {
    range: {
      sheet: SALES_SHEET,
      start: { row: 0, col: DATE },
      end: { row: sold.length, col: SALES },
    },
  },
  ...(weathers.length === WEATHERS.length
    ? { anchor: { row: FILTER_ROWS, col: 0 } }
    : { anchor: { row: 0, col: 0 }, filters: [{ field: WEATHER, values: [...weathers] }] }),
  rows: [FLAVOUR],
  columns: [MONTH],
  values: [{ field: SCOOPS, aggregation: "SUM", name: "Scoops sold", numberFormat: "#,##0" }],
  rowHeaderCaption: "Flavour",
  columnHeaderCaption: "Month",
});

/** The first row under the pivot table: its filter, two headings, the flavours and the total. */
const UNDER_PIVOT = FILTER_ROWS + 2 + FLAVOURS.length + 1;
/** On the pivot table itself, a selected cell opens the list of its fields. */
const FREE_CELL = { row: UNDER_PIVOT, col: 0 };
const CHART_SPACE = 8;
const LEAST_CHART = { width: 240, height: 200 };
const MOST_CHART_HEIGHT = 720;
const chart = (place: { row: number; width: number; height: number }): ChartDefinition => ({
  id: "scoops-by-month",
  kind: "column",
  title: "Scoops by month",
  legend: "bottom",
  anchor: { ...place, col: 0, offsetX: CHART_SPACE, offsetY: 0 },
  series: [],
  pivot: PIVOT,
});

export const workbook: Workbook = {
  activeSheet: SALES_SHEET,
  sheets: [
    {
      id: SALES_SHEET,
      name: "Sales",
      rowCount: sold.length + 1,
      frozenRows: 1,
      columns: HEADINGS.map((heading, col) => ({
        key: heading,
        header: "",
        width: SALES_WIDTHS[col] ?? 0,
        ...(FORMATS[col] === undefined ? {} : { numberFormat: FORMATS[col] }),
      })),
    },
    {
      id: SUMMER_SHEET,
      name: "Summer",
      rowCount: 60,
      columns: SUMMER_WIDTHS.map((width, col) => ({ key: `summer-${col}`, header: "", width })),
      pivots: [pivot(WEATHERS)],
      charts: [chart({ row: UNDER_PIVOT + 1, ...LEAST_CHART })],
      activeCell: FREE_CELL,
    },
  ],
};

export const data = {
  rowCount: sold.length + 1,
  columns: Object.fromEntries(HEADINGS.map((heading, col) => [heading, [heading, ...cells(col)]])),
};

const PHONE = "(max-width: 43.999rem)";

const LARGE = "(min-width: 120rem) and (min-height: 70rem)";

/** The row numbers of both sheets need as much as the 553 of the longer one. */
const ROW_NUMBERS = 36;

/** Low rows, so that the pivot table and its chart fit together. A phone has smaller text, a very large window larger. */
export function compact(theme: Partial<Theme> | undefined): Partial<Theme> {
  const font = (size: string) => String(theme?.font).replace("13px", size);
  if (matchMedia(LARGE).matches) {
    return { ...theme, rowHeight: 34, rowHeaderWidth: ROW_NUMBERS + 8, font: font("16px") };
  }
  const low = { ...theme, rowHeight: 26, rowHeaderWidth: ROW_NUMBERS };
  return matchMedia(PHONE).matches ? { ...low, font: font("11px") } : low;
}

/** Filters the pivot table as its own menu does, one step to undo, and shows it. */
export function filterWeather(grid: Grid, weathers: readonly Weather[]): void {
  grid.setPivot(pivot(weathers), SUMMER_SHEET);
  grid.setActiveSheet(SUMMER_SHEET);
  grid.setSelection({ kind: "cell", addr: { sheet: SUMMER_SHEET, ...FREE_CELL } });
}

/** The weathers that the pivot table's filter keeps. */
export function weathersOf(grid: Grid): readonly Weather[] {
  const filters = grid.getPivots(SUMMER_SHEET).find(({ id }) => id === PIVOT)?.filters;
  const kept = filters?.find(({ field }) => field === WEATHER)?.values;
  return kept === undefined ? WEATHERS : WEATHERS.filter((weather) => kept.includes(weather));
}

/** Each flavour's scoops, as the pivot table's last column has them. */
export function scoopsOf(grid: Grid): ReadonlyMap<string, number> {
  const scoops = new Map<string, number>();
  const result = grid.getPivotResult(SUMMER_SHEET, PIVOT);
  if (result?.status !== "ok") return scoops;
  for (let end = result.reportCols - 1; end < result.cells.length; end += result.cols) {
    const [name, sum] = [result.cells[end - result.reportCols + 1], result.cells[end]];
    if (typeof sum === "number") scoops.set(String(name), sum);
  }
  return scoops;
}

/** Keeps the chart under the pivot table, as large as the room there. No step to undo. */
export function fitChart(grid: Grid): () => void {
  const scroller = document.querySelector(".sw-stack__app .sheetwrite-scroller");
  if (scroller === null) return () => undefined;
  let placed = "";
  const fit = () => {
    const { headerHeight, rowHeight, rowHeaderWidth } = grid.getTheme();
    const result = grid.getPivotResult(SUMMER_SHEET, PIVOT);
    const under = Math.max(UNDER_PIVOT, result ? result.anchor.row + result.rows : 0);
    const row = under + 1;
    const width = scroller.clientWidth - rowHeaderWidth - 2 * CHART_SPACE;
    const top = headerHeight + row * rowHeight;
    const height = Math.min(MOST_CHART_HEIGHT, scroller.clientHeight - top - CHART_SPACE);
    const place = {
      row,
      width: Math.max(LEAST_CHART.width, width),
      height: Math.max(LEAST_CHART.height, height),
    };
    // A chart that the visitor moved stays there until the room or the pivot table changes.
    if (placed === JSON.stringify(place)) return;
    placed = JSON.stringify(place);
    grid.store.applyTransaction({
      patches: [{ op: "setChart", sheet: SUMMER_SHEET, chart: chart(place) }],
    });
  };
  const observer = new ResizeObserver(fit);
  observer.observe(scroller);
  const stop = grid.on("change", fit);
  return () => {
    observer.disconnect();
    stop();
  };
}
