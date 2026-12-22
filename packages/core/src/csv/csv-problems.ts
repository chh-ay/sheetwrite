import { cellA1, colToA1 } from "../a1.js";
import { referenceSheetName } from "../sheet-reference.js";
import type { CsvColumn, CsvReadReport } from "../types/csv.js";
import type { Problem, ProblemCode } from "../types/problem.js";
import type { Occurrences } from "./csv-numbers.js";

const TYPE_NAMES = { text: "text", number: "numbers", date: "dates", boolean: "TRUE or FALSE" };

const READ_PROBLEMS: readonly (Pick<Problem, "severity" | "message" | "hint"> & {
  code: ProblemCode;
})[] = [
  {
    code: "invalid-character",
    severity: "warning",
    message: "The file has bytes that are no character in its encoding; they became �.",
    hint: "Read the file again with the `encoding` it was written in.",
  },
  {
    code: "text-after-quote",
    severity: "warning",
    message: "Text comes after a field's closing quote; the field keeps it.",
    hint: "Check these cells: a quote inside a field must be written twice.",
  },
  {
    code: "unclosed-quote",
    severity: "warning",
    message: "A quote is never closed, so its field holds the rest of the file.",
    hint: 'Close the quote in the file, or write a quote that is text as `""`.',
  },
  {
    code: "uneven-row",
    severity: "info",
    message: "Rows have more or fewer fields than the first one.",
    hint: "Check these rows if every row should have the same columns.",
  },
  {
    code: "long-text",
    severity: "info",
    message: "Texts are longer than the 32,767 characters that a cell in Excel holds.",
    hint: "The cells hold the whole text; shorten it before you export the sheet to Excel.",
  },
  {
    code: "binary-data",
    severity: "warning",
    message: "The file has zero bytes, which text doesn't have. It may not be a CSV file.",
    hint: "Check that this is the right file, or set the `encoding` it was written in.",
  },
];

/** Names the cell at a place of the file; `undefined` for a place that is no cell. */
export type NameCell = (row: number, column: number) => string | undefined;

/** Names cells of `sheet`, which lacks the columns `skipped` of its file. */
export function namesCells(sheet: string, skipped: readonly boolean[] = []): NameCell {
  return (row, column) => {
    const left_out = skipped.slice(0, column).filter(Boolean).length;
    return `${referenceSheetName(sheet)}!${cellA1(row, column - left_out)}`;
  };
}

function problem(
  parts: Pick<Problem, "code" | "severity" | "message" | "hint">,
  found: Occurrences,
  name_cell: NameCell,
): Problem {
  const places = found.places.flatMap(({ row, column }) => name_cell(row, column) ?? []);
  const at = places[0];
  return {
    ...parts,
    ...(at === undefined ? {} : { at }),
    ...(found.count > 1 ? { count: found.count, places } : {}),
  };
}

/** What `found` says about the file, in the order of the engine's `problems`. */
export function readProblems(found: readonly Occurrences[], nameCell: NameCell): Problem[] {
  return READ_PROBLEMS.flatMap((parts, index) => {
    const occurrences = found[index];
    return occurrences && occurrences.count > 0 ? [problem(parts, occurrences, nameCell)] : [];
  });
}

/** The file has rows after the sheet's `rows`, which `rowsPastLimit` left out. */
export function rowsLeftOut(rows: number, nameCell: NameCell): Problem {
  const at = nameCell(rows - 1, 0);
  return {
    code: "rows-left-out",
    severity: "warning",
    ...(at === undefined ? {} : { at }),
    message: `The sheet holds the first ${rows.toLocaleString("en-US")} rows; the file has more.`,
    hint: "Split the file to open the rest.",
  };
}

/** What had to be guessed, which a caller can settle with an option. */
export function guessProblems(report: CsvReadReport): Problem[] {
  const problems: Problem[] = [];
  if (report.delimiterFrom === "guessed") {
    problems.push({
      code: "guessed-delimiter",
      severity: "info",
      message: `The fields are split at ${JSON.stringify(report.delimiter)}, but the rows don't all agree on it.`,
      hint: "Set `delimiter` if the columns look wrong.",
    });
  }

  if (report.encodingFrom === "guessed") {
    problems.push({
      code: "guessed-encoding",
      severity: "warning",
      message: "The file is not UTF-8 and doesn't name its encoding; it was read as Windows-1252.",
      hint: "Set `encoding` if letters with accents look wrong.",
    });
  }

  return problems;
}

/** The cells of one column that don't have its type. */
export function columnProblem(
  column: CsvColumn,
  others: Occurrences,
  isGiven: boolean,
  nameCell: NameCell,
): Problem[] {
  const type = column.typeBelowFirstRow;
  if (others.count === 0 || type === undefined) return [];
  const name = column.sheetColumnLetters ?? colToA1(others.places[0]?.column ?? 0);
  return [
    problem(
      {
        code: "not-converted",
        severity: isGiven ? "warning" : "info",
        message: `Column ${name} holds ${TYPE_NAMES[type]} and cells of another kind.`,
        hint: isGiven
          ? "These fields don't fit the type you gave and stay as they are; correct them, or give the column another type."
          : 'Give the column a type in `columnRules`, such as "text", to make its cells alike.',
      },
      others,
      nameCell,
    ),
  ];
}

/** What an export may have changed or left open to misuse. */
export function writeProblems(
  formula_like: Occurrences,
  missing: Occurrences,
  isPrefixed: boolean,
  nameCell: NameCell,
): Problem[] {
  const problems: Problem[] = [];
  if (formula_like.count > 0) {
    problems.push(
      problem(
        isPrefixed
          ? {
              code: "formula-like-text",
              severity: "warning",
              message: "Texts that start like a formula were written with a leading '.",
              hint: "Leave out `prefixFormulaLikeText` if the file must hold the exact text.",
            }
          : {
              code: "formula-like-text",
              severity: "warning",
              message: "Texts start like a formula, and a spreadsheet may run them.",
              hint: "Set `prefixFormulaLikeText: true` if people you don't trust typed these texts.",
            },
        formula_like,
        nameCell,
      ),
    );
  }

  if (missing.count > 0) {
    problems.push(
      problem(
        {
          code: "missing-character",
          severity: "warning",
          message: "The encoding lacks characters of these cells; the file has ? in their place.",
          hint: 'Use `encoding: "utf-8"` to keep every character.',
        },
        missing,
        nameCell,
      ),
    );
  }

  return problems;
}
