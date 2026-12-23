/**
 * The Excel oracle workbook: every formula check of the compatibility test
 * set in one XLSX file, for desktop Excel to calculate and save.
 *
 * Sheetwrite writes the file through the XLSX export a user runs. Each check
 * has its own sheet (`Case0001` on) with its inputs and its formula in the
 * cells the check names, because checks such as `ROW(A2)=2` and
 * `CELL("address",B3)="$B$3"` depend on where their cells are. The first
 * sheet, `Checks`, lists each check: its ID, its sheet, its inputs, its
 * formula as text, the expectation Sheetwrite's generator wrote, and an
 * "Excel result" formula that reads the check's cell. The workbook is
 * exported from a snapshot, and then the results of its formulas are taken
 * out (`without_results`); the export asks Excel to calculate the whole
 * workbook when it opens (`fullCalcOnLoad`). Every result in the file Excel
 * saves is therefore Excel's own.
 *
 * A check of `SHEET` expects its sheet to be the first one, and only one
 * sheet can be, so each of those checks gets a workbook of its own
 * (`writePositionWorkbooks`) with its sheet first and `Checks` after it.
 *
 * `readExcelWorkbook` reads those results back as a capture artifact: the
 * results recorded from Excel. It finds each check by the ID and the
 * `checkSha256` the `Checks` sheet lists, so a file saved from an older test
 * set still records the checks that did not change. Each observation carries
 * that `checkSha256`, which binds it to its check once the capture is
 * committed to `scripts/conformance/captures`.
 */
import { cellA1, labelToCol } from "../../packages/core/src/a1.js";
import type { CellScalar, CellValue, Column } from "../../packages/core/src/types/cell.js";
import type {
  SheetSnapshot,
  SnapshotCell,
  WorkbookSnapshot,
} from "../../packages/core/src/types/document.js";
import { DEFAULT_XLSX_RESOURCE_LIMITS } from "../../packages/core/src/xlsx-resource-limits.js";
import { sheetwriteWorkbookBackend } from "../../packages/xlsx/src/workbook.js";
import { editParts } from "../../packages/xlsx/test/workbook-fixtures.js";
import { childOf, type FileCell, textOf, XlsxPackage } from "../excel-checks/ooxml.js";
import { runSheetwriteCase } from "./adapters/sheetwrite.js";
import { checkSha256 } from "./capture.js";
import { CLOSE_ULPS, compareResults, excelAgreement } from "./compare.js";
import { sha256Bytes } from "./normalize.js";
import { validateResult } from "./schema.js";
import type {
  CaptureArtifact,
  CaptureObservation,
  CellResult,
  ConformanceCase,
  ConformanceCorpus,
  ConformanceResult,
  ExcelAgreementCounts,
} from "./types.js";

export const EXCEL_WORKBOOK_NAME = "excel-formula-checks.xlsx";

const INDEX_SHEET = "Checks";
const INDEX_COLUMNS = [
  { header: "Check", width: 380 },
  { header: "Sheet", width: 80 },
  { header: "Inputs", width: 260 },
  { header: "Formula", width: 520 },
  { header: "Generated expectation", width: 170 },
  { header: "Excel result", width: 110 },
  { header: "Excel shows", width: 110 },
  { header: "Check SHA-256", width: 120 },
] as const;
const ID_COLUMN = 0;
const SHEET_COLUMN = 1;
const EXCEL_SHOWS_COLUMN = 6;
const CHECK_SHA256_COLUMN = 7;

/** Width of each column of a check's sheet, in CSS pixels. */
const CASE_COLUMN_WIDTH = 100;

/**
 * `SHEET` gives the position of a check's sheet, and the checks expect their
 * sheet to be the first one. Only one sheet can be, so each of these checks
 * gets a workbook of its own.
 */
