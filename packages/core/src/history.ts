import type { EngineInstance, UndoSteps } from "@sheetwrite/wasm";

import { lineEditNumbers } from "./a1.js";
import {
  type AxisChange,
  type AxisResize,
  axisResize,
  crossLines,
  type ChangeSequence,
  indexAfterChange,
  isSwap,
  isLineOperation,
  isResizeOperation,
  movedOperations,
  movedReverse,
  type LineCrossing,
  type LineOperation,
} from "./axis-resize.js";
import { engineGeneration, getEngine } from "./engine.js";
import {
  formulaEdit,
  addChange,
  type FormulaChange,
  linesChange,
  withFollowedFormulas,
} from "./history-formulas.js";
import { type PeerItems, withoutItemsOfPeer } from "./history-items.js";
import { settingsAfterEdit } from "./history-settings.js";
import { type MovedWithEngine, moveWithEngine, type PreparedMove } from "./moved-with-engine.js";
import { editedCells, isAxisEdit, movedBlock, movedCellBounds } from "./operation-facts.js";
import { areasAfter, reachOf } from "./others-cells.js";
import { pivotAxisPlan, pivotSpanAfterMove, rebasePivot } from "./pivot.js";
import {
  blockPiece,
  cellCount,
  columnCount,
  operationPieces,
  piecesAfterChange,
  type RangePiece,
  wholeRange,
} from "./range-pieces.js";
import { decodeRestoreBlock } from "./restore-block.js";
import { rowOrderAfter } from "./row-order.js";
import type { MoveCellsOperation } from "./store/move-cells.js";
import { objectOperationAfterEdit } from "./store/object-changes.js";
import { normalizedRange, rangesIntersect } from "./store/ranges.js";
import type { TransactionPreparation } from "./transaction-preparation.js";
import type { CellAddress, Range, SheetId } from "./types/coordinates.js";
import type { CommitReason, DocumentOp } from "./types/document.js";
import type { PivotDefinition } from "./types/pivot.js";

export type HistoryPart =
  | { kind: "patches"; patches: DocumentOp[] }
  | {
      kind: "rangeSnapshot";
      range: Range;
      byteLength: number;
      toPatch: (
        range: Range,
        preparation?: TransactionPreparation,
      ) => Extract<DocumentOp, { op: "setBlock" }>;
      dispose: () => void;
      /** What a peer's edits left of `range`; unset while it is whole. */
      pieces?: readonly RangePiece[];
      /** The peer's edits its formulas follow once undo writes them as text. */
      changes?: FormulaChange[];
    };

export type HistoryAction = HistoryPart[];

export type HistoryDirection = "undo" | "redo";

/** The number of a step; none is 0. */
export type StepNumber = number;

/** A step that undo or redo applies: the parts to apply and the step's name. */
export interface HistoryStep {
  readonly action: HistoryAction;
  readonly name: string;
  readonly shortened: boolean;
  /** Nothing can apply the step any more, nor the ones behind it, which are gone. */
  readonly givenUp?: boolean;
  /** A peer edited since, so {@link StepHistory.applied} needs what leads back. */
  readonly othersWrote?: boolean;
  /** See {@link spareOthersCells}. */
  readonly othersCells?: readonly Range[];
  /** How many cells it left alone, because someone else has written them since. */
  readonly spared?: number;
}

/** Why a step didn't apply. */
export interface StepRefusal {
  readonly reason: string;
  /**
   * It `can-work`, such as when rows must load first; it `may-work`, unless it is refused again for
   * the same reason; or it `never-works`, such as when it is too large.
   */
  readonly nextTry: "can-work" | "may-work" | "never-works";
}

const NEXT_TRY: Record<StepRefusal["nextTry"], number> = {
  "can-work": 0,
  "may-work": 1,
  "never-works": 2,
};

/** What `UndoSteps.take` says about a step. */
const [GIVEN_UP, SHORTENED, OTHERS_AFTER] = [1, 2, 4];

/** What {@link StepHistory.refused} does with the step. */
export type AfterRefusal = "kept" | "given-up" | "given-up-with-steps-before";

const AFTER_REFUSAL: readonly AfterRefusal[] = ["kept", "given-up", "given-up-with-steps-before"];

/** Excel's undo-list names for the commits that say what they did. */
const REASON_STEPS: Partial<Record<CommitReason, string>> = {
  "edit-blur": "Typing",
  "edit-enter": "Typing",
  "edit-tab": "Typing",
  "edit-programmatic": "Typing",
  paste: "Paste",
  clear: "Clear",
  fill: "Auto Fill",
  replace: "Replace",
  sort: "Sort",
  restore: "Restore Version",
};

