// Turns a message id into its text. The English texts are in
// `error-messages.ts`, which only the `development` condition, Node, Bun and
// `errorMessagesAddon()` load, so a production browser bundle carries ids only.

import type { SheetwriteMessageId } from "./error-messages.js";

/**
 * A message Sheetwrite wrote for one of its own failures: a stable id, and its
 * text. The text is the English message where the messages are installed (the
 * `development` export condition, Node, Bun, or `errorMessagesAddon()`), and
 * otherwise the id, its parameters and a link to the errors reference.
 */
export interface SheetwriteErrorMessage {
  /** Stable id, such as `"addon-not-installed"`; the errors reference lists every id. */
  readonly id: string;
  /** The message text. */
  readonly text: string;
}

/** The errors reference, where every message id has its own anchor. */
export const ERROR_REFERENCE_URL = "https://www.sheetwrite.dev/docs/reference/errors/";

/** Values a message text can quote. */
export type ErrorMessageParams = Readonly<Record<string, string | number | boolean | null>>;

const templates = new Map<string, string>();
const PLACEHOLDER = /\{(\w+)\}/g;

/**
 * Install English message texts by id. A text names its parameters in braces,
 * such as `add-on "{addon}" is not installed`.
 */
export function registerErrorMessages(texts: Readonly<Record<string, string>>): void {
  for (const [id, text] of Object.entries(texts)) templates.set(id, text);
}

/**
 * The message with `id`: its English text with `params` filled in where the
 * texts are installed, and otherwise the id, the parameters and a link to the
 * errors reference.
 */
export function errorMessage(
  id: SheetwriteMessageId,
  params?: ErrorMessageParams,
): SheetwriteErrorMessage {
  const template = templates.get(id);
  if (template !== undefined) {
    const text = template.replace(PLACEHOLDER, (placeholder, name: string) =>
      params !== undefined && Object.hasOwn(params, name) ? String(params[name]) : placeholder,
    );
    return { id, text };
  }
  const quoted = params === undefined ? "" : ` ${JSON.stringify(params)}`;
  return { id, text: `Sheetwrite error ${id}${quoted}: ${ERROR_REFERENCE_URL}#${id}` };
}
