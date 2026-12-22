import { readFile } from "node:fs/promises";

import type { FindingGroup } from "./findings.js";
import { caseFormulas } from "./findings.js";

/** A difference that may stay, because Excel shows that the older build was wrong. */
export interface Approval {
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
    /** Functions the smallest case must use, all of them. */
    functions?: string[];
    /** A regular expression one of the case's formulas must match. */
    formula?: string;
  };
}

function text_at(value: unknown, path: string): string {
  if (typeof value !== "string" || value.trim() === "") {
    throw new Error(`approved differences: ${path} must be a text`);
  }
  return value;
}

/** Reads the approved differences; each needs a reason, an Excel result and something to match. */
export async function readApprovals(path: string): Promise<Approval[]> {
  const { approved } = JSON.parse(await readFile(path, "utf8")) as { approved: Approval[] };
  for (const [index, { id, reason, excel, match }] of approved.entries()) {
    const at = `approved[${index}]`;
    text_at(id, `${at}.id`);
    text_at(reason, `${at}.reason`);
    text_at(excel?.input, `${at}.excel.input`);
    text_at(excel?.result, `${at}.excel.result`);
    text_at(excel?.source, `${at}.excel.source`);
    text_at(match?.aspect, `${at}.match.aspect`);
    if (!match.functions?.length && match.formula === undefined) {
      throw new Error(`approved differences: ${at}.match needs functions or a formula`);
    }
  }
  return approved;
}

export function approvalFor(
  { symptom, functions, example }: FindingGroup,
  approvals: readonly Approval[],
): Approval | undefined {
  if (symptom.kind !== "difference") return undefined;
  return approvals.find(({ match }) => {
    const { aspect, change, functions: needed = [], formula } = match;
    if (aspect !== symptom.what || (change !== undefined && change !== symptom.change)) return false;
    if (!needed.every((name) => functions.includes(name))) return false;
    if (formula === undefined) return true;
    const pattern = new RegExp(formula, "i");
    return caseFormulas(example).some((text) => pattern.test(text));
  });
}
