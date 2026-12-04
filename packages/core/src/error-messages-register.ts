// Resolved for "#error-messages" under the `development` condition, Node and
// Bun: installs every English error text when core loads.

import { SHEETWRITE_ERROR_MESSAGES } from "./error-messages.js";
import { registerErrorMessages } from "./error-text.js";

registerErrorMessages(SHEETWRITE_ERROR_MESSAGES);