/** Excel's undo-list names for the other commits, by their first such operation. */
const OPERATION_STEPS: Partial<Record<DocumentOp["op"], string>> = {
  addRows: "Insert Rows",
  removeRows: "Delete Rows",
  moveRows: "Move Rows",
  removeColumns: "Delete Columns",
  moveColumns: "Move Columns",
  moveCells: "Move",
  setColumn: "Column Format",
  setRowMeta: "Row Format",
  addMerge: "Merge Cells",
  removeMerge: "Unmerge Cells",
  setRangeStyle: "Format Cells",
  addSheet: "Insert Sheet",
  removeSheet: "Delete Sheet",
  renameSheet: "Rename Sheet",
  moveSheet: "Move Sheet",
  setSheetVisibility: "Hide Sheet",
  setNote: "Edit Note",
};

/**
 * The name undo and redo show for a commit: "Typing", "Paste", "Insert Rows"
 * and so on, as Excel's undo list names its steps; "Change" when nothing
 * names it.
 */
export function historyStepName(reason: CommitReason, operations: readonly DocumentOp[]): string {
  const named = REASON_STEPS[reason];
  if (named !== undefined) return named;

  // Typing or formatting past the sheet's columns first adds them, so a later
  // operation names the step when one does.
  let adds_columns = false;
  for (const operation of operations) {
    if (operation.op === "addColumns") {
      adds_columns = true;
      continue;
    }
    const step = OPERATION_STEPS[operation.op];
    if (step !== undefined) return step;
  }
  return adds_columns ? "Insert Columns" : "Change";
}

/** A peer's edits, in the coordinates of one point in the user's history. */
interface CarriedEdits {
  readonly edits: ChangeSequence;
  /** The row or column count after them. */
  readonly extent: number;
  /** The name that formulas use for the edited sheet. */
  readonly sheetName: string;
}

/** Operations moved past a peer's edits, and those edits as they apply after the operations. */
interface Rebased<Step> {
  readonly moved: Step[];
  readonly change: CarriedEdits;
}

/** How a row or column operation of a step moves past the peer's edits; null when it can't. */
type LineStep = (operation: LineOperation, change: CarriedEdits) => Rebased<DocumentOp> | null;

interface PassedLines {
  readonly crossing: LineCrossing;
  readonly before: CarriedEdits;
}

type AddressMapper = (addr: CellAddress) => CellAddress | null;
type PivotMapper = (pivot: PivotDefinition, owner: SheetId) => PivotDefinition;

/** A recorded pivot whose anchor `deletion` moved to the fallback. */
interface FallbackAnchor {
  readonly deletion: AxisResize;
  /** The pivot before the delete, which the matching insert restores exactly. */
  readonly before: PivotDefinition;
}

export interface HistoryResourceStats {
  readonly undoEntries: number;
  readonly redoEntries: number;
  readonly retainedSnapshots: number;
  /** Engine-reported payload bytes; excludes cloned formula ASTs and JS patch history. */
  readonly retainedSnapshotBytes: number;
}

/**
 * What a person can undo and redo. The engine's `UndoSteps` holds the steps: their order, names and
 * limits, which edits join one step, and what a refusal does. Here are the actions of their parts,
 * each under a number, and how a peer's edits change them.
 */
export class StepHistory implements MovedWithEngine {
  /** Made with the first step: a controller that only rolls back never needs it. */
  private held_steps: UndoSteps | null = null;
  /** The engine that `held_steps` is in. */
  private generation = 0;
  private readonly parts = new Map<number, HistoryPart>();
  /** For {@link walk}: someone else may type thousands of cells between two steps. */
  private lists: StepLists | null = null;
  private last_part = 0;
  /**
   * Recorded pivots whose deleted anchor fell back, keyed by the rebased
   * definition. When the peer undoes the delete, it inserts the same span, which would push the
   * fallback anchor `count` cells past its old place. Any later rewrite replaces
   * the key, so a record only applies while nothing else moved the pivot.
   */
  private readonly fallback_anchors = new WeakMap<PivotDefinition, FallbackAnchor>();

  constructor() {
    moveWithEngine(this);
  }

