import {
  type CellAddress,
  colToA1,
  type CellScalar,
  type DocumentOp,
  type ExternalLink,
  type ExternalLinkSheet,
  type Grid,
  type PivotDefinition,
  type Workbook,
} from "@sheetwrite/core";
import { externalLinksAddon, updateExternalLinks } from "@sheetwrite/core/external-links";

import { fitColumnsToHost, flashCells, openAtTopLeft } from "../lib/grid-view.js";
import type { LiveScenario } from "./live-scenario.js";
import { createListeners, mountShowcaseShell, requireApplied } from "./showcase-shell.js";

// The functions showcase: one sheet per function family that 0.7.0 adds to
// the full engine. Each sheet holds inputs in column B and, beside them, the
// function, its live result and its formula (read back with FORMULATEXT). A
// reader edits an input and every formula that reads it recalculates.

interface FamilyInput {
  readonly label: string;
  readonly value: CellScalar;
}

interface FamilyFormula {
  readonly name: string;
  /** Formula source; inputs are B2, B3, … in input order. */
  readonly src: string;
}

export interface FunctionFamily {
  readonly id: string;
  readonly label: string;
  /** One line on what the family is for. */
  readonly summary: string;
  readonly inputs: readonly FamilyInput[];
  readonly formulas: readonly FamilyFormula[];
}

