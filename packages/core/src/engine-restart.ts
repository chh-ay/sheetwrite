import type { SheetwriteStore } from "./store.js";
import type { CellValue } from "./types/cell.js";
import type { DocumentOp } from "./types/document.js";
import type { NoticeOptions } from "./types/notice.js";
import type { Transaction } from "./types/transaction.js";

/** What a restart does with the grid that shows the store. */
export interface RestartHost {
  readonly store: SheetwriteStore;
  readonly signal: AbortSignal;
  /** Shows the workbook of the new engine, with the selection as it was. */
  resume(): void;
  /** Gives everybody who must know the changes that the workbook doesn't have. */
  tellNotMade(changes: readonly Transaction[]): void;
  notify(options: NoticeOptions): void;
  /** Says that the spreadsheet can't go on. */
  sayStopped(action?: NoticeOptions["action"]): void;
}

/** A longer text is cut in the message; Copy still gives all of it. */
const SHOWN_LENGTH = 60;

function text_of(value: CellValue): string[] {
  if (value.kind === "formula") return [value.src];
  return value.kind === "literal" && value.value !== null ? [String(value.value)] : [];
}

// Really wanted: the typed contents of a Change, from Workbook.
function slop_contents(operation: DocumentOp): string[] {
  if (operation.op === "set") return text_of(operation.value);
  if (operation.op === "setRange") return operation.cells.flatMap(({ value }) => text_of(value));
  if (operation.op !== "setBlock") return [];

  const formulas = new Map(operation.block.formulas);
  return operation.block.values.flatMap((value, offset) => {
    const text = formulas.get(offset) ?? value;
    return text === null ? [] : [String(text)];
  });
}

/** What somebody typed or pasted in `changes`, a line for each cell. */
function contents_of(changes: readonly Transaction[]): string {
  return changes.flatMap((change) => change.patches.flatMap(slop_contents)).join("\n");
}

function shown(text: string): string {
  const line = text.split("\n", 1)[0] ?? "";
  return line.length > SHOWN_LENGTH ? `${line.slice(0, SHOWN_LENGTH)}…` : line;
}

function words_for(not_made: readonly Transaction[], text: string): string {
  if (not_made.length === 0) {
    return "The spreadsheet had to restart. Everything is here. Undo starts anew.";
  }

  const which = not_made.length === 1 ? "The last change" : `The last ${not_made.length} changes`;
  const verb = not_made.length === 1 ? "wasn't" : "weren't";
  const what = text === "" ? "" : `: “${shown(text)}”`;
  return `The spreadsheet had to restart. ${which} ${verb} made${what}. Everything else is here. Undo starts anew.`;
}

function copy_action(text: string): NoticeOptions["action"] {
  if (text === "") return undefined;
  return { label: "Copy", run: () => void navigator.clipboard.writeText(text) };
}

/**
 * Makes the workbook again after its engine stopped, and says what happened.
 * `stopped` is the change that was being made, or null. With `stops_again` a
 * new engine would stop at the same place, so it only says what is lost.
 */
export async function restartAfterStop(
  host: RestartHost,
  stopped: Transaction | null,
  stops_again: boolean,
): Promise<void> {
  const last = stopped === null ? [] : [stopped];
  let later: readonly Transaction[];

  const give_up = (): void => {
    const text = contents_of([...host.store.changesSinceKept, ...last]);
    host.sayStopped(copy_action(text));
  };
  if (stops_again) return give_up();

  try {
    later = await host.store.restart();
  } catch (error) {
    if (host.signal.aborted) return;
    give_up();
    reportError(error);
    return;
  }
  if (host.signal.aborted) return;

  host.resume();
  if (later.length > 0) host.tellNotMade(later);

  const not_made = [...later, ...last];
  const text = contents_of(not_made);
  host.notify({
    kind: not_made.length === 0 ? "warning" : "error",
    message: words_for(not_made, text),
    duration: 0,
    action: copy_action(text),
  });
}