  /**
   * Record an applied edit named `name`. With `join` from {@link joinToken}, taken right after the
   * previous push, the edit joins that step, so one undo reverts both, as a pivot change, the column
   * widths it fits and the cells its "There's already data here" prompt clears do. A token from
   * before another push, an undo, a redo or a remote operation records a step of its own.
   */
  push(undo: HistoryAction, redo: DocumentOp[], name: string, join?: StepNumber | null): void {
    const steps = this.steps ?? this.new_steps();
    steps.push(
      name,
      this.hold(undo),
      this.hold([{ kind: "patches", patches: redo }]),
      redo.some(moves_cells),
      join ?? undefined,
    );
    this.steps_changed();
  }

  /** Null without steps, and after the engine stopped: the store and its undo are lost then. */
  private get steps(): UndoSteps | null {
    return this.generation === engineGeneration() ? this.held_steps : null;
  }

  private new_steps(): UndoSteps {
    const steps = new (getEngine().UndoSteps)();
    this.held_steps = steps;
    this.generation = engineGeneration();
    this.parts.clear();
    this.lists = null;
    return steps;
  }

  prepareMove(instance: EngineInstance): PreparedMove | null {
    const { steps } = this;
    if (!steps) return null;

    const moved = instance.UndoSteps.fromMemoryState(steps.exportMemoryState());
    return {
      abort: () => moved.free(),
      commit: () => {
        this.held_steps = moved;
        this.lists = null;
        steps.free();
      },
    };
  }

  /** Keeps the parts under new numbers: for each, its number and its bytes. */
  private hold(action: HistoryAction): Uint32Array {
    const pairs = action.flatMap((part) => {
      this.last_part += 1;
      this.parts.set(this.last_part, part);
      return [this.last_part, part.kind === "rangeSnapshot" ? part.byteLength : 0];
    });
    return Uint32Array.from(pairs);
  }

  /** {@link hold} for what is left of parts that are held already, and keep their number. */
  private hold_again(action: HistoryAction): Uint32Array {
    return Uint32Array.from(
      action.flatMap((part) => {
        const known = part.kind === "rangeSnapshot" && this.number_of(part);
        if (!known) return [...this.hold([part])];

        this.parts.set(known, part);
        return [known, part.byteLength];
      }),
    );
  }

  /** The held part with the same stored cells. */
  private number_of(snapshot: RangeSnapshotPart): number | undefined {
    for (const [number, part] of this.parts) {
      if (part.kind === "rangeSnapshot" && part.dispose === snapshot.dispose) return number;
    }
    return undefined;
  }

  /** After each change of the steps. */
  private steps_changed(): void {
    this.lists = null;

    for (const number of this.steps?.takeDropped() ?? []) {
      const part = this.parts.get(number);
      this.parts.delete(number);
      if (part?.kind === "rangeSnapshot") part.dispose();
    }
  }

  private parts_of(numbers: Uint32Array): HistoryPart[] {
    return Array.from(numbers, (number) => {
      const part = this.parts.get(number);
      if (!part) throw new Error("An undo step lost one of its actions");
      return part;
    });
  }

  /** What a commit passes to {@link push} to join the step the last push made; null when none may. */
  get joinToken(): StepNumber | null {
    return this.steps?.openStep() ?? null;
  }

  /** End the join window: a remote operation applied between the two commits. */
  seal(): void {
    this.steps?.closeStep();
  }

  private step_lists(steps: UndoSteps): StepLists {
    const list = (is_undo: boolean) =>
      Array.from(steps_in(steps.fromNewest(is_undo)), (step) => ({
        steps,
        number: step.number,
        hasOthersCells: step.hasOthersCells,
        first: this.parts_of(step.first),
        second: this.parts_of(step.second),
        actions: [...step.first, ...step.second],
      }));

    this.lists ??= { undo: list(true), redo: list(false) };
    return this.lists;
  }

  /**
   * Calls `visit` for each step from the newest to the oldest, first of those that undo takes, then
   * of those that redo takes. The first half of a step is what applies to the sheet as it is; it
   * leads to the sheet that the next older step applies to. `visit` stops the walk with `null`.
   */
  private walk<Carried>(
    newest: Carried,
    visit: (step: WalkedStep, carried: Carried) => Carried | null,
  ): void {
    const { steps } = this;
    if (!steps) return;

    const { undo, redo } = this.step_lists(steps);
    for (const list of [undo, redo]) {
      let carried = newest;
      for (const step of list) {
        const next = visit(step, carried);
        if (next === null) break;
        carried = next;
      }
    }
  }

  /** {@link walk} for a visit that changes the parts of the steps. */
  private rewrite<Carried>(
    newest: Carried,
    visit: (step: WalkedStep, carried: Carried) => Carried | null,
  ): void {
    this.walk(newest, (step, carried) => {
      const next = visit(step, carried);

      const emptied = step.actions.filter((part) => is_empty(this.parts.get(part)));
      if (emptied.length > 0) step.steps.removeEmptied(step.number, Uint32Array.from(emptied));
      return next;
    });

    this.steps_changed();
  }

