/**
 * The errors reference (`/docs/reference/errors/`): every stable message id of
 * Sheetwrite's errors and issues, with its English text, read from the
 * `errorMessage` calls in the package sources.
 */

import { frontmatter } from "./docs-shared.js";
import { collectErrorMessages } from "./error-message-ids.js";

const INTERPOLATION = /\{([^{}]+)\}/g;

/** A message text as Markdown: its interpolations as code, the rest escaped. */
function rendered_text(text: string): string {
  const parts: string[] = [];
  let last = 0;
  for (const match of text.matchAll(INTERPOLATION)) {
    parts.push(escaped(text.slice(last, match.index)), "`…`");
    last = match.index + match[0].length;
  }
  parts.push(escaped(text.slice(last)));
  return parts.join("");
}

function escaped(text: string): string {
  return text.replaceAll("<", "&lt;").replaceAll("|", "\\|").replaceAll("`", "\\`");
}

/** The errors reference page, ids in alphabetical order. */
export function renderErrorReference(repositoryRoot: string): string {
  const text_by_id = new Map<string, string>();
  for (const site of collectErrorMessages(repositoryRoot).sites) text_by_id.set(site.id, site.text);
  const ids = [...text_by_id.keys()].sort();
  const lines = [
    frontmatter(
      "Errors",
      "Every stable message id of Sheetwrite's errors and issues, with its English text.",
    ).trimEnd(),
    "A `SheetwriteError` has a `code` to branch on, such as `invalid-argument`. When Sheetwrite wrote its message, it also has a `messageId` that names the exact failure, such as `addon-listed-twice`. Validation issues (`DocumentValidationError`) and mutation issues (`MutationIssue`) carry a `messageId` too. Each id below is followed by its English text; `…` marks a value that the message fills in.",
    "",
    "Branch on `code`. Use `messageId` to tell failures apart in logs or to show your own text for one of them; an id stays the same while its text is reworded.",
    "",
  ];
  for (const id of ids) lines.push(`### ${id}`, "", rendered_text(text_by_id.get(id) ?? ""), "");
  return `${lines.join("\n").trimEnd()}\n`;
}
