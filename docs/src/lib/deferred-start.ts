/*
 * When a page starts something heavy that it does not need to paint: the
 * landing's engine, the showcase hub's live preview. Never during the page's
 * load, and not at all, unasked, for a visitor who is saving data.
 */

/** The browser may put the start off this long while it is busy. */
const IDLE_TIMEOUT_MS = 2000;
/** Without `requestIdleCallback`, the start comes this long after the page has loaded. */
const AFTER_LOAD_DELAY_MS = 200;
const SLOW_CONNECTION = /(^|-)2g$/;

/** The connection facts a page may read; not every browser has them. */
interface ConnectionFacts {
  readonly saveData?: boolean;
  readonly effectiveType?: string;
}

/** True when the reader asked to save data or the link is too slow to spend it unasked. */
export function sparesData(): boolean {
  const connection = (navigator as Navigator & { readonly connection?: ConnectionFacts })
    .connection;
  if (connection === undefined) return false;
  return connection.saveData === true || SLOW_CONNECTION.test(connection.effectiveType ?? "");
}

/** Runs `run` once the page has loaded and the browser is idle; returns its cancel. */
export function afterLoadWhenIdle(run: () => void): () => void {
  let cancel = () => window.removeEventListener("load", schedule);
  function schedule(): void {
    if ("requestIdleCallback" in window) {
      const handle = window.requestIdleCallback(run, { timeout: IDLE_TIMEOUT_MS });
      cancel = () => window.cancelIdleCallback(handle);
    } else {
      const handle = setTimeout(run, AFTER_LOAD_DELAY_MS);
      cancel = () => clearTimeout(handle);
    }
  }
  if (document.readyState === "complete") schedule();
  else window.addEventListener("load", schedule, { once: true });
  return () => cancel();
}