  /**
   * Move every step past a row or column edit that a peer made: an insert, a delete or a move. A step's undo
   * applies to the sheet right after the step and its redo to the sheet right
   * before it, so the edit is carried back from step to step. The user's own
   * edits, undo and redo move nothing: when their turn comes, the sheet is
   * again as each step left it. `extent` is the sheet's row or column count
   * right after the edit.
   */
  rebaseAxis(edit: AxisChange, extent: number, sheetName: string): void {
    this.seal();

    this.rewrite<CarriedEdits>({ edits: [edit], extent, sheetName }, (step, change) => {
      if (change.edits.length === 0) return null;

      const { steps, number, hasOthersCells: has_others_cells, first, second } = step;
      if (has_others_cells) steps.moveOthersCells(number, edit.sheet, edit_numbers(change.edits));

      const size = size_of([...first, ...second]);
      const crossings: PassedLines[] = [];
      const passed = this.rebase_parts(first, change, crossing_step(crossings));
      if (!passed || !this.rebase_parts(second, passed, returning_step(crossings))) {
        // The steps behind it would write to the wrong cells.
        steps.giveUpFrom(number);
        return null;
      }

      if (size_of([...first, ...second]) < size) steps.markShortened(number);
      return passed;
    });
  }

  /** Leaves out of every step what it would write over the `items` that a peer just wrote. */
  keepPeerItems(items: PeerItems): void {
    this.seal();

    this.rewrite(items, ({ steps, number, first, second }, written) => {
      const keep = (parts: readonly HistoryPart[], before: PeerItems): PeerItems => {
        let after = before;
        for (const part of parts) {
          if (part.kind !== "patches") continue;

          const rest = withoutItemsOfPeer(part.patches, after);
          if (rest.kept.length < part.patches.length) steps.markShortened(number);
          part.patches = rest.kept;
          after = rest.written;
        }
        return after;
      };

      const next = keep(first, written);
      keep(second, next);
      return next;
    });
  }

  /** Writes the name a peer gave `sheet` into the saved formulas. */
  renameSheet(sheet: SheetId, from: string, to: string): void {
    const change: FormulaChange = { kind: "renamed", from, to };

    // Before the user's own rename of the sheet, the steps use the name that one replaced. Before
    // the user added it, the name in a formula stood for no sheet.
    this.walk(change, ({ first, second }) =>
      follow_until_own_change([...first, ...second], sheet, change) ? change : null,
    );
  }

  /** Moves the parts past a peer's edits. Null when one of them has no exact place any more. */
  private rebase_parts(
    parts: readonly HistoryPart[],
    before: CarriedEdits,
    pass_lines: LineStep,
  ): CarriedEdits | null {
    let change = before;
    for (const part of parts) {
      if (part.kind === "patches") {
        const operations = this.rebase_operations(part.patches, change, pass_lines);
        if (!operations) return null;

        part.patches = operations.moved;
        change = operations.change;
        continue;
      }

      if (change.edits.length > 0) {
        part.pieces = pieces_after(snapshot_pieces(part), change.edits);
        part.changes ??= [];
        for (const edit of change.edits) {
          addChange(part.changes, linesChange(edit, change.sheetName));
        }
      }
    }
    return change;
  }

  private rebase_operations(
    operations: readonly DocumentOp[],
    before: CarriedEdits,
    pass_lines: LineStep,
  ): Rebased<DocumentOp> | null {
    const moved: DocumentOp[] = [];
    let change = before;
    for (const operation of operations) {
      if (isLineOperation(operation)) {
        const passed = pass_lines(operation, change);
        if (!passed) return null;

        moved.push(...passed.moved);
        change = passed.change;
        continue;
      }

      if (operation.op === "renameSheet" && operation.sheet === change.edits[0]?.sheet) {
        moved.push(operation);
        change = { ...change, sheetName: operation.name };
        continue;
      }

      // The operations after this one are from before the sheet was added.
      if (operation.op === "removeSheet" && operation.sheet === change.edits[0]?.sheet) {
        moved.push(operation);
        change = { ...change, edits: [] };
        continue;
      }

      let rebased: DocumentOp[] = [operation];
      for (const edit of change.edits) {
        const map_pivot = this.pivot_mapper(edit, change.extent);
        const lines = linesChange(edit, change.sheetName);
        const placed = rebase_patches(rebased, edit, map_pivot);
        if (!placed) return null;

        rebased = placed.map((patch) => withFollowedFormulas(patch, lines));
      }
      moved.push(...rebased);
    }
    return { moved, change };
  }

