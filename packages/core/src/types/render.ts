// Theme, cell-renderer, layout, viewport, and backend contracts.
// No runtime values live here.

import type { CellScalar, Column } from "./cell.js";
import type { PaintedStyle } from "./painted-style.js";
import type { PaintedWindow } from "./store.js";

/**
 * Resolved colors, typography and geometry for painting the canvas and colouring
 * the built-in controls. `accent` defaults to `#00744f` (`#3edc9b` in the dark
 * theme); CSS can set it with `--sheetwrite-accent`.
 */
export interface Theme {
  /** Canvas font shorthand used for unstyled cells. */
  font: string;
  /** CSS color painted behind body cells. */
  bg: string;
  /** CSS color used for unstyled cell text. */
  fg: string;
  /** CSS color used for cell grid lines. */
  gridLine: string;
  /**
   * CSS color of a cell border with no color of its own: Excel's Automatic,
   * black on a light sheet and light on a dark one.
   */
  automaticBorder: string;
  /** CSS color painted behind column and row headers. */
  headerBg: string;
  /** CSS color used for column letters and row numbers. */
  headerFg: string;
  /**
   * CSS color for accents in the built-in controls: primary buttons, checked
   * boxes, pressed toggles, focus rings and the active ribbon tab. Header
   * text keeps `headerFg`.
   */
  accent: string;
  /** CSS color painted over the selected region. */
  selection: string;
  /** CSS color used for the active selection outline. */
  selectionBorder: string;
  /**
   * CSS color of the fill handle at the selection's bottom-right corner.
   * Without it the handle takes `selectionBorder`.
   */
  fillHandle?: string;
  /** Default data-row height in unzoomed CSS pixels. */
  rowHeight: number;
  /** Column-header height in unzoomed CSS pixels. */
  headerHeight: number;
  /** Width of the left row-number gutter (0 hides it). */
  rowHeaderWidth: number;
  /** Fill behind a search match. */
  searchMatch: string;
  /** Fill/outline for the active (current) search match. */
  searchActiveMatch: string;
  /** Fill for cells highlighted via Grid.highlightCells. */
  highlight: string;
}

/** Read-only cell value and screen geometry supplied to a custom renderer. */
export interface CellPaintContext {
  /** The value the cell shows. */
  value: CellScalar;
  /** Left edge of the cell on the canvas, in CSS pixels. */
  x: number;
  /** Top edge of the cell on the canvas, in CSS pixels. */
  y: number;
  /** Width of the cell in CSS pixels. */
  w: number;
  /** Height of the cell in CSS pixels. */
  h: number;
  /** The grid's current theme. */
  theme: Theme;
  /** How the cell looks, with conditional formats: colors as `#rrggbb`, sizes in CSS pixels. */
  style: PaintedStyle;
}

/** Custom cell renderer hooks for the main-thread canvas or retained DOM overlay. */
export interface CellRenderer {
  /** Paints the cell on the grid's canvas; drawing is clipped to the cell. */
  canvas?(ctx: CanvasRenderingContext2D, c: CellPaintContext): void;
  /** Creates a fresh, detached element uniquely owned by one retained DOM cell. */
  dom?(c: CellPaintContext): HTMLElement;
  /** Updates a retained element after its value, style, theme, or geometry changes. */
  update?(element: HTMLElement, c: CellPaintContext): void;
  /** Runs immediately before a retained element is removed or replaced. */
  destroy?(element: HTMLElement): void;
}

export interface RenderLayout {
  columns: readonly Column[];
  /** Per column with a `headerStyle`: how its header looks. The others are bold and centered. */
  headerLooks?: readonly (PaintedStyle | undefined)[];
  rowHeight: number;
  headerHeight: number;
  /** Grid zoom used to scale base-unit per-cell typography exactly once. */
  zoom?: number;
  totalRows: number;
  /** Merged cell regions in display-row space (empty under sort/filter). */
  merges?: ReadonlyArray<{ r0: number; c0: number; r1: number; c1: number }>;
  /** Columns whose registered renderer owns cell content in the DOM overlay. */
  domRendererColumns?: Uint8Array;
  /**
   * The sheet shows right to left (`Sheet.rightToLeft`). The frame still
   * paints left to right, for the grid to mirror on screen; text is drawn
   * mirrored, so it reads as usual once the frame is.
   */
  rightToLeft?: boolean;
}

