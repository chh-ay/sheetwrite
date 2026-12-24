/**
 * What the report shows and where: its places in each window, the choices that
 * the reader can press, and how they look.
 */
import type { DocumentOp, Style } from "@sheetwrite/core";

import {
  colorsOf,
  FIRST_ROWS,
  type PageColumns,
  pageColumns,
  type PageKind,
  pageKind,
  points,
  sized,
  solid,
  titleScale,
} from "./page-sheet.js";
import { type Field, FIELDS, ORDER_COUNT, type SquaresLayout } from "./report-orders.js";

/** The sheet that the page shows. */
export const REPORT = "report";
/** From this many whole columns on, the squares have their full size. */
const FULL_SQUARE_COLUMNS = 7;
/** From this many whole columns on, the longest row of all orders has room. */
const ALL_ORDERS_COLUMNS = 12;
const MIDDLE_COLUMNS = 9;

/** A block of cells: its first row in the section, its first column, its rows and its columns. */
type Block = readonly [row: number, col: number, rows: number, columns: number];

/** Where the parts stand, in rows of the section. */
interface Places {
  readonly title: Block;
  readonly titleSize: number;
  readonly lead: Block;
  readonly leadSize: number;
  readonly choices: readonly [row: number, col: number];
  readonly note: Block;
  readonly pivot: number;
}

const PLACES: Readonly<Record<PageKind | "middle", Places>> = {
  wide: {
    title: [1, 0, 3, 6],
    titleSize: 40,
    choices: [1, 6],
    lead: [4, 0, 2, 6],
    leadSize: 17,
    note: [5, 6, 1, 6],
    pivot: 7,
  },
  middle: {
    title: [1, 0, 3, 4],
    titleSize: 40,
    choices: [1, 4],
    lead: [4, 0, 4, 4],
    leadSize: 17,
    note: [5, 4, 1, 5],
    pivot: 9,
  },
  narrow: {
    title: [1, 0, 3, 6],
    titleSize: 36,
    lead: [4, 0, 3, 6],
    leadSize: 17,
    choices: [8, 0],
    note: [12, 0, 1, 6],
    pivot: 14,
  },
  phone: {
    title: [1, 0, 3, 4],
    titleSize: 32,
    lead: [4, 0, 4, 4],
    leadSize: 17,
    choices: [9, 0],
    note: [19, 0, 2, 4],
    pivot: 22,
  },
};
/** On a phone each choice has a row for its label and two for its cells. */
const PHONE_CHOICE_ROWS = 3;

type Measure = "Orders" | "Revenue";
export type Choice =
  | { readonly name: "rows" | "columns"; readonly value: Field }
  | { readonly name: "show"; readonly value: Measure };

/** What the reader chose; the table on show can change it too, by Undo. */
export interface Chosen {
  rows: Field;
  columns: Field;
  show: Measure;
}

const MEASURES: readonly Measure[] = ["Orders", "Revenue"];
const CHOICES: readonly { readonly label: string; readonly options: readonly Choice[] }[] = [
  { label: "Group by", options: FIELDS.map((value) => ({ name: "rows", value })) },
  { label: "then by", options: FIELDS.map((value) => ({ name: "columns", value })) },
  { label: "Show", options: MEASURES.map((value) => ({ name: "show", value })) },
];

/** The choice that a button of the page's markup stands for, such as `data-rows="Region"`. */
export function choiceOf(button: HTMLElement): Choice | undefined {
  return CHOICES.flatMap(({ options }) => options).find(
    ({ name, value }) => button.dataset[name] === value,
  );
}

/** All that depends on the window: the sheet, its places, and how many orders fit beside the numbers. */
export interface ReportView extends PageColumns, SquaresLayout {
  readonly width: number;
  readonly kind: PageKind;
  readonly places: Places;
  /**
   * The page's row at which the section starts. The sheet starts at the page's
   * first row and is shown from this one on, so a cell has the address that the
   * page shows.
   */
  readonly top: number;
  readonly rows: number;
}

