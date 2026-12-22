/**
 * File › Import CSV: Excel's window for a text file. It shows the first rows
 * with each column's type, and lets the user correct how the file was read:
 * File Origin, Delimiter, Data Type Detection and the language of its numbers
 * and dates. Nothing is imported until Load.
 */

import { colToA1 } from "../a1.js";
import { errorDetail } from "../action-feedback.js";
import type { DialogHost } from "../dialog-host.js";
import { h } from "../dom.js";
import { dropdown, type DropdownOption } from "../dropdown.js";
import { isSheetwriteError } from "../errors.js";
import { exportFirstButton, REPLACE_WARNING } from "../replace-warning.js";
import { type Scope, ScopeSlot } from "../scope.js";
import type { CsvColumnType, CsvEncoding, CsvPreview, CsvReadOptions } from "../types/csv.js";
import type { Grid } from "../types/grid.js";
import type { Problem } from "../types/problem.js";
import { previewCsv } from "./read-csv.js";

/** How the user wants the file read. */
export interface CsvImportChoice {
  readonly options: CsvReadOptions;

  /** What the user saw before choosing Load. */
  readonly preview: CsvPreview;
}

/** More would only slow the dialog; the import reads every row and column. */
const PREVIEW_ROWS = 100;
const PREVIEW_COLUMNS = 50;
const PREVIEW_CHARACTERS = 200;

const ENCODINGS: readonly DropdownOption[] = [
  ["utf-8", "Unicode (UTF-8)"],
  ["utf-16le", "Unicode (UTF-16)"],
  ["utf-16be", "Unicode (UTF-16, big-endian)"],
  ["windows-1252", "Western European (Windows)"],
];

const DELIMITERS: readonly DropdownOption[] = [
  [",", "Comma"],
  [";", "Semicolon"],
  ["\t", "Tab"],
  ["|", "Pipe"],
  [":", "Colon"],
  [" ", "Space"],
];

/** A file can come from a country whose language the browser doesn't have. */
const LOCALES = [
  "cs-CZ",
  "da-DK",
  "de-AT",
  "de-CH",
  "de-DE",
  "en-AU",
  "en-CA",
  "en-GB",
  "en-IN",
  "en-US",
  "es-ES",
  "es-MX",
  "fi-FI",
  "fr-CA",
  "fr-CH",
  "fr-FR",
  "hu-HU",
  "it-IT",
  "ja-JP",
  "ko-KR",
  "nb-NO",
  "nl-NL",
  "pl-PL",
  "pt-BR",
  "pt-PT",
  "ru-RU",
  "sv-SE",
  "tr-TR",
  "uk-UA",
  "zh-CN",
];

const FIELD_CONVERSIONS: readonly DropdownOption[] = [
  ["keepIdentifiers", "Keep IDs such as 00123 as text"],
  ["likeExcel", "Convert everything, as Excel does"],
  ["textOnly", "Do not detect data types"],
];

const TYPE_NAMES: Readonly<Record<CsvColumnType, string>> = {
  text: "Text",
  number: "Number",
  date: "Date",
  boolean: "True/False",
};

function delimiter_options(found: string): readonly DropdownOption[] {
  if (DELIMITERS.some(([value]) => value === found)) return DELIMITERS;
  return [...DELIMITERS, [found, found]];
}

/** The browser's languages, which say how the user writes numbers, then the others by name. */
function locale_options(): readonly DropdownOption[] {
  const names = new Intl.DisplayNames(["en"], { type: "language", languageDisplay: "standard" });
  const option = (locale: string): DropdownOption => [locale, names.of(locale) ?? locale];
  const own = new Set(navigator.languages);
  const others = LOCALES.filter((locale) => !own.has(locale)).map(option);
  others.sort(([, one], [, other]) => one.localeCompare(other, "en"));

  return [...Array.from(own, option), ...others];
}

/** One line for a problem, with its cell first. */
export function problemLine({ at, count = 1, message }: Problem): string {
  if (at === undefined) return message;

  const others = count > 1 ? ` and ${(count - 1).toLocaleString("en-US")} more` : "";
  return `${at}${others}: ${message}`;
}

function preview_table(preview: CsvPreview): HTMLTableElement {
  const columns = preview.columns.slice(0, PREVIEW_COLUMNS);
  const head = (index: number, tag: "th" | "td", text: string) =>
    h(tag, { "data-type": columns[index]?.typeBelowFirstRow ?? "general" }, text);
  const letters = h("tr", null, ...columns.map((_, index) => head(index, "th", colToA1(index))));
  const types = h(
    "tr",
    null,
    ...columns.map(({ typeBelowFirstRow: type }, index) =>
      head(index, "td", type ? TYPE_NAMES[type] : "General"),
    ),
  );

  const rows = preview.rawRows.map((row) =>
    h(
      "tr",
      null,
      ...columns.map(({ typeBelowFirstRow: type }, index) =>
        h(
          "td",
          { "data-type": type ?? "general" },
          (row[index] ?? "").slice(0, PREVIEW_CHARACTERS),
        ),
      ),
    ),
  );

  return h(
    "table",
    "sheetwrite-csv-preview-table",
    h("thead", null, letters, types),
    h("tbody", null, ...rows),
  );
}