  private pivot_mapper(edit: AxisChange, extent: number): PivotMapper {
    const { sheet, axis, at } = edit;
    const remap = indexAfterChange(edit);
    // As in the store, a deleted anchor stays inside the sheet, so the entry still applies.
    const anchor_fallback = Math.max(0, Math.min(at, extent - 1));
    const span = isSwap(edit) ? pivotSpanAfterMove(at, edit.first, at + edit.second) : undefined;
    const plan = pivotAxisPlan({ sheet, axis, remap, anchorFallback: anchor_fallback, span });

    // A move deletes no anchor.
    if (isSwap(edit)) return (pivot, owner) => rebasePivot(pivot, owner, plan);

    return (pivot, owner) => {
      const recorded = this.fallback_anchors.get(pivot);
      if (
        recorded &&
        recorded.deletion.sheet === sheet &&
        recorded.deletion.axis === axis &&
        recorded.deletion.at === at &&
        recorded.deletion.delta === -edit.delta
      ) {
        return recorded.before;
      }

      const after = rebasePivot(pivot, owner, plan);
      const anchor = axis === "row" ? pivot.anchor.row : pivot.anchor.col;
      if (owner === sheet && remap(anchor) === null) {
        this.fallback_anchors.set(after, { deletion: edit, before: pivot });
      }
      return after;
    };
  }

  /**
   * The step that undo or redo applies now. {@link applied}, {@link refused} or {@link failed} must
   * follow, except when it is given up.
   */
  take(direction: HistoryDirection): HistoryStep | null {
    const { steps } = this;
    const step = steps && this.step_lists(steps)[direction][0];
    if (!step) return null;

    const { number, first } = step;
    const name = steps.nameOf(number);
    const state = steps.take(direction === "undo");
    if (state === undefined) return null;

    this.lists = null;

    if (state & GIVEN_UP) {
      this.steps_changed();
      return { action: [], name, shortened: true, givenUp: true };
    }

    const others_cells = steps
      .othersSheets(number)
      .flatMap((sheet) => ranges_from(sheet, steps.othersCells(number, sheet)));
    return {
      action: [...first],
      name,
      shortened: (state & SHORTENED) !== 0,
      othersWrote: (state & OTHERS_AFTER) !== 0,
      othersCells: others_cells,
    };
  }

  /**
   * The taken step applied. `done` is what is left of its action, when others' cells were left out
   * for good. `wayBack` leads back to the document before, when others wrote since the step was
   * made: the step may have replaced or deleted that.
   */
  applied(done: HistoryAction | null, wayBack: HistoryAction | null): void {
    this.steps?.finishApplied(
      done && this.hold_again(done),
      wayBack && this.hold(wayBack.filter((part) => !is_empty(part))),
    );
    this.steps_changed();
  }

  /** What {@link refused} will do, for the message that goes with the refusal. */
  afterRefusal({ reason, nextTry: next_try }: StepRefusal): AfterRefusal {
    return AFTER_REFUSAL[this.steps?.afterRefusal(reason, NEXT_TRY[next_try]) ?? 0] ?? "kept";
  }

  /** The taken step was refused. It holds the only copy of what it restores, so it stays if it can. */
  refused({ reason, nextTry: next_try }: StepRefusal): void {
    this.steps?.finishRefused(reason, NEXT_TRY[next_try]);
    this.steps_changed();
  }

  /** The taken step didn't apply, and nothing says why. It stays as it was. */
  failed(): void {
    this.steps?.finishFailed();
    this.steps_changed();
  }

  /**
   * Someone else wrote these cells. Each step keeps them where they are on the
   * sheet that it applies to, so they go back from step to step.
   */
  keepOthersCells(written: readonly Range[]): void {
    const reached = new Map<SheetId, number[]>();

    // The engine keeps them from the top, and adds them fastest in that order.
    const from_the_top: readonly Range[] = written.toSorted(from_top);
    this.walk(from_the_top, ({ number, first, second }, areas) => {
      if (areas.length === 0) return null;

      const parts = [...first, ...second];
      for (const area of areas) {
        if (!can_reach(parts, area)) continue;

        const numbers = reached.get(area.sheet) ?? [];
        numbers.push(number, ...corners(area));
        reached.set(area.sheet, numbers);
      }

      let after = areas;
      for (const part of first) {
        if (part.kind === "patches") after = reachOf(part.patches).moving.reduce(areasAfter, after);
      }
      return after;
    });

    for (const [sheet, numbers] of reached) {
      this.steps?.othersWrote(sheet, Uint32Array.from(numbers));
      // The steps that these cells reach have others' cells now.
      this.lists = null;
    }
  }