export function measureReport(section: HTMLElement): ReportView {
  const width = section.clientWidth;
  const kind = pageKind();
  const columns = pageColumns(width);
  const row = sized(32);
  const places = PLACES[kind === "narrow" && columns.whole >= MIDDLE_COLUMNS ? "middle" : kind];
  return {
    ...columns,
    width,
    kind,
    row,
    places,
    tableRow: places.pivot,
    top: FIRST_ROWS[kind] + Math.round(section.offsetTop / row),
    rows: Math.round(section.clientHeight / row),
    // The longest row of all orders needs ten columns, and that of half of them five.
    square: sized(columns.whole >= FULL_SQUARE_COLUMNS ? 8 : 4),
    orders: columns.whole >= ALL_ORDERS_COLUMNS ? ORDER_COUNT : ORDER_COUNT / 2,
  };
}

export interface ChoiceCell {
  readonly choice: Choice;
  readonly row: number;
  readonly col: number;
}

export interface LabelCell {
  readonly label: string;
  readonly row: number;
  readonly col: number;
}

/** The cells one can press. */
export function choiceCells({ kind, places, top }: ReportView): ChoiceCell[] {
  const [row, col] = places.choices;
  const is_stacked = kind === "phone";
  return CHOICES.flatMap(({ options }, index) =>
    options.map((choice, at) => ({
      choice,
      row: top + row + (is_stacked ? index * PHONE_CHOICE_ROWS + 1 : index),
      col: is_stacked ? at : col + 1 + at,
    })),
  );
}

export function labelCells({ kind, places, top }: ReportView): LabelCell[] {
  const [row, col] = places.choices;
  const step = kind === "phone" ? PHONE_CHOICE_ROWS : 1;
  return CHOICES.map(({ label }, index) => ({ label, row: top + row + index * step, col }));
}

export function styled(
  r0: number,
  c0: number,
  r1: number,
  c1: number,
  style: Style | null,
): DocumentOp {
  return {
    op: "setRangeStyle",
    range: { sheet: REPORT, start: { row: r0, col: c0 }, end: { row: r1, col: c1 } },
    style,
  };
}

/** The page's colors that the report's own cells use. */
export interface ReportColors {
  readonly ink: string;
  readonly soft: string;
  readonly head: string;
  readonly green: string;
  readonly onGreen: string;
}

export function reportColors(section: HTMLElement): ReportColors {
  const of = colorsOf(section);
  return {
    ink: of("--ink"),
    soft: of("--soft"),
    head: of("--grid-head"),
    green: of("--green"),
    onGreen: of("--on-green"),
  };
}

/** How the texts and the choices look. */
export function reportLooks(view: ReportView, chosen: Chosen, colors: ReportColors): DocumentOp[] {
  const { places, top } = view;
  const over = ([row, col, rows, columns]: Block, style: Style): DocumentOp =>
    styled(top + row, col, top + row + rows - 1, col + columns - 1, style);
  return [
    over(places.title, {
      font: {
        name: "Archivo Expanded",
        bold: true,
        size: points(sized(places.titleSize * titleScale())),
      },
      alignment: { wrapText: true, vertical: "center" },
    }),
    over(places.lead, {
      font: { size: points(sized(places.leadSize)), color: colors.soft },
      alignment: { wrapText: true, vertical: "top" },
    }),
    over(places.note, {
      font: { color: colors.soft },
      alignment: { wrapText: view.kind === "phone", vertical: "top" },
    }),
    ...labelCells(view).map(({ row, col }) =>
      styled(row, col, row, col, { font: { color: colors.soft } }),
    ),
    ...choiceCells(view).map(({ choice, row, col }) => {
      const is_chosen = chosen[choice.name] === choice.value;
      return styled(row, col, row, col, {
        alignment: { horizontal: "center", vertical: "center" },
        font: { bold: is_chosen, color: is_chosen ? colors.onGreen : colors.ink },
        fill: solid(is_chosen ? colors.green : colors.head),
      });
    }),
  ];
}