/** What the preview leaves out, or `undefined` when it shows the whole file. */
function preview_note({
  columns,
  rawRows: raw_rows,
  readWholeFile: is_whole,
}: CsvPreview): string | undefined {
  const more_columns = columns.length > PREVIEW_COLUMNS;
  if (is_whole && !more_columns) return undefined;

  const rows = `the first ${raw_rows.length.toLocaleString("en-US")} rows`;
  return more_columns ? `Shows ${rows} and ${PREVIEW_COLUMNS} columns.` : `Shows ${rows}.`;
}

/**
 * Opens the window for `file`, whose `first` preview is read already. Resolves
 * to the user's choice, or to `null` when they cancel or `run` closes.
 */
export async function csvImportDialog(
  host: DialogHost,
  grid: Grid,
  file: File,
  first: CsvPreview,
  replaces: boolean,
  run: Scope,
): Promise<CsvImportChoice | null> {
  let options: CsvReadOptions = csvFirstOptions();
  let preview: CsvPreview | null = first;

  const { dialogField: field } = host.code;
  const encoding = dropdown(ENCODINGS, first.encoding);
  const delimiter = dropdown(delimiter_options(first.delimiter), first.delimiter);
  const conversion = dropdown(FIELD_CONVERSIONS, "keepIdentifiers");
  const locale = dropdown(locale_options(), options.locale ?? "en-US");

  const table = h("div", {
    class: "sheetwrite-csv-preview",
    role: "region",
    "aria-label": "Preview",
    tabIndex: 0,
  });
  const note = h("p", "sheetwrite-dialog-note");
  const problems = h("ul", "sheetwrite-dialog-list");
  const status = h("p", { class: "sheetwrite-dialog-error", role: "alert" });

  const show = (next: CsvPreview): void => {
    preview = next;
    encoding.value = next.encoding;
    delimiter.setOptions(delimiter_options(next.delimiter), next.delimiter);

    table.replaceChildren(preview_table(next));
    note.textContent = preview_note(next) ?? "";
    note.hidden = note.textContent === "";
    problems.replaceChildren(
      ...next.problems.map((problem) => h("li", null, problemLine(problem))),
    );
    problems.hidden = next.problems.length === 0;
    status.textContent = "";
  };

  // A newer choice stops the preview of the one before.
  const previews = new ScopeSlot(run);
  const read_again = async (change: CsvReadOptions): Promise<void> => {
    options = { ...options, ...change };
    const { signal } = previews.next();
    try {
      show(await previewCsv(file, { ...options, maxPreviewRows: PREVIEW_ROWS, signal }));
    } catch (error) {
      if (signal.aborted) return;

      preview = null;
      status.textContent = csvFailureText(error);
    }
  };

  encoding.addEventListener("change", () => {
    void read_again({ encoding: encoding.value as CsvEncoding });
  });
  delimiter.addEventListener("change", () => void read_again({ delimiter: delimiter.value }));
  conversion.addEventListener("change", () => {
    void read_again({
      fieldConversion: conversion.value as NonNullable<CsvReadOptions["fieldConversion"]>,
    });
  });
  locale.addEventListener("change", () => void read_again({ locale: locale.value }));
  show(first);

  const export_first = exportFirstButton(grid);
  const dialog = host.code.openDialog(host, {
    title: file.name,
    size: "large",
    body: h(
      "div",
      "sheetwrite-csv-import",
      h(
        "div",
        "sheetwrite-csv-import-fields",
        field("File Origin", encoding),
        field("Delimiter", delimiter),
        field("Data Type Detection", conversion),
        field("Numbers and Dates", locale),
      ),
      h("div", "sheetwrite-csv-import-preview", table, note),
      problems,
      replaces ? h("p", "sheetwrite-dialog-message", REPLACE_WARNING) : null,
      status,
    ),
    buttons: [
      ...(replaces ? [export_first.button] : []),
      { label: "Load", value: "load", default: true },
      { label: "Cancel", value: "cancel" },
    ],
    cancel: "cancel",
    accept: (value) => export_first.accept(value) && preview !== null,
  });

  run.add(() => dialog.close());
  const chosen = await dialog.result;
  previews.close();
  if (chosen !== "load" || preview === null) return null;

  return { options, preview };
}

/** How a file is read before the user chooses: numbers as the browser's language writes them. */
export function csvFirstOptions(): CsvReadOptions {
  return { locale: navigator.languages[0] ?? "en-US" };
}

/** The user's words for a file that can't be read. */
export function csvFailureText(error: unknown): string {
  const resource = isSheetwriteError(error) ? error.context?.resource : undefined;
  if (resource === "maxColumns") {
    return "This file has more than 16,384 columns, which is more than a sheet holds.";
  }
  if (resource === "maxFieldUtf8Bytes") {
    return "One field of this file is longer than 1 MB. Check the file for a quote that is never closed.";
  }
  if (resource === "maxCells") {
    return "This file has more than 20,000,000 cells. Split it into smaller files.";
  }

  return errorDetail(error);
}
