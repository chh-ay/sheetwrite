import { errorMessage } from "./error-text.js";
import { SheetwriteError } from "./errors.js";

/**
 * Fails on a runtime older than the ones Sheetwrite supports: Chrome 140,
 * Edge 140, Firefox 133, Safari 18.2 and Node 26, the long-term support line
 * (26.15.1 or later, for the `JSON.parse` fix; the packages' `engines` field
 * states it, since no built-in tells 26.15.1 from an earlier 26).
 * `Uint8Array` base64 and hex are the newest built-ins Sheetwrite calls, and
 * each runtime got all of them in one release, so one of the methods stands
 * for the rest. Without this check an older runtime fails later, at whichever
 * call comes first, with a `TypeError` that names no cause.
 */
export function assertSupportedRuntime(): void {
  if (typeof Uint8Array.fromBase64 === "function") return;

  throw new SheetwriteError(
    "unsupported-runtime",
    "initialize",
    errorMessage(
      "runtime-unsupported",
      "Sheetwrite needs Chrome 140, Edge 140, Firefox 133, Safari 18.2, Node 26.15.1 or later",
    ),
  );
}