const POSITION_DEPENDENT = /\bSHEET\(/u;

/** The formula checks the workbook holds, and the ones it leaves out. */
export interface ExcelWorkbookChecks {
  /** In sheet order: the first is on `Case0001`. */
  readonly cases: readonly ConformanceCase[];
  /** Checks whose result depends on their sheet's position (`SHEET`): one workbook each. */
  readonly positionDependent: readonly ConformanceCase[];
  /**
   * Checks whose formula Excel refuses at entry: Excel removes them from a
   * workbook it opens and repairs the file.
   */
  readonly refusedAtEntry: readonly ConformanceCase[];
}

/** The applicable formula checks; the checks marked not applicable test nothing. */
export function excelWorkbookChecks(corpus: ConformanceCorpus): ExcelWorkbookChecks {
  const formulas = corpus.cases.filter(
    (entry) => entry.kind === "formula" && entry.unsupported !== true,
  );
  const enterable = formulas.filter((entry) => entry.refusedAtEntry !== true);
  return {
    cases: enterable.filter((entry) => !POSITION_DEPENDENT.test(formula_of(entry))),
    positionDependent: enterable.filter((entry) => POSITION_DEPENDENT.test(formula_of(entry))),
    refusedAtEntry: formulas.filter((entry) => entry.refusedAtEntry === true),
  };
}

function formula_of(entry: ConformanceCase): string {
  if (entry.formula === undefined) throw new Error(`${entry.id}: formula check has no formula`);
  return entry.formula;
}

function target_of(entry: ConformanceCase): string {
  if (entry.target === undefined) throw new Error(`${entry.id}: formula check has no target cell`);
  return entry.target;
}

function case_sheet_name(index: number): string {
  return `Case${String(index + 1).padStart(4, "0")}`;
}

function cell_position(cell: string): { rowOffset: number; colOffset: number } {
  const match = /^([A-Z]+)([1-9][0-9]*)$/u.exec(cell);
  const [, letters, row] = match ?? [];
  if (letters === undefined || row === undefined) throw new Error(`Invalid A1 cell ${cell}`);
  return { rowOffset: Number(row) - 1, colOffset: labelToCol(letters) };
}

function general_columns(widths: readonly number[]): Column[] {
  return widths.map((width, index) => ({
    key: `c${index}`,
    header: "",
    width,
  }));
}

const HEXADECIMAL = 16;
/** Hex digits of a JSON `\u` escape. */
const ESCAPE_DIGITS = 4;

/**
 * Text as a JSON string with every character outside printable ASCII escaped,
 * so a figure space or a no-break space does not pass for a space.
 */
function quoted(text: string): string {
  return JSON.stringify(text).replace(
    /[^\x20-\x7e]/gu,
    (character) =>
      `\\u${character.charCodeAt(0).toString(HEXADECIMAL).padStart(ESCAPE_DIGITS, "0")}`,
  );
}

/** A result as a cell shows it, for the `Checks` sheet and the reader's report. */
export function resultText(result: ConformanceResult): string {
  switch (result.type) {
    case "number":
      return result.displayedText === undefined
        ? String(result.value)
        : `${result.value}, shown as ${quoted(result.displayedText)}`;
    case "string":
      return quoted(result.value);
    case "boolean":
      return result.value ? "TRUE" : "FALSE";
    case "error":
      return result.error;
    case "array":
      return `${result.rows}×${result.columns} ${JSON.stringify(result.value)}`;
    default:
      return result.type;
  }
}

function inputs_text(entry: ConformanceCase): string {
  return (entry.inputs ?? [])
    .map((input) => `${input.cell}: ${JSON.stringify(input.value)}`)
    .join("; ");
}

function case_sheet(entry: ConformanceCase, index: number, order: number): SheetSnapshot {
  const cells: SnapshotCell[] = (entry.inputs ?? []).map((input) => ({
    ...cell_position(input.cell),
    value: { kind: "literal", value: input.value },
  }));
  cells.push({
    ...cell_position(target_of(entry)),
    value: { kind: "formula", src: formula_of(entry) },
    ...(entry.numberFormat === undefined
      ? {}
      : { style: { numberFormat: { code: entry.numberFormat } } }),
  });
  cells.sort((left, right) => left.rowOffset - right.rowOffset || left.colOffset - right.colOffset);
  // Only the cells the check names; an Excel sheet has every row and column
  // anyway, and a small declared size keeps 2,000 sheets light to open.
  const rows = Math.max(...cells.map((cell) => cell.rowOffset)) + 1;
  const columns = Math.max(...cells.map((cell) => cell.colOffset)) + 1;
  return {
    id: `case-${index + 1}`,
    name: case_sheet_name(index),
    order,
    rowCount: rows,
    columns: general_columns(Array.from({ length: columns }, () => CASE_COLUMN_WIDTH)),
    cells: [{ startRow: 0, startCol: 0, rowCount: rows, colCount: columns, cells }],
  };
}

/** One row of the `Checks` sheet; its formulas read the check's cell on its sheet. */
function index_row(entry: ConformanceCase, index: number): (CellValue | null)[] {
  const at = `'${case_sheet_name(index)}'!${target_of(entry)}`;
  const text = (value: string): CellValue => ({ kind: "literal", value });
  return [
    text(entry.id),
    text(case_sheet_name(index)),
    text(inputs_text(entry)),
    text(formula_of(entry)),
    text(resultText(entry.expected)),
    { kind: "formula", src: `=${at}` },
    entry.numberFormat === undefined
      ? null
      : { kind: "formula", src: `=TEXT(${at},"${entry.numberFormat.replaceAll('"', '""')}")` },
    text(checkSha256(entry)),
  ];
}

function index_sheet(cases: readonly ConformanceCase[], order: number): SheetSnapshot {
  const headers = INDEX_COLUMNS.map((column): CellValue => ({
    kind: "literal",
    value: column.header,
  }));
  const rows = [headers, ...cases.map(index_row)];
  const cells = rows.flatMap((row, row_offset) =>
    row.flatMap((value, col_offset): SnapshotCell[] =>
      value === null ? [] : [{ rowOffset: row_offset, colOffset: col_offset, value }],
    ),
  );
  return {
    id: "checks",
    name: INDEX_SHEET,
    order,
    rowCount: rows.length,
    frozenRows: 1,
    columns: general_columns(INDEX_COLUMNS.map((column) => column.width)),
    cells: [
      { startRow: 0, startCol: 0, rowCount: rows.length, colCount: INDEX_COLUMNS.length, cells },
    ],
  };
}

/** The workbook's bytes, written by Sheetwrite's XLSX export. */
export function writeExcelWorkbook(corpus: ConformanceCorpus): Promise<Uint8Array> {
  const { cases } = excelWorkbookChecks(corpus);
  return workbook_bytes(cases, [
    index_sheet(cases, 0),
    ...cases.map((entry, index) => case_sheet(entry, index, index + 1)),
  ]);
}

/**
 * One workbook per check whose result depends on its sheet's position, with
 * the check's sheet first and `Checks` after it.
 */
export function writePositionWorkbooks(corpus: ConformanceCorpus): Promise<Uint8Array[]> {
  return Promise.all(
    excelWorkbookChecks(corpus).positionDependent.map((entry) =>
      workbook_bytes([entry], [case_sheet(entry, 0, 0), index_sheet([entry], 1)]),
    ),
  );
}

const CELL = /<c r="([A-Z]+)(\d+)"([^>]*?)(?:\/>|>(.*?)<\/c>)/gsu;
const FORMULA = /<f\b[^>]*?(?:\/>|>[^<]*<\/f>)/u;
const FILLED_AREA = /<f\b[^>]*\bref="([A-Z]+)(\d+):([A-Z]+)(\d+)"/gu;

/** A worksheet part whose formulas have no results, but 0 in the cells of `zeros`. */
function without_results(sheet: string, zeros: ReadonlySet<string>): string {
  const areas = [...sheet.matchAll(FILLED_AREA)].map(([, left, top, right, bottom]) => ({
    rows: [Number(top), Number(bottom)] as const,
    cols: [labelToCol(left ?? ""), labelToCol(right ?? "")] as const,
  }));
  return sheet.replace(CELL, (cell, label: string, row_text: string, attributes: string) => {
    const formula = FORMULA.exec(cell)?.[0];
    if (formula !== undefined) {
      const kept = attributes.replace(/ (?:t|vm)="[^"]*"/gu, "");
      const value = zeros.has(label + row_text) ? "<v>0</v>" : "";
      return `<c r="${label}${row_text}"${kept}>${formula}${value}</c>`;
    }
    const [row, col] = [Number(row_text), labelToCol(label)];
    const is_filled = areas.some(
      ({ rows, cols }) => row >= rows[0] && row <= rows[1] && col >= cols[0] && col <= cols[1],
    );
    return is_filled ? "" : cell;
  });
}

/** `sheets` written by Sheetwrite's XLSX export; `cases` are on `Case0001` on. */
async function workbook_bytes(
  cases: readonly ConformanceCase[],
  sheets: SheetSnapshot[],
): Promise<Uint8Array> {
  // The corpus validator allows one calculation setting for every check, and
  // iteration leaves formulas without a circular reference unchanged.
  const calculation = cases.find((entry) => entry.calculation)?.calculation;
  const snapshot: WorkbookSnapshot = {
    schemaVersion: 1,
    workbook: {
      activeSheet: "checks",
      ...(calculation ? { calculation: { ...calculation } } : {}),
    },
    sheets,
  };
  // A circular check's cell holds 0, the value Excel iterates from when the
  // formula is typed. Without a cached value Excel starts the iteration from
  // an empty text and shows #VALUE! (seen in Excel 16.0.20625).
  const zeros = new Map<string, ReadonlySet<string>>(
    cases.flatMap((entry, index) =>
      entry.calculation?.iterate === true
        ? [[`case-${index + 1}`, new Set([target_of(entry)])] as const]
        : [],
    ),
  );
  const written = await sheetwriteWorkbookBackend.toXlsxWorkbook(snapshot, {
    // One sheet per check is more than an interactive workbook needs; each
    // sheet adds one worksheet part to the package.
    resourceLimits: {
      maxSheets: sheets.length,
      maxArchiveEntries: DEFAULT_XLSX_RESOURCE_LIMITS.maxArchiveEntries + sheets.length,
    },
  });
  const file = new XlsxPackage(written);
  const edits = sheets.map(({ id, name }) => {
    const path = file.sheetPath(name);
    if (path === undefined) throw new Error(`The workbook has no sheet ${name}`);
    return [path, (xml: string) => without_results(xml, zeros.get(id) ?? new Set())] as const;
  });
  return editParts(written, Object.fromEntries(edits));
}

/** A cell value inside a spilled array, as the Office Script runner records it. */
function cached_scalar(cell: FileCell | undefined): CellScalar {
  if (cell === undefined || (cell.type === "n" && cell.value === "")) return null;
  if (cell.type === "b") return cell.value === "TRUE";
  if (cell.type === "n") return Number(cell.value);
  return cell.value;
}

function spill_result(cells: ReadonlyMap<string, FileCell>, area: string): ConformanceResult {
  const [first, last] = area.split(":");
  if (first === undefined || last === undefined) throw new Error(`Invalid spill range ${area}`);
  const start = cell_position(first);
  const end = cell_position(last);
  const rows = end.rowOffset - start.rowOffset + 1;
  const columns = end.colOffset - start.colOffset + 1;
  const value = Array.from({ length: rows }, (_, row) =>
    Array.from({ length: columns }, (_, col) =>
      cached_scalar(cells.get(cellA1(start.rowOffset + row, start.colOffset + col))),
    ),
  );
  return { type: "array", value, rows, columns };
}

/** The result Excel cached in a check's cell. */
function cached_result(cells: ReadonlyMap<string, FileCell>, where: string, target: string) {
  const cell = cells.get(target);
  if (cell?.formula === undefined) throw new Error(`${where} holds no formula`);
  if (cell.arrayRef?.includes(":")) return spill_result(cells, cell.arrayRef);
  switch (cell.type) {
    case "b":
      return { type: "boolean", value: cell.value === "TRUE" } satisfies CellResult;
    case "e":
      return { type: "error", error: cell.value } satisfies CellResult;
    case "s":
    case "str":
    case "inlineStr":
      return { type: "string", value: cell.value } satisfies CellResult;
    case "n":
      if (cell.value === "") {
        throw new Error(`${where} has no result: the file was saved before Excel calculated it`);
      }
      return { type: "number", value: Number(cell.value) } satisfies CellResult;
    default:
      throw new Error(`${where} holds a value of type ${cell.type}`);
  }
}

/** Excel's results from the file it saved, and the checks it could not record. */
export interface ExcelWorkbookCapture {
  readonly artifact: CaptureArtifact;
  /** Checks the file lists that the current test set no longer has, or has changed. */
  readonly stale: readonly string[];
  /**
   * Applicable checks of the current test set that the file does not hold;
   * the workbook of a position-dependent check holds only that check.
   */
  readonly missing: readonly ConformanceCase[];
  /** How the save time was found, when the document does not record it. */
  readonly saveTimeNote?: string;
}

function excel_version(saved: XlsxPackage): string {
  const properties = childOf(saved.xml("docProps/app.xml"), "Properties");
  const application = textOf(childOf(properties, "Application"));
  if (!application.includes("Excel")) {
    throw new Error(
      `The file was saved by ${application || "an unknown app"}, not Excel. Open ${EXCEL_WORKBOOK_NAME} in Excel, let it calculate, and save it.`,
    );
  }
  return `${application} ${textOf(childOf(properties, "AppVersion"))}`.trim();
}

/**
 * When Excel saved the file: the document's modified time, else the newest
 * time in the package's ZIP entries, which has no time zone.
 */
function saved_at(saved: XlsxPackage): { capturedAt: string; note?: string } {
  const modified = textOf(
    childOf(childOf(saved.xml("docProps/core.xml"), "coreProperties"), "modified"),
  );
  if (!Number.isNaN(Date.parse(modified))) return { capturedAt: new Date(modified).toISOString() };
  if (saved.newestEntryTime !== undefined) {
    const captured_at = new Date(saved.newestEntryTime).toISOString();
    return {
      capturedAt: captured_at,
      note: `docProps/core.xml has no modified time, so the save time is the newest time in the file's ZIP entries, ${captured_at}. ZIP times have no time zone: it is the saving computer's local time, read as UTC.`,
    };
  }
  throw new Error(
    "The file records no save time: docProps/core.xml has no modified time and its ZIP entries have none. Save it again from Excel's File › Save As.",
  );
}

/** Read the results Excel saved into a capture of `excel-desktop` observations. */
export function readExcelWorkbook(
  corpus: ConformanceCorpus,
  bytes: Uint8Array,
): ExcelWorkbookCapture {
  const saved = new XlsxPackage(bytes);
  const producer_version = excel_version(saved);
  const index = saved.cells(INDEX_SHEET);
  if (index.size === 0) throw new Error(`The file has no ${INDEX_SHEET} sheet`);
  const by_id = new Map(corpus.cases.map((entry) => [entry.id, entry]));
  const observations: CaptureObservation[] = [];
  const stale: string[] = [];
  const issues: string[] = [];
  for (let row = 1; index.has(cellA1(row, ID_COLUMN)); row++) {
    const listed = (col: number) => index.get(cellA1(row, col))?.value ?? "";
    const id = listed(ID_COLUMN);
    const entry = by_id.get(id);
    if (entry?.kind !== "formula" || listed(CHECK_SHA256_COLUMN) !== checkSha256(entry)) {
      stale.push(id);
      continue;
    }

    const sheet = listed(SHEET_COLUMN);
    const target = target_of(entry);
    const result: ConformanceResult = cached_result(
      saved.cells(sheet),
      `${sheet}!${target}`,
      target,
    );
    const shows = index.get(cellA1(row, EXCEL_SHOWS_COLUMN));
    if (shows !== undefined && result.type === "number") result.displayedText = shows.value;
    validateResult(result, `${id}.result`, issues);
    observations.push({ caseId: id, result, checkSha256: listed(CHECK_SHA256_COLUMN) });
  }
  if (issues.length > 0) throw new Error(issues.join("\n"));

  const recorded = new Set([...observations.map((observation) => observation.caseId), ...stale]);
  const { cases, positionDependent: position_dependent } = excelWorkbookChecks(corpus);
  const { capturedAt: captured_at, note } = saved_at(saved);
  return {
    artifact: {
      protocol: 1,
      producer: "excel-desktop",
      producerVersion: producer_version,
      capturedAt: captured_at,
      workbookSha256: sha256Bytes(bytes),
      observations,
    },
    stale,
    missing: [...cases, ...position_dependent].filter((entry) => !recorded.has(entry.id)),
    ...(note === undefined ? {} : { saveTimeNote: note }),
  };
}

/** One check whose Excel result differs from Sheetwrite's or from its expectation. */
export interface ExcelDifference {
  readonly entry: ConformanceCase;
  readonly excel: ConformanceResult;
  readonly sheetwrite: ConformanceResult;
  /** How Sheetwrite's result differs from Excel's; empty when they agree. */
  readonly fromSheetwrite: readonly string[];
  /** How the generated expectation differs from Excel's result; empty when they agree. */
  readonly fromExpectation: readonly string[];
}

/** The recorded Excel results against Sheetwrite's and the generated expectations. */
export interface ExcelComparison {
  readonly differences: readonly ExcelDifference[];
  /** Sheetwrite's results against Excel's bit for bit, whatever tolerance a check allows. */
  readonly agreement: ExcelAgreementCounts;
}

/** Compare each recorded Excel result with Sheetwrite's and with the generated expectation. */
export async function excelDifferences(
  corpus: ConformanceCorpus,
  artifact: CaptureArtifact,
): Promise<ExcelComparison> {
  const by_id = new Map(corpus.cases.map((entry) => [entry.id, entry]));
  const differences: ExcelDifference[] = [];
  const agreement: ExcelAgreementCounts = {
    identical: 0,
    close: 0,
    different: 0,
    closeUlps: CLOSE_ULPS,
  };
  for (const { caseId: case_id, result: excel } of artifact.observations) {
    const entry = by_id.get(case_id);
    if (entry === undefined) throw new Error(`${case_id}: not in the test set`);
    const sheetwrite = await runSheetwriteCase(entry);
    agreement[excelAgreement(excel, sheetwrite).kind] += 1;
    // Excel's result is the reference, within the tolerance the check allows.
    const reference =
      excel.type === "number" && entry.expected.type === "number" && entry.expected.tolerance
        ? { ...excel, tolerance: entry.expected.tolerance }
        : excel;
    const from_sheetwrite = compareResults(reference, sheetwrite);
    const from_expectation = compareResults(reference, entry.expected);
    if (from_sheetwrite.length > 0 || from_expectation.length > 0) {
      differences.push({
        entry,
        excel,
        sheetwrite,
        fromSheetwrite: from_sheetwrite,
        fromExpectation: from_expectation,
      });
    }
  }
  return { differences, agreement };
}
