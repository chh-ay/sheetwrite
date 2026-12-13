import { describe, expect, it } from "bun:test";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

import {
  EXCEL_CHECKS_DIRECTORY,
  readExcelChecks,
  renderExcelChecksIndex,
} from "./excel-checks/catalog.js";

function check_file(id: string, alias: number | null, title: string): string {
  return [
    "---",
    `id: ${id}`,
    ...(alias === null ? [] : [`alias: ${alias}`]),
    'issue: "#353"',
    'input: "`sort-order-input.xlsx`"',
    'result: "`sort-order-result.xlsx`"',
    "---",
    "",
    `# ${title}`,
    "",
    "1. Select **Data › Sort**.",
    "",
  ].join("\n");
}

/** A repository root whose Excel checks directory holds `files`. */
async function with_checks(
  files: Readonly<Record<string, string>>,
  run: (root: string) => Promise<void>,
): Promise<void> {
  const root = await mkdtemp(join(tmpdir(), "sheetwrite-excel-checks-"));
  try {
    await mkdir(join(root, EXCEL_CHECKS_DIRECTORY), { recursive: true });
    for (const [name, text] of Object.entries(files)) {
      await writeFile(join(root, EXCEL_CHECKS_DIRECTORY, name), text);
    }
    await run(root);
  } finally {
    await rm(root, { recursive: true, force: true });
  }
}

describe("Excel checks catalog", () => {
  it("reads one check per file and lists them by their old number, then by slug", async () => {
    await with_checks(
      {
        "README.md": "# Excel checks\n",
        "sort-order.md": check_file("sort-order", 1, "Sort order (#353)"),
        "a-new-check.md": check_file("a-new-check", null, "A new check"),
        "sort-formulas.md": check_file("sort-formulas", 2, "Formulas that move with a sort"),
      },
      async (root) => {
        const { checks, issues } = await readExcelChecks(root);
        expect(issues).toEqual([]);
        expect(checks.map((check) => check.id)).toEqual([
          "sort-order",
          "sort-formulas",
          "a-new-check",
        ]);
        expect(renderExcelChecksIndex(checks)).toContain(
          "| [Sort order (#353)](sort-order.md) | `sort-order` | 1 | #353 | `sort-order-input.xlsx` | `sort-order-result.xlsx` |",
        );
      },
    );
  });

  it.each([
    [
      "an id that is not the file name",
      "sort-order.md",
      check_file("sort", 1, "Sort"),
      "id must be the file name",
    ],
    [
      "an id that cannot be a sheet name",
      "Sort_Order.md",
      check_file("Sort_Order", 1, "Sort"),
      "lowercase words",
    ],
    [
      "no title",
      "sort-order.md",
      check_file("sort-order", 1, "").replace("# \n", ""),
      'no "# " title',
    ],
    [
      "a missing field",
      "sort-order.md",
      check_file("sort-order", 1, "Sort").replace(/^result: .*\n/mu, ""),
      "result must be text",
    ],
    ["no front matter", "sort-order.md", "# Sort\n", "no front matter"],
  ])("rejects %s", async (_case, name, text, issue) => {
    await with_checks({ [name]: text }, async (root) => {
      expect((await readExcelChecks(root)).issues).toContainEqual(expect.stringContaining(issue));
    });
  });

  it("rejects two checks with one old number", async () => {
    await with_checks(
      {
        "sort-order.md": check_file("sort-order", 1, "Sort order"),
        "sort-range.md": check_file("sort-range", 1, "Sort range"),
      },
      async (root) => {
        expect((await readExcelChecks(root)).issues).toEqual([
          "sort-range.md: alias 1 is also sort-order's",
        ]);
      },
    );
  });
});
