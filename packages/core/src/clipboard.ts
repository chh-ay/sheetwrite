import type { CopiedConditionalFormat, CopiedNote } from "./paste-rules.js";
import type { CellHyperlink, CellScalar, CellValue } from "./types/cell.js";
import type { Range } from "./types/coordinates.js";
import type { Style } from "./types/style.js";
import type { CopiedValidation } from "./validation-transfer.js";

/**
 * One copied cell in an internal clipboard snapshot: its source value (a formula
 * whose src is preserved, or a literal), the scalar it resolved to at copy time
 * (used by paste-values), and the style painted on it.
 */
export interface ClipboardCell {
  value: CellValue;
  resolved: CellScalar;
  /** What the cell showed: its own format, or that of its column. */
  style: Style;
}

/**
 * Richer-than-TSV snapshot captured on every copy/cut. Paste reuses it —
 * re-anchoring formulas and carrying styles — only when the clipboard payload
 * carries the unguessable in-memory token the controller wrote with it. Any
 * other payload, including a Sheetwrite payload with a different token, pastes
 * as inert external data.
 */
export interface ClipboardSnapshot {
  /** Top-left source cell in data coordinates — the formula re-anchor origin. */
  anchor: { row: number; col: number };
  /** Row-major copied cells in the source's view order. */
  cells: ClipboardCell[][];
  /** Fully-contained source hyperlinks; source ranges retain stable data coordinates. */
  hyperlinks: CellHyperlink[];
  /**
   * The data validation rules over the copied cells, cut to them, which a
   * paste in this grid lands with the cells, as Excel's does.
   */
  validation?: readonly CopiedValidation[];
  /** The TSV written to the system clipboard as its plain-text flavor. */
  tsv: string;
  /** True when produced by cut; only the grid that cut the cells moves them on paste. */
  cut: boolean;
  /**
   * The copied cells in data rows, for Paste Link and the copied notes and
   * rules; null when a sorted view splits them or the payload is foreign.
   */
  source?: Range | null;
  /** Notes of the copied cells. */
  notes?: readonly CopiedNote[];
  /** The parts of conditional formats over the copied cells. */
  conditionalFormats?: readonly CopiedConditionalFormat[];
  /** Widths of the copied columns, for Paste Special's Column widths. */
  columnWidths?: readonly number[];
}
