import type { Style, Grid, Range, WorkbookSnapshot, XlsxWorkbookWarning } from "@sheetwrite/core";
import { fromXlsxWorkbook, initSheetwrite, toXlsxWorkbook } from "@sheetwrite/core";
import { xlsxAddon } from "@sheetwrite/xlsx";

export const FORMATTING_SHEET = "budget";
/** Excel's default code for each Format Cells category (en-US). */
export const FORMAT_OPTIONS = [
  { label: "General", code: "General" },
  { label: "Number", code: "0.00" },
  { label: "Currency", code: "$#,##0.00" },
  { label: "Accounting", code: '_($* #,##0.00_);_($* (#,##0.00);_($* "-"??_);_(@_)' },
  { label: "Percentage", code: "0.00%" },
  { label: "Date", code: "m/d/yyyy" },
  { label: "Scientific", code: "0.00E+00" },
] as const;

export const FORMATTING_TARGET: Range = {
  sheet: FORMATTING_SHEET,
  start: { row: 2, col: 1 },
  end: { row: 2, col: 2 },
};
/** The revenue pair's font when the page opens, so the font step starts from a named family. */
export const TARGET_FONT = "Arial";

const INK = "#17362B";
const FILL = "#DDF2E7";
const LINE = "#719889";
const OUTLINE: Style = {
  borders: {
    left: { style: "dashed", color: LINE },
    right: { style: "dotted", color: LINE },
    top: { style: "medium", color: LINE },
    bottom: { style: "medium", color: LINE },
  },
};
/** What the try bar's first step gives the revenue pair: weight, a fill and the outline. */
export const EMPHASIS: Style = {
  font: { bold: true, color: INK },
  fill: { solid: FILL },
  ...OUTLINE,
};

function cell(row_offset: number, col_offset: number, value: string | number, style?: Style) {
  return {
    rowOffset: row_offset,
    colOffset: col_offset,
    value: { kind: "literal", value } as const,
    ...(style ? { style } : {}),
  };
}

/** A compact operating budget with a mixed-format assumptions column beside the ledger. */
export function createFormattingSnapshot(): WorkbookSnapshot {
  const budget = [
    ["Subscription revenue", 84250, 89500, "Annual renewals + expansion"],
    ["Services revenue", 18500, 17000, "Consulting and onboarding"],
    ["Cloud infrastructure", -12600, -14150, "Capacity reserved for the launch"],
    ["People & benefits", -46500, -45900, "Eight-person product team"],
    ["Sales & marketing", -8200, -9350, "Campaign spend above plan"],
    ["Office & operations", -4200, -3950, "Includes insurance and equipment"],
    ["Legacy agency retainer", -2400, 0, "Retired: brought in-house"],
  ] as const;
  const mixed: Record<(typeof FORMAT_OPTIONS)[number]["label"], number> = {
    General: 84250.125,
    Number: 84250.125,
    Currency: 84250.125,
    Accounting: -2400,
    Percentage: 0.125,
    Date: 46023,
    Scientific: 1250000,
  };

  return {
    schemaVersion: 1,
    workbook: { activeSheet: FORMATTING_SHEET, plainStyle: {} },
    sheets: [
      {
        id: FORMATTING_SHEET,
        name: "Q1 operating budget",
        order: 0,
        rowCount: 15,
        frozenRows: 2,
        columns: [
          { key: "line", header: "Budget line", width: 235 },
          { key: "plan", header: "Plan", width: 135, numberFormat: "$#,##0.00" },
          {
            key: "actual",
            header: "Actual",
            width: 135,
            numberFormat: "$#,##0.00",
          },
          {
            key: "variance",
            header: "Variance",
            width: 125,
            numberFormat: "$#,##0.00",
          },
          { key: "notes", header: "Planning notes", width: 215 },
          { key: "format", header: "Format", width: 125 },
          {
            key: "sample",
            header: "Mixed formats",
            width: 175,
            numberFormat: "$#,##0.00",
          },
        ],
        conditionalFormats: [
          {
            range: { sheet: FORMATTING_SHEET, start: { row: 2, col: 3 }, end: { row: 8, col: 3 } },
            when: { kind: "lessThan", value: 0 },
            style: { font: { color: "#801F35", bold: true }, fill: { solid: "#FBE1E4" } },
          },
        ],
        cells: [
          {
            startRow: 0,
            startCol: 0,
            rowCount: 15,
            colCount: 7,
            cells: [
              cell(0, 0, "NORTHSTAR / FY26", {
                font: { name: "Georgia", size: 14.25, bold: true },
              }),
              cell(0, 4, "Q1 operating budget", {
                font: { italic: true },
                alignment: { horizontal: "right" },
              }),
              ...[
                "Budget line",
                "Plan",
                "Actual",
                "Δ vs plan",
                "Planning notes",
                "Format",
                "Same column",
              ].map((text, col) =>
                cell(1, col, text, {
                  font: { color: INK, bold: true },
                  fill: { solid: FILL },
                  borders: { bottom: { style: "medium", color: LINE } },
                }),
              ),
              ...budget.flatMap(([label, plan, actual, note], index) => {
                const row = index + 2;
                return [
                  cell(
                    row,
                    0,
                    label,
                    index === 6
                      ? { font: { strikethrough: true } }
                      : { font: { name: index % 2 ? "Arial" : "Georgia" } },
                  ),
                  cell(row, 1, plan, index === 0 ? { font: { name: TARGET_FONT } } : undefined),
                  cell(row, 2, actual, index === 0 ? { font: { name: TARGET_FONT } } : undefined),
                  {
                    rowOffset: row,
                    colOffset: 3,
                    value: { kind: "formula", src: `=C${row + 1}-B${row + 1}` } as const,
                  },
                  // Top-aligned, so wrapped notes of different lengths start level.
                  cell(row, 4, note, {
                    font: { italic: index === 6 },
                    alignment: { vertical: "top", wrapText: true },
                  }),
                ];
              }),
              ...FORMAT_OPTIONS.flatMap((format, index) => [
                cell(index + 2, 5, format.label, {
                  font: { size: 9 },
                  alignment: { horizontal: "left" },
                }),
                cell(index + 2, 6, mixed[format.label], {
                  numberFormat: { code: format.code },
                  font: { name: "Courier New" },
                  alignment: { horizontal: "right" },
                }),
              ]),
              cell(10, 0, "Operating profit", {
                font: { size: 12, bold: true, underline: "single" },
              }),
              ...[1, 2, 3].map((col) => ({
                rowOffset: 10,
                colOffset: col,
                value: {
                  kind: "formula",
                  src: `=SUM(${String.fromCharCode(65 + col)}3:${String.fromCharCode(65 + col)}9)`,
                } as const,
                style: {
                  ...OUTLINE,
                  font: { bold: true, color: INK },
                  fill: { solid: FILL },
                  alignment: { vertical: "center" as const },
                },
              })),
              cell(12, 0, "Review status", { font: { bold: true } }),
              cell(12, 1, "APPROVED", {
                font: { size: 9, underline: "single" },
                alignment: { horizontal: "center" },
              }),
              cell(13, 0, "Theme font fallback", {
                font: { name: "Northstar Unavailable Font", italic: true },
              }),
              cell(13, 4, "Missing families fall back to the grid theme font.", {
                alignment: { wrapText: true },
              }),
              cell(14, 5, "Column default", { font: { size: 9 } }),
              cell(14, 6, 84250.125),
            ],
          },
        ],
      },
    ],
  };
}

