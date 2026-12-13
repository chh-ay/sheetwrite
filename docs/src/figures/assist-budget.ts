import type { DocumentOp, Workbook } from "@sheetwrite/core";

// The workbook the recorded formula assist demo types into (assist-stage.ts):
// a six-month budget with row totals, shares and column totals, and a Rates
// sheet to look prices up in. The recording fills the empty totals and shares.

const BUDGET_SHEET = "budget";
const RATES_SHEET = "rates";

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun"] as const;
const DEPARTMENTS = [
  "Sales",
  "Marketing",
  "Support",
  "Engineering",
  "Finance",
  "Legal",
  "Operations",
  "People",
  "Facilities",
  "Research",
] as const;

/** Columns: Department, the six months, Total, Share, Notes. */
const TOTAL_COL = 1 + MONTHS.length;
const SHARE_COL = TOTAL_COL + 1;
/** 0-based rows: the header, one row per department, a blank row, then the totals row. */
const FIRST_ROW = 1;
const LAST_ROW = FIRST_ROW + DEPARTMENTS.length - 1;
const TOTALS_ROW = LAST_ROW + 2;

/** The cells the recording types: two row totals, two shares and a month total. */
const OPEN_CELLS = [
  { row: FIRST_ROW + 4, col: TOTAL_COL },
  { row: FIRST_ROW + 4, col: SHARE_COL },
  { row: TOTALS_ROW, col: 3 },
  { row: FIRST_ROW + 7, col: TOTAL_COL },
  { row: FIRST_ROW + 7, col: SHARE_COL },
] as const;

/** The 1-based row of a 0-based one, as formulas write it. */
const line = (row: number): number => row + 1;
const letter = (col: number): string => String.fromCharCode(65 + col);

/** The budget's sheets. */
export function budgetWorkbook(): Workbook {
  const money = { type: "number", numberFormat: "$#,##0" } as const;
  return {
    activeSheet: BUDGET_SHEET,
    sheets: [
      {
        id: BUDGET_SHEET,
        name: "Budget",
        rowCount: TOTALS_ROW + 6,
        columns: [
          { key: "department", header: "A", width: 120, type: "text" },
          ...MONTHS.map((month) => ({
            key: month.toLowerCase(),
            header: month,
            width: 84,
            ...money,
          })),
          { key: "total", header: "Total", width: 96, ...money },
          { key: "share", header: "Share", width: 80, type: "number", numberFormat: "0.0%" },
          { key: "notes", header: "Notes", width: 160, type: "text" },
        ],
      },
      {
        id: RATES_SHEET,
        name: "Rates",
        rowCount: DEPARTMENTS.length + 1,
        columns: [
          { key: "department", header: "A", width: 120, type: "text" },
          { key: "rate", header: "B", width: 96, type: "number", numberFormat: "0.0%" },
        ],
      },
    ],
  };
}

/** The budget's values and formulas, with the cells the recording types left empty. */
export function budgetOperations(): DocumentOp[] {
  const operations: DocumentOp[] = [];
  const put = (sheet: string, row: number, col: number, value: string | number): void => {
    const recorded = OPEN_CELLS.some((cell) => cell.row === row && cell.col === col);
    if (recorded && sheet === BUDGET_SHEET) return;
    const cell =
      typeof value === "string" && value.startsWith("=")
        ? { kind: "formula" as const, src: value }
        : { kind: "literal" as const, value };
    operations.push({ op: "set", addr: { sheet, row, col }, value: cell });
  };

  put(BUDGET_SHEET, 0, 0, "Department");
  MONTHS.forEach((month, index) => put(BUDGET_SHEET, 0, 1 + index, month));
  put(BUDGET_SHEET, 0, TOTAL_COL, "Total");
  put(BUDGET_SHEET, 0, SHARE_COL, "Share");
  const totals_line = line(TOTALS_ROW);
  DEPARTMENTS.forEach((department, index) => {
    const row = FIRST_ROW + index;
    put(BUDGET_SHEET, row, 0, department);
    MONTHS.forEach((_, month) => {
      put(BUDGET_SHEET, row, 1 + month, 4_000 + ((index * 1_733 + month * 911) % 9_000));
    });
    put(BUDGET_SHEET, row, TOTAL_COL, `=SUM(B${line(row)}:${letter(TOTAL_COL - 1)}${line(row)})`);
    put(
      BUDGET_SHEET,
      row,
      SHARE_COL,
      `=${letter(TOTAL_COL)}${line(row)}/${letter(TOTAL_COL)}$${totals_line}`,
    );
    put(RATES_SHEET, index, 0, department);
    put(RATES_SHEET, index, 1, 0.02 + (index % 5) * 0.01);
  });
  put(BUDGET_SHEET, TOTALS_ROW, 0, "Total");
  for (let col = 1; col <= TOTAL_COL; col++) {
    put(
      BUDGET_SHEET,
      TOTALS_ROW,
      col,
      `=SUM(${letter(col)}${line(FIRST_ROW)}:${letter(col)}${line(LAST_ROW)})`,
    );
  }
  return operations;
}
