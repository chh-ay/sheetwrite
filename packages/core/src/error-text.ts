/**
 * A message Sheetwrite wrote for one of its own failures or issues: a stable
 * id, and its English text. The errors reference lists every id.
 */
export interface SheetwriteErrorMessage {
  /** Stable id, such as `"addon-listed-twice"`; the errors reference lists every id. */
  readonly id: string;
  /** The English message text. */
  readonly text: string;
}

/**
 * The message `text` under its stable `id`. Each call site passes its id as a
 * string literal and its text as a string or template literal, so the errors
 * reference can list them.
 */
export function errorMessage(id: string, text: string): SheetwriteErrorMessage {
  return { id, text };
}

/** A message as the `message` and `messageId` fields of a validation or mutation issue. */
export function issueMessage(message: SheetwriteErrorMessage): {
  message: string;
  messageId: string;
} {
  return { message: message.text, messageId: message.id };
}