function subset_matches(expected: unknown, actual: unknown): boolean {
  if (typeof expected !== "object" || expected === null) return expected === actual;
  if (typeof actual !== "object" || actual === null) return false;

  return Object.entries(expected).every(([key, value]) =>
    subset_matches(value, Reflect.get(actual, key)),
  );
}

/** XLSX may move column defaults onto cells, so this compares what each cell shows. */
function styles_by_cell(snapshot: WorkbookSnapshot): Map<string, Style> {
  const result = new Map<string, Style>();
  for (const sheet of snapshot.sheets) {
    for (const block of sheet.cells) {
      for (const entry of block.cells) {
        const col = block.startCol + entry.colOffset;
        const column = sheet.columns[col];
        // A format of its own is whole: without a number format, the cell shows General.
        const style: Style = entry.style ?? {
          ...column?.cellStyle,
          ...(column?.numberFormat ? { numberFormat: { code: column.numberFormat } } : {}),
        };
        result.set(`${sheet.name}!${block.startRow + entry.rowOffset}:${col}`, {
          ...style,
          numberFormat: style.numberFormat ?? { code: "General" },
        });
      }
    }
  }

  return result;
}

/** Compare the actual edited workbook, not a reset seed, against the decoded XLSX bytes. */
export async function roundTripFormatting(grid: Pick<Grid, "exportSnapshot">) {
  await initSheetwrite({ addons: [xlsxAddon()] });
  const source = grid.exportSnapshot();
  const warnings: XlsxWorkbookWarning[] = [];
  const bytes = await toXlsxWorkbook(source, { onWarning: (warning) => warnings.push(warning) });
  const snapshot = await fromXlsxWorkbook(bytes, {
    onWarning: (warning) => warnings.push(warning),
  });
  const imported = styles_by_cell(snapshot);
  const expected = styles_by_cell(source);
  const differences: string[] = [];
  for (const [address, style] of expected) {
    if (!subset_matches(style, imported.get(address))) differences.push(address);
  }
  for (const sheet of source.sheets) {
    const after = snapshot.sheets.find((candidate) => candidate.name === sheet.name);
    if (!subset_matches(sheet.conditionalFormats ?? [], after?.conditionalFormats ?? []))
      differences.push(`${sheet.name}!conditional formats`);
  }

  return {
    snapshot,
    byteLength: bytes.byteLength,
    checkedCells: expected.size,
    differences,
    warnings,
  };
}
