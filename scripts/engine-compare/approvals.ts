import { existsSync } from "node:fs";
import { readdir, readFile } from "node:fs/promises";
import { basename, join } from "node:path";

import { caseFormulas, type FindingGroup } from "./findings.js";

/** A difference that may stay, because Excel shows that the older build was wrong. */
export interface Approval {
  /** The name of its file. */
  id: string;
  /** Why the results differ, for the people who read the report. */
  reason: string;
  /** What Excel itself shows for one input of the group. */
  excel: { input: string; result: string; source: string };
  match: {
    /** The aspect that differs, as the report names it. */
    aspect: string;
    /** The change, as the report names it; left out, any change of the aspect. */
    change?: string;
    /** The functions the smallest case uses: these and no others. */
    functions?: string[];
    /** A regular expression one of the case's formulas must match. */
    formula?: string;
  };
}

function text_at(value: unknown, path: string): string {
  if (typeof value !== "string" || value.trim() === "") {
    throw new Error(`approved difference ${path} must be a text`);
  }

  return value;
}

/**
 * Reads the approved differences, one in each JSON file of `folder`, so that
 * changes that approve something never edit the same file. Each needs a
 * reason, an Excel result and something to match.
 */
export async function readApprovals(folder: string): Promise<Approval[]> {
  if (!existsSync(folder)) return [];
  const files = (await readdir(folder)).filter((file) => file.endsWith(".json")).sort();

  return Promise.all(
    files.map(async (file) => {
      const approval = JSON.parse(await readFile(join(folder, file), "utf8")) as Approval;
      const { reason, excel, match } = approval;
      text_at(reason, `${file}: reason`);
      text_at(excel?.input, `${file}: excel.input`);
      text_at(excel?.result, `${file}: excel.result`);
      text_at(excel?.source, `${file}: excel.source`);
      text_at(match?.aspect, `${file}: match.aspect`);

      if (!match.functions?.length && match.formula === undefined) {
        throw new Error(`approved difference ${file}: match needs functions or a formula`);
      }

      return { ...approval, id: basename(file, ".json") };
    }),
  );
}

export function approvalFor(
  { symptom, functions, example }: FindingGroup,
  approvals: readonly Approval[],
): Approval | undefined {
  if (symptom.kind !== "difference") return undefined;
  return approvals.find(({ match }) => {
    const { aspect, change, functions: needed, formula } = match;
    if (aspect !== symptom.what || (change !== undefined && change !== symptom.change))
      return false;
    if (needed && [...new Set(needed)].sort().join() !== functions.join()) return false;
    if (formula === undefined) return true;
    const pattern = new RegExp(formula, "i");
    return caseFormulas(example).some((text) => pattern.test(text));
  });
}