  /** Someone else's edit applied. */
  othersWrote(): void {
    this.steps?.othersEdited();
  }

  /** Drops the step that was undone last, which nothing may apply again. */
  forgetUndone(step: StepNumber): void {
    this.steps?.forgetUndone(step);
    this.steps_changed();
  }

  clear(): void {
    this.steps?.clear();
    this.steps_changed();
  }

  dispose(): void {
    this.clear();
    this.steps?.free();
    this.held_steps = null;
  }

  get canUndo(): boolean {
    return this.lastUndo !== null;
  }

  /** The step that the next undo takes. */
  get lastUndo(): StepNumber | null {
    return this.steps?.next(true) ?? null;
  }

  get canRedo(): boolean {
    return this.lastRedo !== null;
  }

  /** The step that the next redo takes. */
  get lastRedo(): StepNumber | null {
    return this.steps?.next(false) ?? null;
  }

  /** On-demand aggregate; retained history never emits per-cell allocation events. */
  getResourceStats(): HistoryResourceStats {
    let retained_snapshots = 0;
    let retained_snapshot_bytes = 0;
    for (const part of this.parts.values()) {
      if (part.kind !== "rangeSnapshot") continue;
      retained_snapshots += 1;
      retained_snapshot_bytes += part.byteLength;
    }
    const lists = this.steps && this.step_lists(this.steps);
    return {
      undoEntries: lists?.undo.length ?? 0,
      redoEntries: lists?.redo.length ?? 0,
      retainedSnapshots: retained_snapshots,
      retainedSnapshotBytes: retained_snapshot_bytes,
    };
  }
}

interface WalkedStep {
  readonly steps: UndoSteps;
  readonly number: StepNumber;
  readonly hasOthersCells: boolean;
  readonly first: readonly HistoryPart[];
  readonly second: readonly HistoryPart[];
  /** The numbers of all its parts. */
  readonly actions: readonly number[];
}

/** The newest step is first. */
interface StepLists {
  readonly undo: readonly WalkedStep[];
  readonly redo: readonly WalkedStep[];
}

/** Reads what `UndoSteps.fromNewest` gives; `first` and `second` are numbers of parts. */
function* steps_in(numbers: Uint32Array) {
  let at = 0;
  const next = () => numbers[at++] ?? 0;
  const actions = () => {
    const count = next();
    at += count;
    return numbers.subarray(at - count, at);
  };

  while (at < numbers.length) {
    yield { number: next(), hasOthersCells: next() === 1, first: actions(), second: actions() };
  }
}

function is_empty(part: HistoryPart | undefined): boolean {
  return part?.kind === "patches" ? part.patches.length === 0 : part?.pieces?.length === 0;
}

const corners = ({ start, end }: Range) => [start.row, start.col, end.row, end.col];

const from_top = (a: Range, b: Range) =>
  a.start.row - b.start.row ||
  a.start.col - b.start.col ||
  a.end.row - b.end.row ||
  a.end.col - b.end.col;

function ranges_from(sheet: SheetId, numbers: Uint32Array): Range[] {
  return Array.from({ length: numbers.length / 4 }, (_, index) => {
    const [top = 0, left = 0, bottom = 0, right = 0] = numbers.subarray(index * 4);
    return { sheet, start: { row: top, col: left }, end: { row: bottom, col: right } };
  });
}

function edit_numbers(edits: ChangeSequence): Uint32Array {
  return Uint32Array.from(
    edits.flatMap((edit) =>
      lineEditNumbers(edit.axis === "row" ? "row" : "column", formulaEdit(edit)),
    ),
  );
}

/** The cells and lines that parts name, to see whether a peer's edit took some of them. */
function size_of(parts: readonly HistoryPart[]): number {
  let size = 0;
  const count = (operation: DocumentOp): void => {
    const range = editedCells(operation);
    if (range) size += cellCount(range);
    else size += isResizeOperation(operation) ? Math.abs(axisResize(operation).delta) : 1;
  };
  for (const part of parts) {
    if (part.kind === "patches") part.patches.forEach(count);
    else for (const { range } of snapshot_pieces(part)) size += cellCount(range);
  }
  return size;
}