export const FAMILIES = [
  {
    id: "engineering",
    label: "Engineering",
    summary: "Base conversion, bits, complex numbers, Bessel functions and units.",
    inputs: [
      { label: "Number", value: 2026 },
      { label: "Distance (km)", value: 42.195 },
      { label: "Complex", value: "3+4i" },
    ],
    formulas: [
      { name: "DEC2HEX", src: "=DEC2HEX(B2)" },
      { name: "DEC2BIN", src: "=DEC2BIN(MOD(B2,512))" },
      { name: "BITAND", src: "=BITAND(B2,255)" },
      { name: "CONVERT", src: '=CONVERT(B3,"km","mi")' },
      { name: "IMABS", src: "=IMABS(B4)" },
      { name: "IMPRODUCT", src: '=IMPRODUCT(B4,"1-2i")' },
      { name: "BESSELJ", src: "=BESSELJ(1.5,1)" },
      { name: "ERF", src: "=ERF(0.5)" },
    ],
  },
  {
    id: "financial",
    label: "Financial",
    summary: "Bond prices, yields and durations, Treasury bills and depreciation.",
    inputs: [
      { label: "Coupon rate", value: 0.045 },
      { label: "Yield", value: 0.05 },
      { label: "Asset cost", value: 12000 },
    ],
    formulas: [
      { name: "PRICE", src: "=PRICE(DATE(2026,11,6),DATE(2031,11,6),B2,B3,100,2)" },
      { name: "YIELD", src: "=YIELD(DATE(2026,11,6),DATE(2031,11,6),B2,98,100,2)" },
      { name: "DURATION", src: "=DURATION(DATE(2026,11,6),DATE(2031,11,6),B2,B3,2)" },
      { name: "COUPNUM", src: "=COUPNUM(DATE(2026,11,6),DATE(2031,11,6),2)" },
      { name: "TBILLPRICE", src: "=TBILLPRICE(DATE(2026,11,6),DATE(2027,5,6),B3)" },
      { name: "VDB", src: "=VDB(B4,1000,5,0,1)" },
      { name: "DOLLARDE", src: "=DOLLARDE(1.02,16)" },
    ],
  },
  {
    id: "statistics",
    label: "Statistics",
    summary: "The Excel 2007 names older workbooks use, and new distributions.",
    inputs: [
      { label: "Sample 1", value: 12 },
      { label: "Sample 2", value: 15 },
      { label: "Sample 3", value: 9 },
      { label: "Sample 4", value: 21 },
      { label: "Sample 5", value: 17 },
      { label: "Sample 6", value: 14 },
    ],
    formulas: [
      { name: "STDEV", src: "=STDEV(B2:B7)" },
      { name: "NORMDIST", src: "=NORMDIST(B5,AVERAGE(B2:B7),STDEV(B2:B7),TRUE)" },
      { name: "TTEST", src: "=TTEST(B2:B4,B5:B7,2,2)" },
      { name: "AVERAGEA", src: "=AVERAGEA(B2:B7)" },
      { name: "BINOM.DIST.RANGE", src: "=BINOM.DIST.RANGE(60,0.75,48)" },
      { name: "HYPGEOM.DIST", src: "=HYPGEOM.DIST(1,4,8,20,TRUE)" },
    ],
  },
  {
    id: "information",
    label: "Information",
    summary: "Ask about values, errors, references and the workbook.",
    inputs: [
      { label: "Value", value: 7 },
      { label: "Text", value: "Q4" },
    ],
    formulas: [
      { name: "ISEVEN", src: "=ISEVEN(B2)" },
      { name: "ISODD", src: "=ISODD(B2)" },
      { name: "ISNONTEXT", src: "=ISNONTEXT(B3)" },
      { name: "ISREF", src: "=ISREF(B2)" },
      { name: "ERROR.TYPE", src: "=ERROR.TYPE(B2/0)" },
      { name: "SHEET", src: "=SHEET()" },
      { name: "SHEETS", src: "=SHEETS()" },
    ],
  },
  {
    id: "math-text",
    label: "Math & text",
    summary: "Trigonometry, number bases, Roman numerals, bytes and Thai baht text.",
    inputs: [
      { label: "Number", value: 2026 },
      { label: "Angle (degrees)", value: 30 },
      { label: "Text", value: "Sheetwrite" },
    ],
    formulas: [
      { name: "ROMAN", src: "=ROMAN(B2)" },
      { name: "ARABIC", src: "=ARABIC(ROMAN(B2))" },
      { name: "BASE", src: "=BASE(B2,36)" },
      { name: "COT", src: "=COT(RADIANS(B3))" },
      { name: "CEILING.PRECISE", src: "=CEILING.PRECISE(B2,25)" },
      { name: "LENB", src: "=LENB(B4)" },
      { name: "BAHTTEXT", src: "=BAHTTEXT(B2)" },
    ],
  },
  {
    id: "lookup",
    label: "Lookup",
    summary: "LOOKUP over a sorted list, TRIMRANGE without trailing blanks, and GETPIVOTDATA.",
    inputs: [
      { label: "Find score", value: 74 },
      { label: "Score 1", value: 0 },
      { label: "Score 2", value: 60 },
      { label: "Score 3", value: 70 },
      { label: "Score 4", value: 80 },
      { label: "Score 5", value: 90 },
    ],
    formulas: [
      { name: "LOOKUP", src: '=LOOKUP(B2,B3:B7,{"E";"D";"C";"B";"A"})' },
      { name: "TRIMRANGE", src: "=ROWS(TRIMRANGE(B2:B20))" },
      { name: "GETPIVOTDATA", src: '=GETPIVOTDATA("Revenue",$K$1,"Region","EMEA")' },
    ],
  },
  {
    id: "regex",
    label: "Regex",
    summary: "Test, extract and replace with regular expressions.",
    inputs: [{ label: "Order", value: "ORD-2026-0417 shipped" }],
    formulas: [
      { name: "REGEXTEST", src: '=REGEXTEST(B2,"^ORD-\\d{4}-\\d+")' },
      { name: "REGEXEXTRACT", src: '=REGEXEXTRACT(B2,"\\d{4}-\\d+")' },
      { name: "REGEXREPLACE", src: '=REGEXREPLACE(B2,"\\d","#")' },
    ],
  },
  {
    id: "links",
    label: "Links",
    summary:
      "References to other workbooks read the values saved for their link; Update Values asks the host for new ones.",
    inputs: [{ label: "Linked workbook", value: "Budget.xlsx" }],
    formulas: [
      { name: "Cell", src: "=[Budget.xlsx]Annual!C10" },
      { name: "Range", src: "=SUM([Budget.xlsx]Annual!C10:C25)" },
      { name: "Quoted", src: "='[Budget 2024.xlsx]Annual Plan'!C10" },
    ],
  },
] as const satisfies readonly FunctionFamily[];

export type FamilyId = (typeof FAMILIES)[number]["id"];

/** Every function the sheets show, for the page facts. */
export const FUNCTION_NAMES: readonly string[] = FAMILIES.flatMap((family) =>
  family.formulas.map((formula) => formula.name),
).filter((name) => /^[A-Z][A-Z0-9.]+$/.test(name));

const INPUT_COL = 1;
/** The family's first input, B2: the cell a reader edits. */
const first_input = (sheet: string): CellAddress => ({ sheet, row: 1, col: INPUT_COL });
const NAME_COL = 3;
const RESULT_COL = 4;
const FORMULA_TEXT_COL = 5;
/** The Lookup sheet's small region table and the pivot GETPIVOTDATA reads. */
const PIVOT_SOURCE_COL = 7;
const PIVOT_ANCHOR_COL = 10;
const PIVOT_REGIONS = [
  ["Americas", 41200],
  ["EMEA", 35600],
  ["APAC", 28900],
  ["EMEA", 12300],
] as const;

/**
 * The two workbooks the Links sheet references, as the host's file store
 * holds them. The page opens with these values saved in the links, and
 * Update Values reads them again, so a changed C10 reaches the formulas.
 */
