import { rangeA1 } from "./a1.js";
import { historyStepName } from "./history.js";
import { editedCells } from "./operation-facts.js";
import type { SheetwriteStore } from "./store.js";
import type { CellValue } from "./types/cell.js";
import type { DocumentOp } from "./types/document.js";
import type { Notice, NoticeOptions } from "./types/notice.js";
import type { Transaction } from "./types/transaction.js";

/** What a restart does with the grid that shows the store. */
export interface RestartHost {
  readonly store: SheetwriteStore;
  /** The epoch of the store when the engine stopped. */
  readonly stoppedAt: number;
  readonly signal: AbortSignal;
  /** Shows the workbook of the new engine, with the selection as it was. */
  resume(): void;
  /** Tells everybody who must know, with the finished changes that the workbook doesn't have. */
  tellRestarted(not_made: readonly Transaction[]): void;
  notify(options: NoticeOptions): Notice;
  /** Says that the spreadsheet can't go on. */
  sayStopped(action?: NoticeOptions["action"]): void;
}

/** A longer text is cut in the message; Copy still gives all of it. */
const SHOWN_LENGTH = 60;

/** The message names at most this many changes. */
const NAMED_CHANGES = 3;

/** The last message of a store and what its Copy gives; one that says the same takes its place. */
const last_told = new WeakMap<
  SheetwriteStore,
  { readonly message: string; readonly text: string; readonly notice: Notice }
>();

function text_of(value: CellValue): string[] {
  if (value.kind === "formula") return [value.src];
  return value.kind === "literal" && value.value !== null ? [String(value.value)] : [];
}

// Really wanted: the typed contents of a Change, from Workbook.
function slop_contents(operation: DocumentOp): string[] {
  if (operation.op === "set") return text_of(operation.value);
  if (operation.op === "setRange") return operation.cells.flatMap(({ value }) => text_of(value));
  if (operation.op === "setNote") return operation.text === null ? [] : [operation.text];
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

// Really wanted: the name of a Change for the undo list, from Workbook.
function slop_step_name(patches: readonly DocumentOp[]): string {
  // Only asked for a change without a text, so writing into cells emptied them.
  const clears = patches.some(({ op }) =>
    ["set", "setRange", "setBlock", "clearRange"].includes(op),
  );
  const sorts = patches.some(({ op }) => op === "permuteRows");
  const name = historyStepName(clears ? "clear" : sorts ? "sort" : "api", patches);
  return name === "Change" ? "" : name;
}

/** As “12.5” in B3, Clear in A1:A4 or Insert Sheet; empty when nothing names the change. */
function name_of({ patches }: Transaction): string {
  const text = patches.flatMap(slop_contents).join("\n");
  const name = text === "" ? slop_step_name(patches) : `“${shown(text)}”`;
  const [cells, others] = patches.flatMap((operation) => editedCells(operation) ?? []);
  if (name === "" || !cells || others) return name;
  return `${name} in ${rangeA1(cells.start, cells.end)}`;
}

function words_for(not_made: readonly Transaction[]): string {
  if (not_made.length === 0) {
    // A stop before the change was made, as while reading for it, leaves nothing to name.
    return "The spreadsheet had to restart. If your last change is missing, make it again. Undo starts anew.";
  }

  const which = not_made.length === 1 ? "The last change" : `The last ${not_made.length} changes`;
  const verb = not_made.length === 1 ? "wasn't" : "weren't";
  const names = not_made.map(name_of).filter((name) => name !== "");
  if (names.length > NAMED_CHANGES) names.splice(NAMED_CHANGES, Infinity, "…");
  const what = names.length === 0 ? "" : `: ${names.join("; ")}`;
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
    later = await host.store.restart(host.stoppedAt);
  } catch (error) {
    if (host.signal.aborted) return;
    give_up();
    reportError(error);
    return;
  }
  if (host.signal.aborted) return;

  host.resume();
  host.tellRestarted(later);

  const not_made = [...later, ...last];
  const text = contents_of(not_made);
  const message = words_for(not_made);
  const told = last_told.get(host.store);
  if (told?.message === message && told.text === text) told.notice.dismiss();
  const notice = host.notify({
    kind: not_made.length === 0 ? "warning" : "error",
    message,
    duration: 0,
    action: copy_action(text),
  });
  last_told.set(host.store, { message, text, notice });
}