/** False when it met the user's own rename of `sheet`. */
function follow_until_own_change(
  parts: readonly HistoryPart[],
  sheet: SheetId,
  change: FormulaChange,
): boolean {
  for (const part of parts) {
    if (part.kind === "rangeSnapshot") {
      part.changes ??= [];
      addChange(part.changes, change);
      continue;
    }

    const own = part.patches.findIndex(
      (patch) =>
        (patch.op === "renameSheet" || patch.op === "removeSheet") && patch.sheet === sheet,
    );
    const passed = own < 0 ? part.patches.length : own;
    part.patches = part.patches.map((patch, index) =>
      index < passed ? withFollowedFormulas(patch, change) : patch,
    );

    if (own >= 0) return false;
  }

  return true;
}

type RangeSnapshotPart = Extract<HistoryPart, { kind: "rangeSnapshot" }>;

function snapshot_pieces(part: RangeSnapshotPart): readonly RangePiece[] {
  return part.pieces ?? [wholeRange(part.range)];
}

function pieces_after(pieces: readonly RangePiece[], edits: ChangeSequence): readonly RangePiece[] {
  let left = pieces;
  for (const edit of edits) left = left.flatMap((piece) => piecesAfterChange(piece, edit));
  return left;
}

function snapshot_patches(
  part: RangeSnapshotPart,
  preparation: TransactionPreparation | undefined,
): DocumentOp[] {
  const { changes = [] } = part;
  const followed = (patch: DocumentOp) => changes.reduce(withFollowedFormulas, patch);

  const [first, ...others] = snapshot_pieces(part);
  if (!first) return [];

  if (others.length === 0 && cellCount(first.range) === cellCount(part.range)) {
    return [followed(part.toPatch(first.range, preparation))];
  }

  const whole = part.toPatch(part.range);
  return [first, ...others].map((piece) => followed(blockPiece(whole, piece)));
}

export function materializeHistoryAction(
  action: HistoryAction,
  preparation?: TransactionPreparation,
): DocumentOp[] {
  const patches: DocumentOp[] = [];
  for (const part of action) {
    if (part.kind === "patches") patches.push(...part.patches);
    else patches.push(...snapshot_patches(part, preparation));
  }
  return patches;
}

/** Whether an operation changes on which row or column cells lie. */
function moves_cells_on_sheet(operation: DocumentOp): boolean {
  return isAxisEdit(operation) || operation.op === "moveCells" || operation.op === "permuteRows";
}

/** Whether an operation changes on which row, column or sheet cells lie. */
function moves_cells(operation: DocumentOp): boolean {
  return (
    moves_cells_on_sheet(operation) ||
    operation.op === "addSheet" ||
    operation.op === "removeSheet" ||
    operation.op === "renameSheet"
  );
}

/** Whether one of the parts can write, move or delete cells of `area`. */
function can_reach(parts: readonly HistoryPart[], area: Range): boolean {
  const reached = (operations: readonly DocumentOp[]): boolean => {
    const { written } = reachOf(operations);
    const range = written?.get(area.sheet);
    return written === null || (range !== undefined && rangesIntersect(range, area));
  };

  return parts.some((part) =>
    part.kind === "patches"
      ? reached(part.patches)
      : snapshot_pieces(part).some(({ range }) => rangesIntersect(range, area)),
  );
}

/** For the half of a step that applies to the sheet as it is now. */
function crossing_step(crossings: PassedLines[]): LineStep {
  return (operation, change) => {
    const crossing = crossLines(operation, change.edits);
    if (!crossing) return null;

    crossings.push({ crossing, before: change });
    const { own, ours_after, theirs_after } = crossing;
    const is_along = change.edits.some(
      (edit) => edit.sheet === own.sheet && edit.axis === own.axis,
    );
    const added = ours_after.reduce((sum, ours) => sum + (isSwap(ours) ? 0 : ours.delta), 0);
    return {
      moved: movedOperations(operation, crossing),
      change: {
        ...change,
        edits: theirs_after,
        extent: change.extent + (is_along ? added : 0),
      },
    };
  };
}

/** For the other half, which takes the same operations back, last one first. */
function returning_step(crossings: PassedLines[]): LineStep {
  return (operation) => {
    const passed = crossings.pop();
    if (!passed) throw new Error("An undo step and its redo change different rows or columns");
    return { moved: movedReverse(operation, passed.crossing), change: passed.before };
  };
}

function address_mapper(edit: AxisChange): AddressMapper {
  const remap = indexAfterChange(edit);
  return (addr) => rebase_addr(addr, edit.sheet, edit.axis, remap);
}

