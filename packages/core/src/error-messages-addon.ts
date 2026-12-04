// `@sheetwrite/core/error-messages`: the English error texts for builds that
// resolve neither the `development` condition nor Node or Bun.

import { SHEETWRITE_ERROR_MESSAGES } from "./error-messages.js";
import { registerErrorMessages } from "./error-text.js";
import type { SheetwriteAddon } from "./types/addon.js";

/**
 * The add-on that gives every Sheetwrite error its English message in a
 * production browser build, which otherwise carries only the message id, its
 * parameters and a link to the errors reference. Errors thrown before
 * `initSheetwrite` installs the add-on keep the id form.
 *
 * @returns The add-on to list in `initSheetwrite({ addons })`.
 */
export function errorMessagesAddon(): SheetwriteAddon {
  return {
    name: "error-messages",
    setup() {
      registerErrorMessages(SHEETWRITE_ERROR_MESSAGES);
    },
  };
}
