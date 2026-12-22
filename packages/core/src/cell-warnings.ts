/**
 * Background error checking: which cells of the painted window get a green
 * triangle. The engine has the rules (`crates/engine/src/warnings.rs`); this
 * asks it once a window has settled, so that no frame waits for the answer.
 */
import { isEngineFamilyLoaded, onEngineFamilies, requestEngineFamily } from "./engine.js";
import type { PaintedCells, PaintedView } from "./read-window-controller.js";
import type { SheetId } from "./types/coordinates.js";

/** Why Excel marks a cell; the numbers are the engine's. */
export const enum WarningKind {
  ErrorValue = 1,
  ShortYear = 2,
  NumberAsText = 3,
  InconsistentFormula = 4,
  OmittedCells = 5,
  EmptyReference = 6,
}

/** Excel's rules that are on by default: all but a reference to empty cells. */
const DEFAULT_RULES =
  (1 << WarningKind.ErrorValue) |
  (1 << WarningKind.ShortYear) |
  (1 << WarningKind.NumberAsText) |
  (1 << WarningKind.InconsistentFormula) |
  (1 << WarningKind.OmittedCells);

/** Long enough that a scroll or a run of edits asks once, short enough to look immediate. */
const SETTLE_MS = 100;

/** A marked cell, by its sheet row and column. */
export interface MarkedCell {
  readonly row: number;
  readonly col: number;
  readonly kind: WarningKind;
}

const NO_CELLS: readonly MarkedCell[] = [];

interface CellWarningsDeps {
  enabled: () => boolean;
  activeSheet: () => SheetId;
  /** The rows and columns of the last paint. */
  paintedCells: () => PaintedCells;
  paintedView: () => PaintedView | null;
  /** Changes with the content of the painted cells. */
  contentVersion: () => number;
  read: (
    sheet: SheetId,
    rows: Uint32Array,
    cols: Uint32Array,
    rules: number,
  ) => Uint8Array | undefined;
  onChange: () => void;
}

/** What the last question was about; the same window with the same content needs no second one. */
interface AskedWindow {
  readonly sheet: SheetId;
  readonly content_version: number;
  readonly content_top: number;
  readonly scroll_left: number;
  readonly width: number;
  readonly height: number;
}

export class CellWarnings {
  private marked: readonly MarkedCell[] = NO_CELLS;
  private marked_sheet: SheetId | null = null;
  private asked: AskedWindow | null = null;
  private timer: number | undefined;
  private stop_family_wait: (() => void) | undefined;

  constructor(private readonly deps: CellWarningsDeps) {}

  /** The marked cells of the painted window, in no particular order. */
  cells(): readonly MarkedCell[] {
    return this.marked_sheet === this.deps.activeSheet() ? this.marked : NO_CELLS;
  }

  kindAt(row: number, col: number): WarningKind | undefined {
    return this.cells().find((cell) => cell.row === row && cell.col === col)?.kind;
  }

  /** After each paint; asks again when the paint showed other cells or other content. */
  painted(): void {
    if (!this.deps.enabled()) {
      this.show(NO_CELLS);
      return;
    }

    const view = this.deps.paintedView();
    if (!view) return;

    const painted: AskedWindow = {
      sheet: this.deps.activeSheet(),
      content_version: this.deps.contentVersion(),
      content_top: view.contentTop,
      scroll_left: view.scrollLeft,
      width: view.scrollerWidth,
      height: view.scrollerHeight,
    };
    if (this.asked && is_same_window(this.asked, painted)) return;

    this.asked = painted;
    // The first change starts the wait, so that a sheet that changes all the time is still checked.
    this.timer ??= window.setTimeout(() => {
      this.timer = undefined;
      this.read();
    }, SETTLE_MS);
  }

  destroy(): void {
    window.clearTimeout(this.timer);
    this.stop_family_wait?.();
  }

  private read(): void {
    if (!isEngineFamilyLoaded("warnings")) {
      this.wait_for_family();
      return;
    }

    const { rows, cols } = this.deps.paintedCells();
    const sheet = this.deps.activeSheet();
    const kinds = this.deps.read(sheet, rows, cols, DEFAULT_RULES);
    if (!kinds) return;

    const marked: MarkedCell[] = [];
    for (let index = 0; index < kinds.length; index++) {
      const kind = kinds[index]!;
      if (kind === 0) continue;

      const row = rows[Math.trunc(index / cols.length)]!;
      marked.push({ row, col: cols[index % cols.length]!, kind });
    }

    this.marked_sheet = sheet;
    this.show(marked);
  }

  private wait_for_family(): void {
    this.stop_family_wait ??= onEngineFamilies(() => {
      if (!isEngineFamilyLoaded("warnings")) return;

      this.stop_family_wait?.();
      this.stop_family_wait = undefined;
      this.read();
    });
    requestEngineFamily("warnings");
  }

  private show(marked: readonly MarkedCell[]): void {
    const is_still_empty = marked.length === 0 && this.marked.length === 0;
    if (is_still_empty) return;

    this.marked = marked;
    this.deps.onChange();
  }
}

function is_same_window(one: AskedWindow, other: AskedWindow): boolean {
  return (
    one.sheet === other.sheet &&
    one.content_version === other.content_version &&
    one.content_top === other.content_top &&
    one.scroll_left === other.scroll_left &&
    one.width === other.width &&
    one.height === other.height
  );
}
