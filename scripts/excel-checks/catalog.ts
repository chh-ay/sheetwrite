/**
 * The Excel checks: one Markdown file per check in `docs/contributing/excel-checks`,
 * named by the check's slug. A slug never changes and a new check takes a new
 * file, so pull requests that add checks never edit the same lines. Checks
 * that had a number on the old single page keep it as `alias`.
 *
 * `bun run docs:generate` writes the index, `INDEX.md`, from the files; it is
 * not committed, and `bun run docs:check` rejects a file whose front matter is
 * incomplete, or a slug or alias that two checks share.
 */
import { readdir, readFile } from "node:fs/promises";
import { join } from "node:path";

export const EXCEL_CHECKS_DIRECTORY = "docs/contributing/excel-checks";
export const EXCEL_CHECKS_INDEX = "INDEX.md";

/** Files of the directory that are not checks. */
const NOT_CHECKS: ReadonlySet<string> = new Set(["README.md", EXCEL_CHECKS_INDEX]);

/** A slug is also the check's sheet name in the checks workbook, which Excel limits to 31 characters. */
const MAX_SLUG_LENGTH = 31;
const SLUG = /^[a-z0-9]+(?:-[a-z0-9]+)*$/u;
const FRONT_MATTER = /^---\n([\s\S]*?)\n---\n/u;
const TEXT_FIELDS = ["issue", "input", "result"] as const;

/** One check, from its file's front matter and heading. */
export interface ExcelCheck {
  /** The slug: the file name, and the sheet name in the checks workbook. */
  readonly id: string;
  /** The number the check had on the old single page, for references that still use it. */
  readonly alias?: number;
  readonly title: string;
  /** The tracker issues the check settles, such as `#353` or `#827, #824`, or `none`. */
  readonly issue: string;
  /** The file Excel opens, or how to start, as Markdown. */
  readonly input: string;
  /** The file to attach after the steps, or what to record, as Markdown. */
  readonly result: string;
}

/** Each front matter line is `key: <JSON value>`. */
function front_matter_fields(text: string, file: string, issues: string[]): Map<string, unknown> {
  const fields = new Map<string, unknown>();
  const block = FRONT_MATTER.exec(text)?.[1];
  if (block === undefined) {
    issues.push(`${file}: no front matter`);
    return fields;
  }
  for (const line of block.split("\n")) {
    const separator = line.indexOf(": ");
    const key = line.slice(0, separator);
    try {
      if (separator < 1) throw new SyntaxError("expected key: value");
      // A slug is plain text; every other value is a JSON string or number.
      fields.set(
        key,
        key === "id" ? line.slice(separator + 2) : JSON.parse(line.slice(separator + 2)),
      );
    } catch (error) {
      issues.push(`${file}: front matter line "${line}": ${String(error)}`);
    }
  }
  return fields;
}

function excel_check(file: string, text: string, issues: string[]): ExcelCheck | undefined {
  const fields = front_matter_fields(text, file, issues);
  const id = fields.get("id");
  const alias = fields.get("alias");
  const title = /^# (.+)$/mu.exec(text.replace(FRONT_MATTER, ""))?.[1];
  const before = issues.length;
  if (typeof id !== "string" || `${id}.md` !== file)
    issues.push(`${file}: id must be the file name`);
  else if (!SLUG.test(id) || id.length > MAX_SLUG_LENGTH) {
    issues.push(
      `${file}: id must be lowercase words joined by hyphens, at most ${MAX_SLUG_LENGTH} characters`,
    );
  }
  if (alias !== undefined && !Number.isSafeInteger(alias))
    issues.push(`${file}: alias must be a number`);
  if (title === undefined) issues.push(`${file}: no "# " title`);
  for (const key of TEXT_FIELDS) {
    if (typeof fields.get(key) !== "string") issues.push(`${file}: ${key} must be text`);
  }
  if (issues.length > before || typeof id !== "string" || title === undefined) return undefined;

  return {
    id,
    ...(typeof alias === "number" ? { alias } : {}),
    title,
    issue: String(fields.get("issue")),
    input: String(fields.get("input")),
    result: String(fields.get("result")),
  };
}

/** The checks under `root`, numbered ones in number order, then the rest by slug. */
export async function readExcelChecks(
  root: string,
): Promise<{ checks: ExcelCheck[]; issues: string[] }> {
  const directory = join(root, EXCEL_CHECKS_DIRECTORY);
  const files = (await readdir(directory))
    .filter((file) => file.endsWith(".md") && !NOT_CHECKS.has(file))
    .sort();
  const issues: string[] = [];
  const checks: ExcelCheck[] = [];
  for (const file of files) {
    const check = excel_check(file, await readFile(join(directory, file), "utf8"), issues);
    if (check) checks.push(check);
  }

  const aliases = new Map<number, string>();
  for (const check of checks) {
    if (check.alias === undefined) continue;
    const other = aliases.get(check.alias);
    if (other !== undefined) issues.push(`${check.id}.md: alias ${check.alias} is also ${other}'s`);
    aliases.set(check.alias, check.id);
  }
  checks.sort(
    (left, right) =>
      (left.alias ?? Number.POSITIVE_INFINITY) - (right.alias ?? Number.POSITIVE_INFINITY) ||
      left.id.localeCompare(right.id),
  );
  return { checks, issues };
}

const cell = (text: string) => text.replaceAll("|", "\\|");

/** The index: one row per check, with its old number for references that still use it. */
export function renderExcelChecksIndex(checks: readonly ExcelCheck[]): string {
  return [
    "<!-- Generated by `bun run docs:generate` from the check files; not committed. -->",
    "",
    "# Excel checks index",
    "",
    "| Check | Slug | Old number | Issue | Input file | Result to attach |",
    "|---|---|---|---|---|---|",
    ...checks.map(
      (check) =>
        `| [${cell(check.title)}](${check.id}.md) | \`${check.id}\` | ${check.alias ?? ""} | ${cell(check.issue)} | ${cell(check.input)} | ${cell(check.result)} |`,
    ),
    "",
  ].join("\n");
}
