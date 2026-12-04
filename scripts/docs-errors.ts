/**
 * The errors reference (`/docs/reference/errors/`): every message id with its
 * English text. A production browser build's error message links to the id's
 * anchor here, so each id is its own heading.
 */

import { SHEETWRITE_ERROR_MESSAGES } from "../packages/core/src/error-messages.js";
import { frontmatter } from "./docs-shared.js";

const PLACEHOLDER = /\{(\w+)\}/g;

/** A message text as Markdown: the parameters as code, the rest escaped. */
function rendered_text(text: string): string {
  const escaped = text.replaceAll("<", "&lt;").replaceAll("|", "\\|");
  return escaped.replace(PLACEHOLDER, (_placeholder, name: string) => `\`{${name}}\``);
}

/** The errors reference page, ids in alphabetical order. */
export function renderErrorReference(): string {
  const ids = Object.keys(SHEETWRITE_ERROR_MESSAGES).sort();
  const lines = [
    frontmatter("Errors", "Every Sheetwrite error message id, with its English text.").trimEnd(),
    "Each error Sheetwrite raises has a `code` to branch on and, when Sheetwrite wrote its message, a `messageId`. In development builds, Node and Bun, `message` is the English text below. A production browser build carries the id alone, so its `message` reads `Sheetwrite error <id> <parameters>` with a link to the id here; install `errorMessagesAddon()` from `@sheetwrite/core/error-messages` to get the English text instead. Branch on `code`: message ids and texts can change in any release.",
    "",
    `Sheetwrite has ${ids.length} message ids. A word in braces, such as \`{addon}\`, is a parameter: the production message lists its value.`,
    "",
  ];
  for (const id of ids) {
    const text = SHEETWRITE_ERROR_MESSAGES[id as keyof typeof SHEETWRITE_ERROR_MESSAGES];
    lines.push(`### ${id}`, "", rendered_text(text), "");
  }
  return `${lines.join("\n").trimEnd()}\n`;
}
