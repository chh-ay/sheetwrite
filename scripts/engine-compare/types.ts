import type { DataModel } from "../../packages/core/src/types/data-model.js";
import type { ExternalLink } from "../../packages/core/src/types/external-link.js";
import type { PivotDefinition } from "../../packages/core/src/types/pivot.js";

/**
 * One cell as an input states it: a literal, `{ f }` a formula, `{ e }` an
 * error constant by its engine slot, `{ n }` a number JSON cannot hold.
 */
export type CellInput =
  | number
  | string
  | boolean
  | null
  | { f: string }
  | { e: number }
  | { n: "-0" };

export type Axis = "rows" | "cols";
export type Storage = "dense" | "paged";
export type WriteMethod = "cells" | "block" | "columns" | "sparse" | "page";

export interface Rect {
  row: number;
  col: number;
  rows: number;
  cols: number;
}

export type NameTarget = { formula: string } | { sheet: number; rect: Rect };

/** A conditional-format rule: a kind of `CONDITIONAL_*` in core's wire tags, with its operands. */
export interface ConditionalRule {
  kind: number;
  number: number;
  /** The text or the formula to compare with; a formula is written for the first area's corner. */
  text: string;
  flags: number;
  areas: Rect[];
}

export type Query =
  | { kind: "search"; sheet: number; text: string; whole: boolean; formulas: boolean }
  | { kind: "filter"; sheet: number; col: number; criterion: string }
  | { kind: "order"; sheet: number; cols: number[]; ascending: number[] }
  | { kind: "distinct"; sheet: number; col: number }
  | { kind: "aggregate"; sheet: number; col: number; operation: number }
  | { kind: "region"; sheet: number; row: number; col: number }
  | { kind: "edge"; sheet: number; row: number; col: number; down: number; right: number };

/**
 * One step of a case. A sheet is named by its position among the sheets the
 * case adds, so a step stays valid whatever handles a build gives out.
 */
/** Something a sheet of core's document carries besides its cells. */
export type SheetPart =
  | { kind: "note"; row: number; col: number; text: string }
  | { kind: "merge"; rect: Rect }
  | { kind: "row"; row: number; height?: number; hidden?: boolean }
  | { kind: "column"; col: number; width: number }
  | { kind: "groups"; groups: { start: number; end: number; collapsed: boolean }[] }
  | { kind: "filter"; rect: Rect }
  | { kind: "viewSort"; col: number; ascending: boolean }
  | { kind: "rule"; rect: Rect; above: number }
  | { kind: "validation" | "link" | "protection"; id: string; rect: Rect };

export type Step =
  /** Only core's document has parts, so the engine's own cases never take this step. */
  | { op: "part"; sheet: number; part: SheetPart }
  | { op: "limits"; dense: number; local: number }
  | { op: "sheet"; name: string; rows: number; cols: number; storage: Storage }
  | {
      op: "write";
      sheet: number;
      row: number;
      col: number;
      cells: CellInput[][];
      how: WriteMethod;
      style?: number;
      /** The formulas are as Excel stored them before dynamic arrays. */
      legacy?: boolean;
    }
  | {
      /** Copies a formula written for the cell (`row`, `col`) to every cell of `rect`. */
      op: "fill";
      sheet: number;
      row: number;
      col: number;
      formula: string;
      rect: Rect;
      how: Exclude<WriteMethod, "page">;
    }
  | { op: "rules"; sheet: number; rules: ConditionalRule[] }
  | { op: "clear"; sheet: number; rect: Rect; contents: boolean; style: boolean }
  | { op: "insert"; axis: Axis; sheet: number; at: number; count: number }
  | { op: "delete"; axis: Axis; sheet: number; at: number; count: number }
  | { op: "moveAxis"; axis: Axis; sheet: number; from: number; count: number; to: number }
  | {
      op: "moveCells";
      sheet: number;
      rect: Rect;
      toSheet: number;
      toRow: number;
      toCol: number;
      shift: boolean;
    }
  | { op: "sort"; sheet: number; rect: Rect; keys: { col: number; ascending: boolean }[] }
  | { op: "removeSheet"; sheet: number }
  | { op: "restoreSheet"; sheet: number }
  | { op: "renameSheet"; sheet: number; name: string }
  | { op: "orderSheets"; order: number[] }
  | { op: "name"; name: string; scope: number | null; target: NameTarget }
  | { op: "removeName"; name: string; scope: number | null }
  | {
      op: "table";
      id: string;
      name: string;
      sheet: number;
      rect: Rect;
      header: boolean;
      totals: boolean;
      columns: string[];
    }
  | { op: "removeTable"; id: string }
  | { op: "pivots"; sheet: number; pivots: PivotDefinition[] }
  | { op: "model"; model: DataModel }
  | { op: "links"; links: ExternalLink[] }
  | { op: "hide"; sheet: number; manual: number[]; kept: number[] | null }
  | { op: "blockers"; sheet: number; bounds: number[] }
  | { op: "iterate"; enabled: boolean; iterations: number; change: number }
  | { op: "undo" }
  | { op: "redo" }
  | { op: "tick"; serial: number }
  | { op: "acknowledge" }
  | { op: "transfer" }
  | { op: "query"; query: Query }
  | { op: "preview"; sheet: number; row: number; col: number; formula: string }
  | { op: "text"; formulas: string[] };