/** Null when the edit deleted a corner of the range, or moved lines in it or out of it. */
function rebase_range(range: Range, edit: AxisChange): Range | null {
  if (isSwap(edit)) {
    const [whole, ...others] = piecesAfterChange(wholeRange(range), edit);
    return whole && others.length === 0 ? whole.range : null;
  }

  const map_addr = address_mapper(edit);
  const start = map_addr({ sheet: range.sheet, ...range.start });
  const end = map_addr({ sheet: range.sheet, ...range.end });
  if (!start || !end) return null;
  return {
    sheet: start.sheet,
    start: { row: start.row, col: start.col },
    end: { row: end.row, col: end.col },
  };
}

/** A cut whose cells and target `edit` left in one piece each; null when it took one of them apart. */
function cut_after(patch: MoveCellsOperation, edit: AxisChange): MoveCellsOperation | null {
  const whole_after = (range: Range): Range | null => {
    const [first, ...others] = piecesAfterChange(wholeRange(range), edit);
    return first && others.length === 0 && cellCount(first.range) === cellCount(range)
      ? first.range
      : null;
  };

  if (!movedCellBounds(patch).every(whole_after)) return null;

  const range = whole_after(normalizedRange(patch.range));
  const target = whole_after(movedBlock(patch));
  return range && target && { ...patch, range, to: { sheet: target.sheet, ...target.start } };
}

/** Null when a peer's edit took apart what an operation moves, so that it has no exact place. */
function rebase_patches(
  patches: readonly DocumentOp[],
  edit: AxisChange,
  map_pivot: PivotMapper,
): DocumentOp[] | null {
  const map_addr = address_mapper(edit);
  const out: DocumentOp[] = [];
  for (const packed of patches) {
    const patch: DocumentOp =
      packed.op === "restoreBlock"
        ? { op: "setBlock", range: packed.range, block: decodeRestoreBlock(packed) }
        : packed;

    switch (patch.op) {
      case "set": {
        const addr = map_addr(patch.addr);
        if (addr) out.push({ ...patch, addr });
        break;
      }

      case "setRange":
      case "setBlock":
      case "setRangeStyle":
      case "clearRange":
        out.push(...operationPieces(patch, piecesAfterChange(wholeRange(patch.range), edit)));
        break;

      case "permuteRows":
        out.push(...(rowOrderAfter(patch, edit) ?? []));
        break;

      case "moveCells": {
        const cut = cut_after(patch, edit);
        if (!cut) return null;
        out.push(cut);
        break;
      }

      case "setColumn": {
        const addr = map_addr({ sheet: patch.sheet, row: 0, col: patch.col });
        if (addr) out.push({ ...patch, col: addr.col });
        break;
      }

      case "addTable": {
        const range = rebase_range(patch.table.range, edit);
        if (range && columnCount(range) === patch.table.columns.length) {
          out.push({ ...patch, table: { ...patch.table, range } });
        }
        break;
      }

      case "updateTable": {
        if (!patch.patch.range) {
          out.push(patch);
          break;
        }
        const range = rebase_range(patch.patch.range, edit);
        const { columns } = patch.patch;
        if (range && (columns === undefined || columnCount(range) === columns.length)) {
          out.push({ ...patch, patch: { ...patch.patch, range } });
        }
        break;
      }

      case "setPivot":
        out.push({ ...patch, pivot: map_pivot(patch.pivot, patch.sheet) });
        break;

      case "setRowMeta":
      case "setSheetMeta":
      case "setValidationRule":
      case "setNamedRange": {
        const moved = settingsAfterEdit(patch, edit);
        if (moved) out.push(moved);
        break;
      }

      case "setNote":
      case "addMerge":
      case "removeMerge":
      case "setHyperlink":
      case "setProtectedRange":
      case "setSpillHolders": {
        const axis = edit.axis === "row" ? "row" : "column";
        const numbers = Uint32Array.from(lineEditNumbers(axis, formulaEdit(edit)));
        const moved = objectOperationAfterEdit(patch, edit.sheet, numbers);
        if (moved) out.push(moved);
        break;
      }

      default:
        out.push(patch);
    }
  }

  return out;
}

function rebase_addr(
  addr: CellAddress,
  sheet: SheetId,
  axis: "row" | "col",
  remap: (index: number) => number | null,
): CellAddress | null {
  if (addr.sheet !== sheet) return addr;

  const index = remap(axis === "row" ? addr.row : addr.col);
  if (index === null) return null;
  return axis === "row" ? { ...addr, row: index } : { ...addr, col: index };
}
