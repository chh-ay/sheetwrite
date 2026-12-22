import type { DocumentOp } from "./types/document.js";

const NAME_LENGTH_MAX = 255;
/** As many characters as Excel lets a cell hold. */
const NOTE_LENGTH_MAX = 32_767;

const isName = (text: string): boolean => text.length <= NAME_LENGTH_MAX && !/\p{Cc}/u.test(text);

/**
 * Why a person can't make this edit, because of a text in it. A file can hold longer
 * ones, which open and stay as they are, so only new edits are checked.
 */
export function textFault(operation: DocumentOp): string | undefined {
  if (operation.op === "setNote") {
    return (operation.text?.length ?? 0) > NOTE_LENGTH_MAX
      ? "A note has at most 32,767 characters"
      : undefined;
  }

  if (operation.op !== "setProtectedRange") return undefined;

  const { label = "", permissionKey = "" } = operation.protectedRange;
  if (!isName(label)) return "The label is one line of at most 255 characters";

  return isName(permissionKey) ? undefined : "permissionKey is one line of at most 255 characters";
}