const LINKED_BOOKS = [
  {
    book: "Budget.xlsx",
    sheet: "Annual",
    // Annual!C10:C25, one value per row.
    values: [
      41200, 38600, 44100, 39800, 42500, 40300, 45900, 43700, 39100, 41800, 46200, 44400, 40700,
      42900, 47300, 45100,
    ],
  },
  { book: "Budget 2024.xlsx", sheet: "Annual Plan", values: [39500] },
] as const;
/** C10, the first linked cell: zero-based row 9, column 2. */
const LINKED_FIRST_ROW = 9;
const LINKED_COL = 2;

/** One linked workbook's sheet, with `first` as its C10. */
function linked_sheet(book: (typeof LINKED_BOOKS)[number], first: number): ExternalLinkSheet {
  return {
    name: book.sheet,
    cells: book.values.map((value, index) => ({
      row: LINKED_FIRST_ROW + index,
      col: LINKED_COL,
      value: index === 0 ? first : value,
    })),
  };
}

function external_links(): ExternalLink[] {
  return LINKED_BOOKS.map((book) => ({
    book: book.book,
    target: book.book,
    sheets: [linked_sheet(book, book.values[0])],
  }));
}

const literal = (sheet: string, row: number, col: number, value: CellScalar): DocumentOp => ({
  op: "set",
  addr: { sheet, row, col },
  value: { kind: "literal", value },
});
const formula = (sheet: string, row: number, col: number, src: string): DocumentOp => ({
  op: "set",
  addr: { sheet, row, col },
  value: { kind: "formula", src },
});

function family_operations(family: FunctionFamily): DocumentOp[] {
  const sheet = family.id;
  const operations: DocumentOp[] = [
    ...["Input", "Value", "", "Function", "Result", "Formula"].map((header, col) =>
      literal(sheet, 0, col, header),
    ),
  ];
  family.inputs.forEach((input, index) => {
    operations.push(
      literal(sheet, index + 1, 0, input.label),
      literal(sheet, index + 1, INPUT_COL, input.value),
    );
  });
  family.formulas.forEach((entry, index) => {
    const row = index + 1;
    const result_cell = `${colToA1(RESULT_COL)}${row + 1}`;
    operations.push(
      literal(sheet, row, NAME_COL, entry.name),
      formula(sheet, row, FORMULA_TEXT_COL, `=FORMULATEXT(${result_cell})`),
      formula(sheet, row, RESULT_COL, entry.src),
    );
  });
  if (family.id === "lookup") {
    operations.push(
      literal(sheet, 0, PIVOT_SOURCE_COL, "Region"),
      literal(sheet, 0, PIVOT_SOURCE_COL + 1, "Revenue"),
      ...PIVOT_REGIONS.flatMap(([region, revenue], index) => [
        literal(sheet, index + 1, PIVOT_SOURCE_COL, region),
        literal(sheet, index + 1, PIVOT_SOURCE_COL + 1, revenue),
      ]),
    );
  }
  return operations;
}

function lookup_pivot(): PivotDefinition {
  return {
    id: "revenue-by-region",
    name: "Revenue by region",
    source: {
      range: {
        sheet: "lookup",
        start: { row: 0, col: PIVOT_SOURCE_COL },
        end: { row: PIVOT_REGIONS.length, col: PIVOT_SOURCE_COL + 1 },
      },
    },
    anchor: { row: 0, col: PIVOT_ANCHOR_COL },
    rows: [0],
    columns: [],
    values: [{ field: 1, aggregation: "SUM", name: "Revenue" }],
  };
}

/** One sheet per family, its columns fitted to `host_width`, with the Links sheet's saved values. */
function functions_workbook(host_width: number): Workbook {
  const widths = [128, 152, 24, 136, 152, 296, 24, 96, 96, 24, 112, 112];
  const workbook: Workbook = {
    activeSheet: FAMILIES[0].id,
    sheets: FAMILIES.map((family) => ({
      id: family.id,
      name: family.label,
      rowCount: 24,
      columns: widths.map((width, index) => ({
        key: `c${index}`,
        header: colToA1(index),
        width,
        type: "text" as const,
      })),
    })),
    externalLinks: external_links(),
  };
  for (const sheet of workbook.sheets) fitColumnsToHost(sheet.columns, host_width, sheet.rowCount);
  return workbook;
}

export interface FunctionResult {
  readonly name: string;
  readonly formula: string;
  readonly value: string;
}

export interface FunctionsSnapshot {
  readonly family: FamilyId;
  readonly results: readonly FunctionResult[];
  /** C10 of Budget.xlsx as the host's file store holds it now. */
  readonly linkedValue: number;
}