export type StepOp = Step["op"];

export type CaseFamily =
  | "conformance"
  | "workbook"
  | "function"
  | "nested"
  | "copied"
  | "numbers"
  | "patterns"
  | "searches"
  | "long"
  | "edit"
  | "surface";

/** What Excel shows in one cell after a step, from a reviewed capture. */
export interface ExcelResult {
  step: number;
  sheet: number;
  row: number;
  col: number;
  /** The value in the form `values` observations use. */
  value: string;
  source: string;
}

export interface EngineCase {
  id: string;
  family: CaseFamily;
  steps: Step[];
  /**
   * How many first steps build the workbook, when each later step stands
   * alone, so a difference at one does not explain the next.
   */
  setup?: number;
  excel?: ExcelResult;
}

/**
 * What is compared after a step, most telling first: a difference in
 * `values` usually explains one in `changed`, not the other way round.
 */
export const ASPECTS = [
  "values",
  "spills",
  "formats",
  "blocked",
  "saved",
  "names",
  "pivots",
  "circular",
  "changed",
  "returns",
] as const;
export type Aspect = (typeof ASPECTS)[number];

/** One aspect of the engine's state: a readable value for each address or label. */
export type Facts = Record<string, string>;
export type Observation = Record<Aspect, Facts>;

/** A state the engine should have reached and did not, whatever another build does. */
export interface Inconsistency {
  step: number;
  check: CheckName;
  where: string;
  expected: string;
  actual: string;
}

export const CHECKS = {
  undo: "undo returns to the state before the edit",
  redo: "redo returns to the state after the edit",
  recalculate: "recalculating every formula changes no value",
  transfer: "a store rebuilt from its memory state shows the same values",
  reload: "a new workbook built from the saved cells shows the same values",
  storage: "paged sheets show the values dense sheets show",
  reads: "the single-cell, batched and window reads agree",
  report: "every cell whose value changed is in the change report",
  preview: "a formula's preview equals its result in the cell",
  xlsx: "a formula written to XLSX spelling and back is unchanged",
} as const;
export type CheckName = keyof typeof CHECKS;

/** How a run ended before its last step. */
export type Failure =
  | { kind: "trap"; step: number; message: string }
  | { kind: "exception"; step: number; message: string }
  | { kind: "hang"; step: number; message: string }
  | { kind: "exit"; step: number; message: string };

/** Part of a sheet to read after a step. */
export interface ReadArea {
  step: number;
  sheet: number;
  rect: Rect;
}

export interface AreaReading {
  values: Facts;
  /** The range the area's first cell spills over. */
  spill?: string;
  /** Whether the step entered a formula that the engine refused. */
  refused: boolean;
  /** An earlier edit that was refused or formula that can't be read, so the area isn't the recorded one. */
  notDone?: string;
}

export interface CaseRun {
  /** One hash per aspect for each step that ran, in `ASPECTS` order. */
  hashes: string[][];
  /** The full observations of the steps the request asked for, by step. */
  details: Record<number, Observation>;
  inconsistencies: Inconsistency[];
  /** Reads of a sheet too large to read whole. */
  partlyRead: number;
  /** What the areas of the request showed, in its order; shorter when the run failed. */
  readings?: AreaReading[];
  /** Why the areas can't be judged: the steps or areas don't fit the sheet, whatever the build does. */
  unfit?: string;
  failure?: Failure;
  /** The exported functions and store methods called for the first time in the process. */
  called: string[];
}

/** What a build offers. */
export interface Surface {
  /** The version of the case and observation shapes its worker speaks. */
  protocol: number;
  /** The exported functions, and the store's methods as `CellStore.…`. */
  exports: string[];
  formulas: string[];
  /** Whether core's window reader reads this build's windows. */
  window: boolean;
}

/** Raise this when a step, an observation or what a step does changes. */
export const PROTOCOL = 3;
