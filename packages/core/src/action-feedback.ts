import { SheetwriteError } from "./errors.js";
import type { NoticeCenter } from "./notices.js";
import { isAbortError } from "./scope.js";
import type { CellAddress } from "./types/coordinates.js";
import type { ClipboardOutcome, Grid } from "./types/grid.js";
import type { NoticeAction, NoticeKind } from "./types/notice.js";

/**
 * What a user reads when a built-in command cannot finish. Outcomes not
 * listed here need no message: "done" and "empty", and "rejected", which the
 * grid has already explained.
 */
const CLIPBOARD_MESSAGES: Partial<Record<ClipboardOutcome, string>> = {
  blocked:
    "The browser blocked clipboard access. Allow clipboard access for this site, or use the keyboard shortcut.",
  unsupported:
    "This browser cannot use the clipboard from a menu. Use the keyboard shortcut instead.",
};

function is_clipboard_outcome(value: unknown): value is ClipboardOutcome {
  return (
    value === "done" ||
    value === "empty" ||
    value === "blocked" ||
    value === "unsupported" ||
    value === "rejected"
  );
}

/** The text a user reads for a thrown value: the error message, or the value itself. */
export function errorDetail(cause: unknown): string {
  return cause instanceof Error && cause.message ? cause.message : String(cause);
}

/**
 * One feedback channel per grid for its built-in toolbar, context menu and
 * find bar: a command already running ignores a second start, its button
 * shows that it is busy, and a failure or a refused clipboard becomes one
 * notice instead of a silent no-op. An abort is not a failure, and after the
 * grid's scope closes the notices show nothing.
 */
class ActionFeedback {
  private readonly running = new Set<string>();

  /** The grid's notices, where feedback shows. */
  constructor(readonly notices: NoticeCenter) {}

  isRunning(key: string): boolean {
    return this.running.has(key);
  }

  /**
   * Runs one command unless the same command is still running. `button`, when
   * given, carries the busy state for the duration.
   */
  async run(key: string, command: () => unknown, button?: HTMLButtonElement): Promise<void> {
    if (this.running.has(key)) return;
    this.running.add(key);
    const was_disabled = button?.disabled ?? false;
    const label = button?.getAttribute("aria-label");
    const title = button?.title;
    if (button) {
      const name = label ?? button.textContent ?? key;
      button.setAttribute("aria-label", `Running ${name}…`);
      button.title = `Running ${name}…`;
    }
    button?.setAttribute("aria-busy", "true");
    if (button) button.disabled = true;
    try {
      const outcome = await command();
      if (is_clipboard_outcome(outcome)) {
        const message = CLIPBOARD_MESSAGES[outcome];
        if (message !== undefined) this.show(message, "warning");
      }
    } catch (cause) {
      if (!isAbortError(cause)) {
        this.show(`The command did not finish: ${errorDetail(cause)}`, "error");
      }
    } finally {
      this.running.delete(key);
      button?.removeAttribute("aria-busy");
      if (button) {
        if (label === null || label === undefined) button.removeAttribute("aria-label");
        else button.setAttribute("aria-label", label);
        button.title = title ?? "";
      }
      // Command state may have changed meanwhile; only undo our own disable.
      if (button && !was_disabled) button.disabled = false;
    }
  }

  /** Show the outcome `message` as a notice of `kind`, an error by default, with a button that runs `action` when one is given. */
  show(message: string, kind: NoticeKind = "error", action?: NoticeAction): void {
    this.notices.notify(action === undefined ? { message, kind } : { message, kind, action });
  }
}

/** Feedback channels by grid, so shell chrome built outside the grid finds its grid's channel. */
const channels = new WeakMap<Grid, ActionFeedback>();

function attachActionFeedback(grid: Grid, notices: NoticeCenter): ActionFeedback {
  const feedback = new ActionFeedback(notices);
  channels.set(grid, feedback);
  return feedback;
}

function actionFeedbackFor(grid: Grid): ActionFeedback | undefined {
  return channels.get(grid);
}

/** Follows the link of a cell for the user. Returns `false` when there is none to follow. */
function followHyperlink(grid: Grid, address: CellAddress): boolean {
  try {
    return grid.activateHyperlink(address);
  } catch (cause) {
    if (!(cause instanceof SheetwriteError) || cause.code !== "unsafe-hyperlink") throw cause;
    actionFeedbackFor(grid)?.show(
      "This link can't be opened. The cells it leads to aren't in this workbook.",
      "warning",
    );
    return true;
  }
}

export { ActionFeedback, actionFeedbackFor, attachActionFeedback, followHyperlink };