export interface Viewport {
  scrollTop: number;
  scrollLeft: number;
  width: number;
  height: number;
  /** Content/layout/theme revision; unchanged for pure scroll. */
  contentRevision?: number;
  /**
   * Per-row geometry for the rows currently painted, aligned to the window's
   * row range (index 0 is the window's first row). Tops are in content space
   * (sheet coordinates, before subtracting `scrollTop`); heights are per row.
   * Present when row heights are non-uniform; when omitted the renderer falls
   * back to the uniform `Theme.rowHeight`.
   */
  rowTops?: Float64Array;
  rowHeights?: Float64Array;
  /**
   * Row header labels for the painted rows, window-aligned like `rowTops`.
   * Present while a filter or hidden rows hide rows: the headers then show
   * each row's sheet number, as Excel does, not its view position.
   */
  rowNumbers?: Uint32Array;
  /**
   * The zero-based, end-inclusive sheet rows of an AutoFilter's list below its
   * header while a filter is on. Their row numbers paint in
   * `Theme.selectionBorder`, as Excel shows a filtered list's numbers in blue.
   */
  filteredRows?: { start: number; end: number };
  /**
   * The header cells in view that hold a filter button: an AutoFilter's
   * header row and a pivot's field captions, each as a view row and its
   * first and last columns. Their text lays out in a box that ends before
   * the filter button, as in Excel.
   */
  filterHeaders?: readonly FilterHeaderSpan[];
  /** The row selection column's checkboxes, while `GridOptions.rowSelection` is on. */
  rowChecks?: RowChecks;
}

/**
 * The row selection column (`GridOptions.rowSelection`): the checkboxes at
 * the start of the row header, each row's state window-aligned like
 * `Viewport.rowNumbers`, and the select-all box in the corner above them.
 */
export interface RowChecks {
  /** The column's width in CSS pixels, at the start of `Theme.rowHeaderWidth`. */
  readonly width: number;
  /** Per painted row: 0 unchecked, 1 checked, 2 no checkbox (an AutoFilter's header row). */
  readonly states: Uint8Array;
  /** The select-all box: 0 none checked, 1 every row it covers checked, 2 some (mixed). */
  readonly all: 0 | 1 | 2;
  /** The window index of the row whose checkbox has the keyboard focus, or -1. */
  readonly focus: number;
  /** The select-all box has the keyboard focus. */
  readonly allFocused: boolean;
}

/** A run of header cells with filter buttons: one view row, from `start` to `end` columns. */
export interface FilterHeaderSpan {
  readonly row: number;
  readonly start: number;
  readonly end: number;
}

/** One frozen-pane paint: a window plus the clip rect and scroll offsets it paints with. */
export interface PanePaint {
  view: PaintedWindow;
  /** Viewport-space clip rectangle for this pane. */
  clip: { x: number; y: number; w: number; h: number };
  /** Vertical scroll offset this pane paints with (0 for pinned rows). */
  scrollTop: number;
  /** Horizontal scroll offset this pane paints with (0 for pinned columns). */
  scrollLeft: number;
  /** Per-pane row geometry (window-aligned), like Viewport.rowTops/rowHeights. */
  rowTops?: Float64Array;
  rowHeights?: Float64Array;
  /** Per-pane row header labels, like `Viewport.rowNumbers`. */
  rowNumbers?: Uint32Array;
  /** The filtered list's rows, like `Viewport.filteredRows`. */
  filteredRows?: { start: number; end: number };
  /** The filter button header cells, like `Viewport.filterHeaders`. */
  filterHeaders?: readonly FilterHeaderSpan[];
  /** The row selection column, like `Viewport.rowChecks`. */
  rowChecks?: RowChecks;
}

export interface Renderer {
  mount(host: HTMLElement, theme: Theme): void;
  setLayout(layout: RenderLayout): void;
  setViewport(viewport: Viewport): void;
  /** Paint a window. The renderer never touches the store. */
  paint(view: PaintedWindow): void;
  /**
   * Paint one frame as clipped frozen panes (corner/top/left/body). Present on
   * the built-in renderers; the grid falls back to `paint` when absent or when
   * nothing is frozen. `divider` marks the freeze boundary lines to draw.
   */
  paintPanes?(panes: readonly PanePaint[], divider: { x: number | null; y: number | null }): void;
  setTheme(theme: Theme): void;
  setRenderers(renderers: ReadonlyMap<string, CellRenderer>): void;
  /**
   * Drop caches the renderer can build again (for example decoded strings).
   * The grid calls it from `Grid.trimMemory` and then paints a freshly read
   * window. Optional: a renderer without such caches omits it.
   */
  trimMemory?(): void;
  destroy(): void;
}

/** Header semantics used by the retained canvas and accessibility mirror. */
export type GridPresentation = "spreadsheet" | "data-grid";