export interface FunctionsScenario extends LiveScenario<FunctionsSnapshot> {
  showFamily(id: FamilyId): void;
  /** Set the first input of the shown family, as typing into B2 would. */
  setFirstInput(value: CellScalar): void;
  /**
   * Change C10 of the linked Budget.xlsx in the host's file store, then
   * update the links' values, as Excel's Update Values does.
   */
  updateLinkedValue(value: number): Promise<void>;
}

const display = (value: CellScalar): string => {
  if (typeof value === "boolean") return value ? "TRUE" : "FALSE";
  if (typeof value !== "number") return String(value ?? "");
  return Number.isInteger(value)
    ? value.toLocaleString("en")
    : value.toLocaleString("en", { maximumSignificantDigits: 10 });
};

/** Mount one sheet per function family on the full engine. */
export function createFunctionsScenario(host: HTMLElement): FunctionsScenario {
  const controller = new AbortController();
  const listeners = createListeners();
  let grid: Grid | null = null;
  let dispose = () => {};
  let linked_value: number = LINKED_BOOKS[0].values[0];

  // The host's file store: what each linked workbook holds now.
  const resolve = async ({ book }: { readonly book: string }) => {
    const index = LINKED_BOOKS.findIndex(
      (candidate) => candidate.book.toLowerCase() === book.toLowerCase(),
    );
    const found = LINKED_BOOKS[index];
    if (!found) return null;
    return [linked_sheet(found, index === 0 ? linked_value : found.values[0])];
  };

  const ready = (async () => {
    const shell = await mountShowcaseShell(
      host,
      // Letter headers without filler columns: the grid ends with each family's columns.
      // Data › Queries & Connections › Edit Links › Update Values uses the same resolver.
      {
        workbook: functions_workbook(host.clientWidth),
        presentation: "data-grid",
        addons: { externalLinks: { resolve } },
      },
      controller.signal,
      [externalLinksAddon()],
    );
    if (!shell) return;
    grid = shell.grid;
    requireApplied(
      grid.applyRemoteOperations(FAMILIES.flatMap(family_operations)),
      "The function sheets",
    );
    requireApplied(grid.setPivot(lookup_pivot(), "lookup"), "The lookup pivot");
    const stop_changes = grid.on("change", () => listeners.notify());
    // Following the active sheet, so a sheet tab picks the family too.
    const stop_sheets = grid.on("active-sheet", () => listeners.notify());
    // The first input is selected, so the name box and formula bar show what a reader edits.
    openAtTopLeft(grid, first_input(grid.getActiveSheet()));
    dispose = () => {
      stop_changes();
      stop_sheets();
      shell.dispose();
    };
  })();

  const require_grid = (): Grid => {
    if (!grid) throw new Error("The function sheets are still loading");
    return grid;
  };

  return {
    ready,
    subscribe: listeners.subscribe,
    snapshot() {
      const current = grid;
      const active = current?.getActiveSheet();
      const family = FAMILIES.find((candidate) => candidate.id === active) ?? FAMILIES[0];
      return {
        family: family.id,
        results: family.formulas.map((entry, index) => ({
          name: entry.name,
          formula: entry.src,
          value: current
            ? display(
                current.store.getCell({ sheet: family.id, row: index + 1, col: RESULT_COL })
                  .resolved,
              )
            : "",
        })),
        linkedValue: linked_value,
      };
    },
    showFamily(id) {
      const current = require_grid();
      current.setActiveSheet(id);
      openAtTopLeft(current, first_input(id));
      listeners.notify();
    },
    setFirstInput(value) {
      const current = require_grid();
      const sheet = current.getActiveSheet();
      requireApplied(
        current.applyTransaction({ patches: [literal(sheet, 1, INPUT_COL, value)] }),
        "The input",
      );
      const family = FAMILIES.find((candidate) => candidate.id === sheet) ?? FAMILIES[0];
      flashCells(current, [
        { sheet, start: { row: 1, col: INPUT_COL }, end: { row: 1, col: INPUT_COL } },
        {
          sheet,
          start: { row: 1, col: RESULT_COL },
          end: { row: family.formulas.length, col: RESULT_COL },
        },
      ]);
    },
    async updateLinkedValue(value) {
      const current = require_grid();
      linked_value = value;
      const [update] = await updateExternalLinks(current, resolve, [LINKED_BOOKS[0].book]);
      if (update?.status !== "updated") {
        throw new Error(
          `Update Values left ${LINKED_BOOKS[0].book} ${update?.status ?? "unchanged"}`,
        );
      }
      const links = FAMILIES.find((family) => family.id === "links");
      flashCells(current, [
        {
          sheet: "links",
          start: { row: 1, col: RESULT_COL },
          end: { row: links?.formulas.length ?? 1, col: RESULT_COL },
        },
      ]);
      listeners.notify();
    },
    dispose() {
      controller.abort();
      dispose();
      grid = null;
    },
  };
}
