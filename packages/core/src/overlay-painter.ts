// `OverlayPainter`: the DOM drawn over the canvas: the selection and its fill
// handle, the cut marching ants, search matches, highlights, collaborators'
// presence and names, notes' markers and the validation input message. It
// keeps pools of elements and repaints only what changed since its last
// frame. Created by `GridImpl`; the interaction and read-window controllers
// ask it to repaint.

import {
  filterButtonRect,
  labelGlyphs,
  pivotExpandButtonRect,
  pivotExpandStroke,
  fontFor,
  intersectingMerges,
  prepareMergeIndex,
} from "./canvas-paint.js";
import { contrastRatio, relativeLuminance } from "./color-contrast.js";
import { h } from "./dom.js";
import type { EditRect } from "./editor.js";
import type { FillTip } from "./fill-controller.js";
import { trailingScroll, type PaneAxis } from "./geometry-layout-controller.js";
import { iconNode } from "./icons/resolve.js";
import type { PivotExpandButton, PivotFieldButton } from "./pivot-buttons.js";
import type { SearchMatchSet } from "./search-controller.js";
import type { SelectionModel, SelRect } from "./selection.js";
import { filterScopes } from "./store/autofilter.js";
import { checkStylePart } from "./style-parts.js";
import type { HighlightRange, PresenceOverlay, Range, SheetId } from "./types/coordinates.js";
import type { AutoFilter, CellNote, DataValidationRule, Sheet } from "./types/document.js";
import type { IconOverrides } from "./types/grid.js";
import type { Theme } from "./types/render.js";
import { hasInputMessage, hasListDropdown } from "./validation-rule.js";

/** Excel's empty PivotTable covers 3 columns and 18 rows from its anchor, A3:C20 on a new sheet. */
const PIVOT_PLACEHOLDER_COLS = 3;
const PIVOT_PLACEHOLDER_ROWS = 18;
/** Inset of the empty PivotTable's text from its box, in CSS px. */
const PIVOT_PLACEHOLDER_PADDING = 8;
/** Excel's instruction in an empty PivotTable. */
const PIVOT_PLACEHOLDER_HINT = "To build a report, choose fields from the PivotTable Field List";
const PRESENCE_LABEL_HEIGHT = 18;
const PRESENCE_LABEL_MIN_WIDTH = 28;
const PRESENCE_LABEL_MAX_WIDTH = 160;
const PRESENCE_LABEL_MAX_CHARS = 80;
/** The name label's text size, and its padding and border on each side, in CSS px. */
const PRESENCE_LABEL_FONT_PX = 11;
const PRESENCE_LABEL_PADDING = 6;
const PRESENCE_LABEL_BORDER = 1;
/**
 * At rest a remote selection is marked by a flag on its top border, at its
 * right end: half of it in the gap above the row, clear of every cell's text.
 */
const PRESENCE_FLAG_WIDTH = 10;
const PRESENCE_FLAG_HEIGHT = 6;
/** Space between the flags of collaborators that share a border. */
const PRESENCE_FLAG_GAP = 2;
/** How long a collaborator's name shows after they arrive or move, in ms. */
const PRESENCE_NAME_MS = 2_000;
/** The most collaborators, and ranges of one collaborator, that the overlay draws. */
const PRESENCE_MAX_ACTORS = 32;
const PRESENCE_MAX_RANGES = 8;
/** A reserved label box is four numbers: left, top, right and bottom. */
const LABEL_BOX_FIELDS = 4;
/** A collaborator's colour when theirs can't be read: slate. */
const PRESENCE_FALLBACK_COLOR: PresenceColor = { css: "#475569", red: 71, green: 85, blue: 105 };
/** How far apart the spots tried for a label are when its preferred one is taken. */
const PRESENCE_LABEL_SCAN_STEP = 4;
/** An average glyph's width in ems, for the label width where no canvas can measure it. */
const AVERAGE_GLYPH_EM = 0.6;
const NOTE_INDICATOR_SIZE = 8;
const NOTE_INDICATOR_COLOR = "#f59e0b";

/** Gap between a selected cell and its validation input message. */
const INPUT_MESSAGE_GAP = 4;

/** Edge of the dropdown arrow beside a selected list cell, in CSS pixels at zoom 1. */
const LIST_BUTTON_SIZE = 18;

/** The panes along one axis, in order: the leading (top or left) pane, then the trailing one. */
const LEAD_PANE = 0;
const TRAILING_PANE = 1;

/**
 * Where the dropdown arrow of a selected list cell sits at `zoom`: a square
 * just right of the cell, on its bottom edge, as in Excel. It scales with the
 * zoom, as the cell does. `cell` and the result share a coordinate space.
 */
export function listButtonRect(
  cell: { x: number; y: number; w: number; h: number },
  zoom: number,
): { x: number; y: number; w: number; h: number } {
  const size = Math.max(0, Math.min(LIST_BUTTON_SIZE * zoom, cell.h));
  return { x: cell.x + cell.w, y: cell.y + cell.h - size, w: size, h: size };
}

const EMPTY_VIEW_ROWS = new Int32Array(0);
const EMPTY_VIEW_ITEMS = new Uint32Array(0);

/** Sort the accepted prefix of `items` by `rows`, keeping equal rows in item order. */
function sort_by_view_row(rows: Int32Array, items: Uint32Array, length: number): void {
  const order = new Uint32Array(length);
  for (let position = 0; position < length; position++) order[position] = position;
  order.sort((left, right) => (rows[left] ?? 0) - (rows[right] ?? 0) || left - right);

  const rows_in_order = new Int32Array(length);
  const items_in_order = new Uint32Array(length);
  for (let position = 0; position < length; position++) {
    const source = order[position] ?? 0;
    rows_in_order[position] = rows[source] ?? 0;
    items_in_order[position] = items[source] ?? 0;
  }
  rows.set(rows_in_order);
  items.set(items_in_order);
}

/**
 * Ascending view-row index over a list of items (search matches, notes). A
 * repaint only needs the rows inside the painted band, so it binary-searches
 * this index instead of mapping every item on each frame. Items whose data row
 * the current view filters out are dropped.
 */
class ViewRowIndex {
  private rows = EMPTY_VIEW_ROWS;
  private items = EMPTY_VIEW_ITEMS;
  private length = 0;
  private is_view_row_ordered = true;

  get count(): number {
    return this.length;
  }

  /** True when the accepted items were already in ascending view-row order. */
  get isOrdered(): boolean {
    return this.is_view_row_ordered;
  }

  rowAt(position: number): number {
    return this.rows[position] ?? 0;
  }

  itemAt(position: number): number {
    return this.items[position] ?? 0;
  }

  /** Rebuild from a search match set; `toViewRow` maps rows to the current view. */
  buildFromMatches(matches: SearchMatchSet, toViewRow: (dataRow: number) => number | null): void {
    if (this.rows.length < matches.length) {
      this.rows = new Int32Array(matches.length);
      this.items = new Uint32Array(matches.length);
    }
    const rows = this.rows;
    const items = this.items;
    let accepted = 0;
    let is_ordered = true;
    for (let item = 0; item < matches.length; item++) {
      const view_row = toViewRow(matches.rowAt(item));
      if (view_row === null) continue;
      if (accepted > 0 && view_row < (rows[accepted - 1] ?? 0)) is_ordered = false;
      rows[accepted] = view_row;
      items[accepted] = item;
      accepted += 1;
    }
    this.commit(accepted, is_ordered);
  }

  /** Rebuild from a sheet's notes; `toViewRow` maps rows to the current view. */
  buildFromNotes(notes: readonly CellNote[], toViewRow: (dataRow: number) => number | null): void {
    if (this.rows.length < notes.length) {
      this.rows = new Int32Array(notes.length);
      this.items = new Uint32Array(notes.length);
    }
    const rows = this.rows;
    const items = this.items;
    let accepted = 0;
    let is_ordered = true;
    for (let item = 0; item < notes.length; item++) {
      const note = notes[item];
      const view_row = note ? toViewRow(note.addr.row) : null;
      if (view_row === null) continue;
      if (accepted > 0 && view_row < (rows[accepted - 1] ?? 0)) is_ordered = false;
      rows[accepted] = view_row;
      items[accepted] = item;
      accepted += 1;
    }
    this.commit(accepted, is_ordered);
  }

  /** Accept the filled prefix, sorting it when the source was out of order. */
  private commit(accepted: number, is_ordered: boolean): void {
    if (!is_ordered) sort_by_view_row(this.rows, this.items, accepted);
    this.length = accepted;
    this.is_view_row_ordered = is_ordered;
    if (accepted === 0 && this.rows.length > 0) {
      this.rows = EMPTY_VIEW_ROWS;
      this.items = EMPTY_VIEW_ITEMS;
    }
  }

  /** First position whose view row is not below `viewRow`. */
  lowerBoundRow(viewRow: number): number {
    const rows = this.rows;
    let low = 0;
    let high = this.length;
    while (low < high) {
      const mid = (low + high) >>> 1;
      if ((rows[mid] ?? 0) < viewRow) low = mid + 1;
      else high = mid;
    }
    return low;
  }

  /** First position whose content offset reaches `contentOffset` (offsets ascend). */
  lowerBoundOffset(contentOffset: number, offsetOf: (viewRow: number) => number): number {
    const rows = this.rows;
    let low = 0;
    let high = this.length;
    while (low < high) {
      const mid = (low + high) >>> 1;
      if (offsetOf(rows[mid] ?? 0) < contentOffset) low = mid + 1;
      else high = mid;
    }
    return low;
  }

  /**
   * First position whose row can still be visible at `contentOffset`: the
   * first item of the row that starts before the offset (that row may be
   * partly visible), so every item on it is kept, not only the last one.
   */
  bandStart(contentOffset: number, offsetOf: (viewRow: number) => number): number {
    const reached = this.lowerBoundOffset(contentOffset, offsetOf);
    return reached === 0 ? 0 : this.lowerBoundRow(this.rowAt(reached - 1));
  }
}

interface PresenceColor {
  readonly css: string;
  readonly red: number;
  readonly green: number;
  readonly blue: number;
}

interface NormalizedPresenceOverlay {
  readonly actorId: string;
  readonly activeSheet: SheetId;
  readonly ranges: PresenceOverlay["ranges"];
  readonly identity: string;
  readonly label: string;
  readonly color: PresenceColor;
  readonly tint: string;
  readonly border: string;
  readonly foreground: "#000000" | "#ffffff";
}

/** A painted part of a collaborator's presence, in overlay px, for hit-testing the pointer. */
interface PresenceHitBox {
  actorId: string;
  left: number;
  top: number;
  right: number;
  bottom: number;
}

function same_presence_ranges(a: PresenceOverlay["ranges"], b: PresenceOverlay["ranges"]): boolean {
  if (a.length !== b.length) return false;
  return a.every((range, index) => {
    const other = b[index];
    return (
      other !== undefined &&
      range.sheet === other.sheet &&
      range.start.row === other.start.row &&
      range.start.col === other.start.col &&
      range.end.row === other.end.row &&
      range.end.col === other.end.col
    );
  });
}

function presence_color(value: string, resolver?: CanvasRenderingContext2D | null): PresenceColor {
  const input = value.trim();
  const hex = /^#([\da-f]{3}|[\da-f]{6})$/i.exec(input);
  if (hex) {
    const digits = hex[1]!;
    const expanded =
      digits.length === 3
        ? `${digits[0]}${digits[0]}${digits[1]}${digits[1]}${digits[2]}${digits[2]}`
        : digits;
    return {
      css: `#${expanded}`,
      red: Number.parseInt(expanded.slice(0, 2), 16),
      green: Number.parseInt(expanded.slice(2, 4), 16),
      blue: Number.parseInt(expanded.slice(4, 6), 16),
    };
  }

  const rgb = /^rgb\(\s*(\d{1,3})\s*,\s*(\d{1,3})\s*,\s*(\d{1,3})\s*\)$/i.exec(input);
  if (rgb) {
    const red = Math.min(255, Number(rgb[1]));
    const green = Math.min(255, Number(rgb[2]));
    const blue = Math.min(255, Number(rgb[3]));
    return { css: `rgb(${red}, ${green}, ${blue})`, red, green, blue };
  }

  if (resolver && input) {
    const sentinel = "#010203";
    resolver.fillStyle = sentinel;
    resolver.fillStyle = input;
    const resolved = String(resolver.fillStyle);
    if (resolved !== sentinel || input.toLowerCase() === sentinel) {
      const parsed = presence_color(resolved);
      return { ...parsed, css: input };
    }
  }

  return input ? { ...PRESENCE_FALLBACK_COLOR, css: input } : PRESENCE_FALLBACK_COLOR;
}

function readable_presence_foreground(color: PresenceColor): "#000000" | "#ffffff" {
  const luminance = relativeLuminance({ ...color, alpha: 1 });
  return contrastRatio(luminance, 0) >= contrastRatio(luminance, 1) ? "#000000" : "#ffffff";
}

export interface OverlayPainterDeps {
  theme: () => Theme;
  activeSheet: () => SheetId;
  sheet: () => Sheet;
  selection: () => SelectionModel;
  rowOffsetOf: (row: number) => number;
  colLeftOf: (col: number) => number;
  screenRect: (row: number, col: number, contentTop: number, scrollLeft: number) => EditRect;
  toViewRow: (dataRow: number) => number | null;
  isEditing: () => boolean;
  fillTarget: () => SelRect | null;
  fillHandleScreen: (contentTop: number, scrollLeft: number) => { x: number; y: number } | null;
  fillTip: () => FillTip | null;
  /** The cells of the last fill, whose Auto Fill Options button shows at their bottom-right. */
  autoFillTarget: () => SelRect | null;
  /** Open Auto Fill Options at a viewport point, below its button. */
  openAutoFillOptions: (clientX: number, clientY: number) => void;
  /** The layout x of a client x over the viewport box `viewport` (see `GeometryLayoutController.viewportX`). */
  viewportX: (clientX: number, viewport: DOMRect) => number;
  icons: () => IconOverrides | undefined;
  searchMatches: () => SearchMatchSet;
  searchActive: () => number;
  searchVersion: () => number;
  /**
   * Bumped whenever cell geometry moves under the overlay (column widths, row
   * heights, structural row/col edits). Without it a resize leaves selection,
   * search, and highlight rects at stale positions over the repainted canvas.
   */
  geometryVersion: () => number;
  /**
   * The panes along the rows and the columns (see `PaneAxis`): frozen rows
   * and columns, or a split's. A range paints in every pane it shows in.
   */
  rowPanes: () => PaneAxis;
  columnPanes: () => PaneAxis;
  /** The content-space box of the cell at view `row`, `col`: its merge's whole area for a merged cell. */
  cellBox: (row: number, col: number) => ContentBox;
  /** Bumped when a split's pane scrolls or its active pane changes. */
  paneVersion: () => number;
  /** Content zoom factor (column base widths scale by it). */
  zoom: () => number;
  /** The validation rule over the cell at view `row`, `col`, if any. */
  validationRuleAt: (row: number, col: number) => DataValidationRule | undefined;
  /** Excel's field buttons in the headers of the sheet's pivots, in sheet rows. */
  pivotButtons: () => readonly PivotFieldButton[];
  /** The +/- buttons of the sheet's pivots in the rows a viewport `height` tall from `contentTop` shows. */
  pivotExpandButtons: (contentTop: number, height: number) => readonly PivotExpandButton[];
  scheduleRender: () => void;
}

/** Where one overlay pass paints: the content's top, the scroll, and the viewport size. */
interface ButtonFrame {
  readonly contentTop: number;
  readonly scrollLeft: number;
  readonly clientW: number;
  readonly clientH: number;
}

/** A rectangle in content offsets: the zoomed sheet before any pane's scroll. */
interface ContentBox {
  readonly top: number;
  readonly bottom: number;
  readonly left: number;
  readonly right: number;
}

/** A content box's screen rect in one pane, and that pane's clip, all in viewport pixels. */
interface PaneRect {
  top: number;
  bottom: number;
  left: number;
  right: number;
  clipTop: number;
  clipBottom: number;
  clipLeft: number;
  clipRight: number;
}

/** The clear share of a pivot +/- button's inside at each end of its sign. */
const EXPAND_SIGN_INSET = 0.2;

/** Where the four dash strips of a cut mark start, and where one step of their run ends. */
const CUT_DASHES_FROM = "0 0, 0 100%, 0 0, 100% 0";
const CUT_DASHES_TO = "8px 0, -8px 100%, 0 -8px, 100% 8px";

/** Stop the dashes of a pooled div that marked a cut, so it can serve another rect. */
function end_cut_dashes(el: HTMLDivElement): void {
  el.removeAttribute("data-sheetwrite-cut");
  for (const animation of el.getAnimations?.() ?? []) animation.cancel();
}

/**
 * Owns Layer 2 DOM: selection rectangles, fill affordances, search matches, and
 * manual cell highlights painted over the renderer output.
 */
export class OverlayPainter {
  private readonly overlay: HTMLDivElement;
  /**
   * The fill tip, the Auto Fill Options button and the input message: popups
   * that show above charts, which in turn cover the cell marks in `overlay`.
   */
  private readonly popups: HTMLDivElement;
  private readonly deps: OverlayPainterDeps;
  private manual_highlights: { ranges: readonly HighlightRange[]; color: string } | null = null;
  private presence_overlays: readonly NormalizedPresenceOverlay[] = [];
  /** The cells of a cut that waits for a paste, in data rows. */
  private cut_mark: Range | null = null;
  /** The cells an undo or redo changed, in data rows, shown for a moment. */
  private flash: readonly Range[] = [];

  // Reusable rect divs. `cursor` resets to 0 at the top of every paint pass;
  // `acquire_rect` hands out `pool[cursor++]`, creating and appending a fresh
  // div only when the pool runs short. Surplus divs are hidden with
  // `display:none`, never removed, so subsequent passes can reclaim them.
  private readonly pool: HTMLDivElement[] = [];
  private cursor = 0;
  private readonly presence_label_pool: HTMLDivElement[] = [];
  private readonly presence_label_bounds = new Float64Array(
    PRESENCE_MAX_ACTORS * PRESENCE_MAX_RANGES * LABEL_BOX_FIELDS,
  );
  private presence_label_cursor = 0;
  private presence_label_bounds_count = 0;
  private presence_color_context: CanvasRenderingContext2D | null | undefined;
  /**
   * Until when each collaborator's name shows, in `performance.now()` ms: for
   * a moment after they arrive or move, or the active cell enters their cells.
   */
  private readonly presence_name_until = new Map<string, number>();
  /** Folds the next shown name back into its flag. */
  private presence_name_timer: number | undefined;
  /** Collaborators whose cells held the active cell at the last paint, and the next set. */
  private presence_at_focus = new Set<string>();
  private presence_at_focus_next = new Set<string>();
  /** The collaborator whose cells or label the mouse points at; their name shows. */
  private presence_hovered: string | null = null;
  private readonly presence_hit_boxes: PresenceHitBox[] = [];
  private presence_hit_count = 0;
  private readonly pointer_target: HTMLElement;
  /** The active cell's validation input message; built when one first shows. */
  private input_message: HTMLDivElement | null = null;

  // Threaded into the `forEachRect` selection callback, which cannot take args.
  private paint_content_top = 0;
  private paint_scroll_left = 0;
  private paint_client_w = 0;
  private paint_client_h = 0;
  private paint_theme: Theme | null = null;
  private paint_sheet: Sheet | null = null;

  private highlight_version = 0;
  private presence_version = 0;
  private cut_version = 0;
  private flash_version = 0;

  // Repaints look up only the rows in the painted band. Each index rebuilds
  // when its items or the view order change, never on scroll.
  private readonly match_index = new ViewRowIndex();
  private match_index_set: SearchMatchSet | null = null;
  private match_index_sheet: SheetId | null = null;
  private match_index_version = -1;
  private match_index_geometry = -1;
  /** Match indices of the painted band, kept in match order. */
  private readonly match_paint_order: number[] = [];
  /** Two ascending, disjoint position ranges `[a0, a1)` and `[b0, b1)`; see `pane_bands`. */
  private readonly bands = [0, 0, 0, 0];
  /** Reused by `for_each_pane`. */
  private readonly pane_rect: PaneRect = {
    top: 0,
    bottom: 0,
    left: 0,
    right: 0,
    clipTop: 0,
    clipBottom: 0,
    clipLeft: 0,
    clipRight: 0,
  };
  private readonly note_index = new ViewRowIndex();
  private note_index_notes: readonly CellNote[] | null = null;
  private note_index_geometry = -1;
  /** Note indices of the painted band, kept in note order. */
  private readonly note_paint_order: number[] = [];

  // `paint` skips when every field below is unchanged and the theme identity
  // still matches.
  private last_paint_theme: Theme | null = null;
  private last_content_top = 0;
  private last_scroll_left = 0;
  private last_client_w = 0;
  private last_client_h = 0;
  private last_active_sheet: SheetId = "";
  private last_pane_version = -1;
  private last_sel_version = -1;
  private last_highlight_version = -1;
  private last_presence_version = -1;
  private last_cut_version = -1;
  private last_flash_version = -1;
  private last_search_version = -1;
  private last_geometry_version = -1;
  private last_paint_notes: readonly CellNote[] | undefined;
  private last_auto_filter: AutoFilter | undefined;
  private last_validation_rules: Sheet["validationRules"];
  private last_filters: Sheet["filters"];
  private last_tables: Sheet["tables"];
  private last_pivots: Sheet["pivots"];
  private last_search_active = -1;
  private last_editing = false;
  private last_fill_present = false;
  private last_fill_r0 = 0;
  private last_fill_c0 = 0;
  private last_fill_r1 = 0;
  private last_fill_c1 = 0;
  private last_fill_tip: FillTip | null = null;
  private last_auto_fill_target: SelRect | null = null;
  /** Excel's tip beside the dragged fill handle; made on the first drag. */
  private tip_element: HTMLDivElement | null = null;
  /** The fill handle, outside the pool (see `paint_fill_handle`). */
  private fill_handle_element: HTMLDivElement | null = null;
  /** Whether this paint drew the fill handle. */
  private fill_handle_painted = false;
  /** Whether the handle's element shows, kept here so a paint reads no attribute. */
  private fill_handle_shown = false;
  /** What the handle's element was last given, so a paint writes only changes. */
  private fill_handle_color = "";
  private fill_handle_x = Number.NaN;
  private fill_handle_y = Number.NaN;
  /** The Auto Fill Options button; made after the first fill. */
  private auto_fill_button: HTMLButtonElement | null = null;

  constructor(parent: HTMLElement, deps: OverlayPainterDeps) {
    this.deps = deps;

    const overlay = h("div", "sheetwrite-overlay");
    overlay.style.cssText = "position:absolute;inset:0;pointer-events:none;overflow:hidden;";
    parent.appendChild(overlay);
    this.overlay = overlay;
    const popups = h("div", "sheetwrite-overlay-popups");
    popups.style.cssText = overlay.style.cssText;
    parent.appendChild(popups);
    this.popups = popups;
    // The overlay takes no pointer events, so the pointer is followed on its parent.
    this.pointer_target = parent;
    parent.addEventListener("pointermove", this.on_presence_pointer);
    parent.addEventListener("pointerleave", this.on_presence_pointer);
  }

  get element(): HTMLDivElement {
    return this.overlay;
  }

  highlightCells(ranges: readonly HighlightRange[] | null, color?: string): void {
    this.manual_highlights =
      ranges && ranges.length > 0 ? { ranges, color: color ?? this.deps.theme().highlight } : null;
    this.highlight_version += 1;
    this.deps.scheduleRender();
  }

  setPresenceOverlays(overlays: readonly PresenceOverlay[] | null): void {
    if (!overlays) {
      this.presence_overlays = [];
    } else {
      const count = Math.min(overlays.length, PRESENCE_MAX_ACTORS);
      const normalized = new Array<NormalizedPresenceOverlay>(count);
      const color_resolver = this.get_presence_color_context();
      const now = performance.now();
      for (let index = 0; index < count; index++) {
        const overlay = overlays[index];
        if (!overlay) throw new Error(`Presence overlay ${index} is missing`);
        // Arriving or moving shows the collaborator's name for a moment.
        const previous = this.presence_overlays.find((entry) => entry.actorId === overlay.actorId);
        if (
          !previous ||
          previous.activeSheet !== overlay.activeSheet ||
          !same_presence_ranges(previous.ranges, overlay.ranges)
        ) {
          this.presence_name_until.set(overlay.actorId, now + PRESENCE_NAME_MS);
        }
        const identity = overlay.displayName?.trim() || overlay.actorId;
        const color = presence_color(overlay.color, color_resolver);
        normalized[index] = {
          actorId: overlay.actorId,
          activeSheet: overlay.activeSheet,
          ranges: overlay.ranges,
          identity,
          label: identity.slice(0, PRESENCE_LABEL_MAX_CHARS),
          color,
          foreground: readable_presence_foreground(color),
          tint: `color-mix(in srgb, ${color.css} 12%, transparent)`,
          border: `color-mix(in srgb, ${color.css} 72%, #000000 28%)`,
        };
      }
      this.presence_overlays = normalized;
    }
    for (const actor_id of this.presence_name_until.keys()) {
      if (!this.presence_overlays.some((entry) => entry.actorId === actor_id)) {
        this.presence_name_until.delete(actor_id);
      }
    }
    this.presence_version += 1;
    this.deps.scheduleRender();
  }

  /** Mark the cells of a cut with a moving dashed border, as Excel does, or remove the mark. */
  setCutMark(range: Range | null): void {
    this.cut_mark = range;
    this.cut_version += 1;
    this.deps.scheduleRender();
  }

  /** Tint the cells an undo or redo changed, so the user sees them; `[]` removes the tint. */
  setFlash(ranges: readonly Range[]): void {
    this.flash = ranges;
    this.flash_version += 1;
    this.deps.scheduleRender();
  }

  private get_presence_color_context(): CanvasRenderingContext2D | null {
    if (this.presence_color_context !== undefined) return this.presence_color_context;
    this.presence_color_context = h("canvas").getContext("2d");
    return this.presence_color_context;
  }

  paint(contentTop: number, scrollLeft: number, clientW: number, clientH: number): void {
    const theme = this.deps.theme();
    if (this.same_paint_state(contentTop, scrollLeft, clientW, clientH, theme)) return;

    const sheet = this.deps.sheet();
    this.cursor = 0;
    this.presence_label_cursor = 0;
    this.presence_label_bounds_count = 0;
    this.paint_highlights(theme, sheet, contentTop, scrollLeft, clientW, clientH);
    this.paint_flash(theme, sheet, contentTop, scrollLeft, clientW, clientH);
    this.paint_presence(theme, sheet, contentTop, scrollLeft, clientW, clientH);
    this.paint_notes(theme, sheet, contentTop, scrollLeft, clientW, clientH);

    const selection = this.deps.selection();
    if (!selection.isEmpty) {
      this.paint_content_top = contentTop;
      this.paint_scroll_left = scrollLeft;
      this.paint_client_w = clientW;
      this.paint_client_h = clientH;
      this.paint_theme = theme;
      this.paint_sheet = sheet;
      selection.forEachRect(this.append_selection_rect);
      this.paint_theme = null;
      this.paint_sheet = null;

      this.paint_focus(theme, contentTop, scrollLeft, clientW, clientH);
      this.paint_fill_preview(theme, sheet, contentTop, scrollLeft);
      this.paint_fill_handle(theme, contentTop, scrollLeft);
    }
    if (!this.fill_handle_painted && this.fill_handle_shown && this.fill_handle_element) {
      this.fill_handle_element.hidden = true;
      this.fill_handle_shown = false;
    }
    this.fill_handle_painted = false;

    this.paint_fill_tip();
    this.paint_auto_fill_button(theme, contentTop, scrollLeft, clientW, clientH);
    // As in Excel, the moving border of a cut shows over the selection.
    this.paint_cut_mark(theme, sheet, contentTop, scrollLeft, clientW, clientH);
    const frame = { contentTop, scrollLeft, clientW, clientH };
    this.paint_filter_buttons(sheet, frame);
    this.paint_pivot_buttons(frame);
    this.paint_expand_buttons(frame);
    this.paint_pivot_placeholders(theme, sheet, contentTop, scrollLeft, clientW, clientH);
    this.paint_validation(theme, contentTop, scrollLeft, clientW, clientH);
    this.hide_surplus();
    this.hide_surplus_presence_labels();
  }

  /**
   * Remove the hidden pool divs past the last pass and the color-parsing
   * context. The divs that the last pass shows stay, so the overlay does not
   * change; a later busier pass creates divs again.
   */
  trimMemory(): void {
    for (let index = this.cursor; index < this.pool.length; index++) this.pool[index]?.remove();
    this.pool.length = this.cursor;

    for (let index = this.presence_label_cursor; index < this.presence_label_pool.length; index++) {
      this.presence_label_pool[index]?.remove();
    }
    this.presence_label_pool.length = this.presence_label_cursor;
    this.presence_color_context = undefined;
  }

  destroy(): void {
    window.clearTimeout(this.presence_name_timer);
    this.pointer_target.removeEventListener("pointermove", this.on_presence_pointer);
    this.pointer_target.removeEventListener("pointerleave", this.on_presence_pointer);
    this.overlay.remove();
    this.popups.remove();
  }

  /** Shows the name of the collaborator whose cells or label the mouse points at. */
  private readonly on_presence_pointer = (event: PointerEvent): void => {
    const hovered =
      event.type === "pointermove" && event.pointerType === "mouse"
        ? this.presence_actor_at(event.clientX, event.clientY)
        : null;
    if (hovered === this.presence_hovered) return;
    this.presence_hovered = hovered;
    this.presence_version += 1;
    this.deps.scheduleRender();
  };

  /** The collaborator painted at a viewport point, the last painted one on top. */
  private presence_actor_at(client_x: number, client_y: number): string | null {
    if (this.presence_hit_count === 0) return null;
    const bounds = this.overlay.getBoundingClientRect();
    const x = this.deps.viewportX(client_x, bounds);
    const y = client_y - bounds.top;
    for (let index = this.presence_hit_count - 1; index >= 0; index--) {
      const box = this.presence_hit_boxes[index];
      if (box && x >= box.left && x < box.right && y >= box.top && y < box.bottom) {
        return box.actorId;
      }
    }
    return null;
  }

  private add_presence_hit(
    actor_id: string,
    left: number,
    top: number,
    width: number,
    height: number,
  ): void {
    const box = this.presence_hit_boxes[this.presence_hit_count];
    if (box) {
      box.actorId = actor_id;
      box.left = left;
      box.top = top;
      box.right = left + width;
      box.bottom = top + height;
    } else {
      this.presence_hit_boxes.push({
        actorId: actor_id,
        left,
        top,
        right: left + width,
        bottom: top + height,
      });
    }
    this.presence_hit_count += 1;
  }

  /** Repaints when the next shown name is due to fold back into its flag. */
  private schedule_presence_names(now: number): void {
    window.clearTimeout(this.presence_name_timer);
    this.presence_name_timer = undefined;
    let next = Number.POSITIVE_INFINITY;
    for (const until of this.presence_name_until.values()) next = Math.min(next, until);
    if (next === Number.POSITIVE_INFINITY) return;
    this.presence_name_timer = window.setTimeout(() => {
      this.presence_name_timer = undefined;
      this.presence_version += 1;
      this.deps.scheduleRender();
    }, next - now);
  }

  /**
   * True when the current paint inputs match the previous pass exactly. Reads
   * each dependency once and compares against cached fields; caches are updated
   * (and `false` returned) only when something differs. The theme is compared
   * by identity.
   */
  private same_paint_state(
    content_top: number,
    scroll_left: number,
    client_w: number,
    client_h: number,
    theme: Theme,
  ): boolean {
    const selection = this.deps.selection();
    const fill = this.deps.fillTarget();
    const active_sheet = this.deps.activeSheet();
    const pane_version = this.deps.paneVersion();
    const sel_version = selection.version;
    const search_version = this.deps.searchVersion();
    const geometry_version = this.deps.geometryVersion();
    const sheet = this.deps.sheet();
    const notes = sheet.notes;
    const auto_filter = sheet.autoFilter;
    const filters = sheet.filters;
    const validation_rules = sheet.validationRules;
    const search_active = this.deps.searchActive();
    const editing = this.deps.isEditing();
    const fill_present = fill !== null;
    const fill_r0 = fill ? fill.r0 : 0;
    const fill_c0 = fill ? fill.c0 : 0;
    const fill_r1 = fill ? fill.r1 : 0;
    const fill_c1 = fill ? fill.c1 : 0;
    const fill_tip = this.deps.fillTip();
    const auto_fill_target = this.deps.autoFillTarget();

    if (
      theme === this.last_paint_theme &&
      content_top === this.last_content_top &&
      scroll_left === this.last_scroll_left &&
      client_w === this.last_client_w &&
      client_h === this.last_client_h &&
      active_sheet === this.last_active_sheet &&
      pane_version === this.last_pane_version &&
      sel_version === this.last_sel_version &&
      this.highlight_version === this.last_highlight_version &&
      this.presence_version === this.last_presence_version &&
      this.cut_version === this.last_cut_version &&
      this.flash_version === this.last_flash_version &&
      search_version === this.last_search_version &&
      geometry_version === this.last_geometry_version &&
      notes === this.last_paint_notes &&
      auto_filter === this.last_auto_filter &&
      validation_rules === this.last_validation_rules &&
      filters === this.last_filters &&
      sheet.tables === this.last_tables &&
      sheet.pivots === this.last_pivots &&
      search_active === this.last_search_active &&
      editing === this.last_editing &&
      fill_present === this.last_fill_present &&
      fill_r0 === this.last_fill_r0 &&
      fill_c0 === this.last_fill_c0 &&
      fill_r1 === this.last_fill_r1 &&
      fill_c1 === this.last_fill_c1 &&
      fill_tip === this.last_fill_tip &&
      auto_fill_target === this.last_auto_fill_target
    ) {
      return true;
    }

    this.last_paint_theme = theme;
    this.last_content_top = content_top;
    this.last_scroll_left = scroll_left;
    this.last_client_w = client_w;
    this.last_client_h = client_h;
    this.last_active_sheet = active_sheet;
    this.last_pane_version = pane_version;
    this.last_sel_version = sel_version;
    this.last_highlight_version = this.highlight_version;
    this.last_presence_version = this.presence_version;
    this.last_cut_version = this.cut_version;
    this.last_flash_version = this.flash_version;
    this.last_search_version = search_version;
    this.last_geometry_version = geometry_version;
    this.last_paint_notes = notes;
    this.last_auto_filter = auto_filter;
    this.last_validation_rules = validation_rules;
    this.last_filters = filters;
    this.last_tables = sheet.tables;
    this.last_pivots = sheet.pivots;
    this.last_search_active = search_active;
    this.last_editing = editing;
    this.last_fill_present = fill_present;
    this.last_fill_r0 = fill_r0;
    this.last_fill_c0 = fill_c0;
    this.last_fill_r1 = fill_r1;
    this.last_fill_c1 = fill_c1;
    this.last_fill_tip = fill_tip;
    this.last_auto_fill_target = auto_fill_target;
    return false;
  }

  private paint_highlights(
    theme: Theme,
    sheet: Sheet,
    content_top: number,
    scroll_left: number,
    client_w: number,
    client_h: number,
  ): void {
    const active_sheet = this.deps.activeSheet();

    const manual_highlights = this.manual_highlights;
    if (manual_highlights) {
      for (const range of manual_highlights.ranges) {
        if (range.sheet !== active_sheet) continue;
        this.append_range(
          Math.min(range.start.row, range.end.row),
          Math.min(range.start.col, range.end.col),
          Math.max(range.start.row, range.end.row),
          Math.max(range.start.col, range.end.col),
          range.color ?? manual_highlights.color,
          "transparent",
          theme,
          sheet,
          content_top,
          scroll_left,
          client_w,
          client_h,
        );
      }
    }

    const search_matches = this.deps.searchMatches();
    if (search_matches.sheet !== active_sheet) return;
    this.ensure_match_index(search_matches, active_sheet);
    this.paint_search_matches(
      search_matches,
      theme,
      sheet,
      content_top,
      scroll_left,
      client_w,
      client_h,
    );
  }

  /**
   * Rebuild the match row index when the match set or the view order changed.
   * The mapping is one `toViewRow` per match. It runs only on search, sort,
   * filter and geometry changes, not on every scroll step.
   */
  private ensure_match_index(matches: SearchMatchSet, sheet: SheetId): void {
    const search_version = this.deps.searchVersion();
    const geometry_version = this.deps.geometryVersion();
    if (
      this.match_index_set === matches &&
      this.match_index_sheet === sheet &&
      this.match_index_version === search_version &&
      this.match_index_geometry === geometry_version
    ) {
      return;
    }
    this.match_index.buildFromMatches(matches, this.deps.toViewRow);
    this.match_index_set = matches;
    this.match_index_sheet = sheet;
    this.match_index_version = search_version;
    this.match_index_geometry = geometry_version;
  }

  /**
   * Fill `this.bands` with the positions of `index` the panes show: the
   * leading pane's rows (frozen rows, or a split's top pane) and the trailing
   * pane's from content offset `trailing_from` to `trailing_to`, as two
   * ascending, disjoint ranges. Each lookup is two binary searches.
   */
  private pane_bands(index: ViewRowIndex, trailing_from: number, trailing_to: number): void {
    const offset_of = this.deps.rowOffsetOf;
    const rows = this.deps.rowPanes();
    let lead_start = 0;
    let lead_end = 0;
    if (rows.lead > 0) {
      lead_start = index.bandStart(rows.leadScroll, offset_of);
      lead_end = index.lowerBoundOffset(rows.leadScroll + rows.lead, offset_of);
    }
    const trailing_start = index.bandStart(trailing_from, offset_of);
    const trailing_end = index.lowerBoundOffset(trailing_to, offset_of);

    const lead_first = lead_start <= trailing_start;
    const first_start = lead_first ? lead_start : trailing_start;
    let first_end = lead_first ? lead_end : trailing_end;
    let second_start = lead_first ? trailing_start : lead_start;
    const second_end = lead_first ? trailing_end : lead_end;
    // A split's panes can show the same rows; overlapping ranges merge.
    if (second_start <= first_end) {
      first_end = Math.max(first_end, second_end);
      second_start = first_end;
    }
    this.bands[0] = first_start;
    this.bands[1] = first_end;
    this.bands[2] = second_start;
    this.bands[3] = Math.max(second_start, second_end);
  }

  /**
   * Append the match rects the panes show (see `pane_bands`). The rects keep
   * match order, also when a view sort puts the matches out of view-row order.
   */
  private paint_search_matches(
    matches: SearchMatchSet,
    theme: Theme,
    sheet: Sheet,
    content_top: number,
    scroll_left: number,
    client_w: number,
    client_h: number,
  ): void {
    const index = this.match_index;
    if (index.count === 0) return;

    const active = this.deps.searchActive();
    const rows = this.deps.rowPanes();
    this.pane_bands(
      index,
      content_top + rows.shift,
      content_top + client_h - theme.headerHeight - rows.start + rows.shift,
    );
    const [first_start = 0, first_end = 0, second_start = 0, second_end = 0] = this.bands;

    const order = this.match_paint_order;
    order.length = 0;
    for (let position = first_start; position < first_end; position++) order.push(position);
    for (let position = second_start; position < second_end; position++) order.push(position);
    if (!index.isOrdered) order.sort((left, right) => index.itemAt(left) - index.itemAt(right));
    for (const position of order) {
      this.append_search_match(
        matches,
        position,
        active,
        theme,
        sheet,
        content_top,
        scroll_left,
        client_w,
        client_h,
      );
    }
  }

  private append_search_match(
    matches: SearchMatchSet,
    position: number,
    active: number,
    theme: Theme,
    sheet: Sheet,
    content_top: number,
    scroll_left: number,
    client_w: number,
    client_h: number,
  ): void {
    const view_row = this.match_index.rowAt(position);
    const match_index = this.match_index.itemAt(position);
    const col = matches.colAt(match_index);
    const border = match_index === active ? theme.searchActiveMatch : "transparent";
    this.append_range(
      view_row,
      col,
      view_row,
      col,
      theme.searchMatch,
      border,
      theme,
      sheet,
      content_top,
      scroll_left,
      client_w,
      client_h,
    );
  }

  private append_range(
    r0: number,
    c0: number,
    r1: number,
    c1: number,
    fill: string,
    border: string,
    theme: Theme,
    sheet: Sheet,
    content_top: number,
    scroll_left: number,
    client_w: number,
    client_h: number,
  ): void {
    this.append_clamped_range(
      r0,
      c0,
      r1,
      c1,
      fill,
      border,
      theme,
      sheet,
      content_top,
      scroll_left,
      client_w,
      client_h,
    );
  }

  /**
   * Map a cell range to screen rects in every pane it shows in: frozen panes
   * show a cell in one pane, a split's panes can show it in two or four.
   */
  private append_clamped_range(
    r0: number,
    c0: number,
    r1: number,
    c1: number,
    fill: string,
    border: string,
    theme: Theme,
    sheet: Sheet,
    content_top: number,
    scroll_left: number,
    client_w: number,
    client_h: number,
  ): void {
    this.append_pane_rects(
      {
        top: this.deps.rowOffsetOf(r0),
        bottom: this.deps.rowOffsetOf(r1 + 1),
        left: this.deps.colLeftOf(c0),
        right: this.col_right(c1, sheet),
      },
      fill,
      border,
      theme,
      { contentTop: content_top, scrollLeft: scroll_left, clientW: client_w, clientH: client_h },
    );
  }

  /** Append the piece of the content-space `box` each pane shows, clamped to the pane. */
  private append_pane_rects(
    box: ContentBox,
    fill: string,
    border: string,
    theme: Theme,
    frame: ButtonFrame,
  ): void {
    this.for_each_pane(box, theme, frame, (rect) => {
      const left = Math.max(rect.clipLeft, rect.left);
      const top = Math.max(rect.clipTop, rect.top);
      this.acquire_rect(
        left,
        top,
        Math.min(rect.clipRight, rect.right) - left,
        Math.min(rect.clipBottom, rect.bottom) - top,
        fill,
        border,
      );
    });
  }

  /**
   * Visit each pane that shows part of the content-space `box`, with the
   * box's screen rect in that pane, positioned with the pane's paint scroll,
   * and the pane's clip. A leading pane clips on both edges; a trailing pane
   * only at its leading edge (the viewport edge is overlay overflow), so one
   * pane's content never bleeds into another. `visit` gets one reused object.
   */
  private for_each_pane(
    box: ContentBox,
    theme: Theme,
    frame: ButtonFrame,
    visit: (rect: PaneRect) => void,
  ): void {
    const rows = this.deps.rowPanes();
    const columns = this.deps.columnPanes();
    const gutter = theme.rowHeaderWidth;
    const header = theme.headerHeight;
    const rect = this.pane_rect;

    for (
      let row_pane = rows.lead > 0 ? LEAD_PANE : TRAILING_PANE;
      row_pane <= TRAILING_PANE;
      row_pane++
    ) {
      const is_lead_row = row_pane === LEAD_PANE;
      const row_scroll = is_lead_row ? rows.leadScroll : trailingScroll(rows, frame.contentTop);
      const top = header + box.top - row_scroll;
      const bottom = header + box.bottom - row_scroll;
      const clip_top = header + (is_lead_row ? 0 : rows.start);
      const clip_bottom = is_lead_row ? header + rows.lead : Number.POSITIVE_INFINITY;
      if (Math.min(clip_bottom, bottom) <= Math.max(clip_top, top) || top >= frame.clientH) {
        continue;
      }

      for (
        let column_pane = columns.lead > 0 ? LEAD_PANE : TRAILING_PANE;
        column_pane <= TRAILING_PANE;
        column_pane++
      ) {
        const is_lead_column = column_pane === LEAD_PANE;
        const column_scroll = is_lead_column
          ? columns.leadScroll
          : trailingScroll(columns, frame.scrollLeft);
        const left = gutter + box.left - column_scroll;
        const right = gutter + box.right - column_scroll;
        const clip_left = gutter + (is_lead_column ? 0 : columns.start);
        const clip_right = is_lead_column ? gutter + columns.lead : Number.POSITIVE_INFINITY;
        if (Math.min(clip_right, right) <= Math.max(clip_left, left) || left >= frame.clientW) {
          continue;
        }

        rect.top = top;
        rect.bottom = bottom;
        rect.left = left;
        rect.right = right;
        rect.clipTop = clip_top;
        rect.clipBottom = clip_bottom;
        rect.clipLeft = clip_left;
        rect.clipRight = clip_right;
        visit(rect);
      }
    }
  }

  private paint_presence(
    theme: Theme,
    sheet: Sheet,
    content_top: number,
    scroll_left: number,
    client_w: number,
    client_h: number,
  ): void {
    this.presence_hit_count = 0;
    if (sheet.rowCount <= 0 || sheet.columns.length <= 0) return;
    const active_sheet = this.deps.activeSheet();
    const max_row = sheet.rowCount - 1;
    const max_col = sheet.columns.length - 1;
    const focus = this.deps.selection().focusCell;
    const now = performance.now();
    for (const [actor_id, until] of this.presence_name_until) {
      if (until <= now) this.presence_name_until.delete(actor_id);
    }
    this.presence_at_focus_next.clear();

    for (const presence of this.presence_overlays) {
      if (presence.activeSheet !== active_sheet) continue;
      const range_count = Math.min(presence.ranges.length, PRESENCE_MAX_RANGES);
      // The active cell entering a collaborator's cells shows their name for a
      // moment, so the keyboard and touch find it as the mouse does on hover.
      if (focus && this.presence_holds(presence, focus.row, focus.col, max_row, max_col)) {
        this.presence_at_focus_next.add(presence.actorId);
        if (!this.presence_at_focus.has(presence.actorId)) {
          this.presence_name_until.set(presence.actorId, now + PRESENCE_NAME_MS);
        }
      }
      const name_shown =
        this.presence_hovered === presence.actorId ||
        this.presence_name_until.has(presence.actorId);
      let label_painted = false;
      for (let range_index = 0; range_index < range_count; range_index++) {
        const range = presence.ranges[range_index];
        if (!range || range.sheet !== active_sheet) continue;

        const data_r0 = Math.max(0, Math.min(max_row, Math.min(range.start.row, range.end.row)));
        const data_r1 = Math.max(0, Math.min(max_row, Math.max(range.start.row, range.end.row)));
        const view_r0 = this.deps.toViewRow(data_r0);
        const view_r1 = this.deps.toViewRow(data_r1);
        if (view_r0 === null || view_r1 === null) continue;
        const c0 = Math.max(0, Math.min(max_col, Math.min(range.start.col, range.end.col)));
        const c1 = Math.max(0, Math.min(max_col, Math.max(range.start.col, range.end.col)));

        const before = this.cursor;
        this.append_clamped_range(
          Math.min(view_r0, view_r1),
          c0,
          Math.max(view_r0, view_r1),
          c1,
          presence.tint,
          presence.color.css,
          theme,
          sheet,
          content_top,
          scroll_left,
          client_w,
          client_h,
        );

        for (let index = before; index < this.cursor; index++) {
          const rect = this.pool[index];
          if (!rect) continue;
          rect.dataset.sheetwritePresence = presence.actorId;
          rect.dataset.sheetwritePresenceRange = "";
          rect.setAttribute("aria-hidden", "true");
          rect.style.outlineWidth = "2px";
          this.add_presence_hit(
            presence.actorId,
            Number.parseFloat(rect.style.left),
            Number.parseFloat(rect.style.top),
            Number.parseFloat(rect.style.width),
            Number.parseFloat(rect.style.height),
          );
        }

        const first_visible_segment = this.pool[before];
        if (!label_painted && first_visible_segment) {
          label_painted = this.paint_presence_label(
            presence,
            first_visible_segment,
            name_shown,
            theme,
            client_w,
            client_h,
          );
        }
      }
    }

    [this.presence_at_focus, this.presence_at_focus_next] = [
      this.presence_at_focus_next,
      this.presence_at_focus,
    ];
    this.schedule_presence_names(now);
  }

  /** Whether one of the collaborator's ranges holds the cell at view `row`, `col`. */
  private presence_holds(
    presence: NormalizedPresenceOverlay,
    row: number,
    col: number,
    max_row: number,
    max_col: number,
  ): boolean {
    const range_count = Math.min(presence.ranges.length, PRESENCE_MAX_RANGES);
    for (let range_index = 0; range_index < range_count; range_index++) {
      const range = presence.ranges[range_index];
      if (!range || range.sheet !== presence.activeSheet) continue;
      const view_r0 = this.deps.toViewRow(Math.max(0, Math.min(max_row, range.start.row)));
      const view_r1 = this.deps.toViewRow(Math.max(0, Math.min(max_row, range.end.row)));
      if (view_r0 === null || view_r1 === null) continue;
      const c0 = Math.max(0, Math.min(max_col, range.start.col));
      const c1 = Math.max(0, Math.min(max_col, range.end.col));
      if (
        row >= Math.min(view_r0, view_r1) &&
        row <= Math.max(view_r0, view_r1) &&
        col >= Math.min(c0, c1) &&
        col <= Math.max(c0, c1)
      ) {
        return true;
      }
    }
    return false;
  }

  /**
   * Marks a remote selection with a flag on its top border, at its right end,
   * or with the collaborator's name when `name_shown`. Neither covers the
   * column headers; only the name, shown for a moment, may cover cell text.
   */
  private paint_presence_label(
    presence: NormalizedPresenceOverlay,
    segment: HTMLDivElement,
    name_shown: boolean,
    theme: Theme,
    client_w: number,
    client_h: number,
  ): boolean {
    const segment_left = Number.parseFloat(segment.style.left);
    const segment_top = Number.parseFloat(segment.style.top);
    const segment_width = Number.parseFloat(segment.style.width);
    const min_left = theme.rowHeaderWidth;
    const min_top = theme.headerHeight;
    const font = fontFor(theme, { bold: true, fontSize: PRESENCE_LABEL_FONT_PX });
    const flag_left = Math.max(
      min_left,
      Math.min(segment_left + segment_width, client_w) - PRESENCE_FLAG_WIDTH,
    );

    if (name_shown) {
      // The name grows right from the flag: above the selection, or on the
      // first row in view hanging from its top border.
      const label_width = Math.min(
        PRESENCE_LABEL_MAX_WIDTH,
        Math.max(0, client_w - min_left),
        this.presence_label_width(presence.label, font),
      );
      const above = segment_top - PRESENCE_LABEL_HEIGHT;
      const label_top = above >= min_top ? above : segment_top;
      if (
        label_width >= PRESENCE_LABEL_MIN_WIDTH &&
        label_top + PRESENCE_LABEL_HEIGHT <= client_h
      ) {
        const max_label_left = Math.max(min_left, client_w - label_width);
        const label_left = this.reserve_label_left(
          Math.min(flag_left, max_label_left),
          min_left,
          max_label_left,
          label_top,
          label_width,
        );
        if (label_left !== null) {
          this.acquire_presence_label(
            presence,
            font,
            "chip",
            label_left,
            label_top,
            label_width,
            PRESENCE_LABEL_HEIGHT,
          );
          return true;
        }
      }
    }

    // On the first row in view, the flag hangs just below the column headers.
    const flag_top = Math.max(min_top, segment_top - PRESENCE_FLAG_HEIGHT / 2);
    if (flag_top + PRESENCE_FLAG_HEIGHT > client_h) return false;
    // Flags that share a corner line up leftwards along the border.
    for (let left = flag_left; left >= min_left; left -= PRESENCE_FLAG_WIDTH + PRESENCE_FLAG_GAP) {
      if (!this.reserve_presence_label(left, flag_top, PRESENCE_FLAG_WIDTH, PRESENCE_FLAG_HEIGHT)) {
        continue;
      }
      this.acquire_presence_label(
        presence,
        font,
        "flag",
        left,
        flag_top,
        PRESENCE_FLAG_WIDTH,
        PRESENCE_FLAG_HEIGHT,
      );
      return true;
    }
    return false;
  }

  /** The name label's width: its text measured in `font`, with its padding and border. */
  private presence_label_width(text: string, font: string): number {
    const context = this.get_presence_color_context();
    let text_width = text.length * PRESENCE_LABEL_FONT_PX * AVERAGE_GLYPH_EM;
    if (context) {
      context.font = font;
      text_width = context.measureText(text).width;
    }
    return Math.ceil(text_width) + 2 * (PRESENCE_LABEL_PADDING + PRESENCE_LABEL_BORDER);
  }

  /**
   * Reserves a spot for a label `width` wide at `top`: `preferred` when it is
   * free, else the leftmost free one. Null when every spot is taken.
   */
  private reserve_label_left(
    preferred: number,
    min_left: number,
    max_left: number,
    top: number,
    width: number,
  ): number | null {
    if (this.reserve_presence_label(preferred, top, width, PRESENCE_LABEL_HEIGHT)) return preferred;
    for (let left = min_left; left <= max_left; left += PRESENCE_LABEL_SCAN_STEP) {
      if (this.reserve_presence_label(left, top, width, PRESENCE_LABEL_HEIGHT)) return left;
    }
    return null;
  }

  private reserve_presence_label(
    left: number,
    top: number,
    width: number,
    height: number,
  ): boolean {
    const right = left + width;
    const bottom = top + height;
    for (let index = 0; index < this.presence_label_bounds_count; index++) {
      const offset = index * LABEL_BOX_FIELDS;
      if (
        right > this.presence_label_bounds[offset]! &&
        left < this.presence_label_bounds[offset + 2]! &&
        bottom > this.presence_label_bounds[offset + 1]! &&
        top < this.presence_label_bounds[offset + 3]!
      ) {
        return false;
      }
    }
    const offset = this.presence_label_bounds_count * LABEL_BOX_FIELDS;
    this.presence_label_bounds[offset] = left;
    this.presence_label_bounds[offset + 1] = top;
    this.presence_label_bounds[offset + 2] = right;
    this.presence_label_bounds[offset + 3] = bottom;
    this.presence_label_bounds_count += 1;
    return true;
  }

  private acquire_presence_label(
    presence: NormalizedPresenceOverlay,
    font: string,
    kind: "chip" | "flag",
    left: number,
    top: number,
    width: number,
    height: number,
  ): void {
    let label = this.presence_label_pool[this.presence_label_cursor];
    if (!label) {
      label = h("div", {
        class: "sheetwrite-presence-label",
        role: "img",
        style: {
          position: "absolute",
          pointerEvents: "none",
          boxSizing: "border-box",
          zIndex: "3",
        },
      });
      this.presence_label_pool[this.presence_label_cursor] = label;
      this.overlay.appendChild(label);
    } else if (label.style.display === "none") {
      label.style.display = "";
    }
    this.presence_label_cursor += 1;
    this.add_presence_hit(presence.actorId, left, top, width, height);

    label.dataset.sheetwritePresenceLabel = presence.actorId;
    label.dataset.presenceKind = kind;
    label.title = presence.identity;
    label.setAttribute("aria-label", `Remote selection: ${presence.identity}`);
    label.textContent = kind === "chip" ? presence.label : "";
    label.style.left = `${left}px`;
    label.style.top = `${top}px`;
    label.style.width = `${width}px`;
    label.style.height = `${height}px`;
    label.style.background = presence.color.css;
    label.style.border = `${PRESENCE_LABEL_BORDER}px solid ${presence.border}`;
    label.style.borderRadius = kind === "chip" ? "4px" : "2px";
    label.style.color = presence.foreground;
    label.style.font = font;
    label.style.lineHeight =
      kind === "chip" ? `${PRESENCE_LABEL_HEIGHT - 2 * PRESENCE_LABEL_BORDER}px` : "0";
    label.style.overflow = "hidden";
    label.style.padding = kind === "chip" ? `0 ${PRESENCE_LABEL_PADDING}px` : "0";
    label.style.textOverflow = "ellipsis";
    label.style.whiteSpace = "nowrap";
  }

  /**
   * Note indicators for the rows the viewport reaches. The note index rebuilds
   * when the note list or the view order changes, never on scroll, and the band
   * lookup keeps the indicators in note order.
   */
  private paint_notes(
    theme: Theme,
    sheet: Sheet,
    content_top: number,
    scroll_left: number,
    client_w: number,
    client_h: number,
  ): void {
    const notes = sheet.notes;
    if (!notes || notes.length === 0) return;

    const geometry_version = this.deps.geometryVersion();
    if (this.note_index_notes !== notes || this.note_index_geometry !== geometry_version) {
      this.note_index.buildFromNotes(notes, this.deps.toViewRow);
      this.note_index_notes = notes;
      this.note_index_geometry = geometry_version;
    }

    const index = this.note_index;
    if (index.count === 0) return;

    const rows = this.deps.rowPanes();
    // Indicators draw over the header band, so the upper edge of the searched
    // range sits one header height above the scroll offset.
    this.pane_bands(
      index,
      content_top + rows.shift - theme.headerHeight,
      content_top + client_h - theme.headerHeight - rows.start + rows.shift,
    );
    const [first_start = 0, first_end = 0, second_start = 0, second_end = 0] = this.bands;
    const order = this.note_paint_order;
    order.length = 0;
    for (let position = first_start; position < first_end; position++) order.push(position);
    for (let position = second_start; position < second_end; position++) order.push(position);
    if (!index.isOrdered) order.sort((left, right) => index.itemAt(left) - index.itemAt(right));
    const frame = {
      contentTop: content_top,
      scrollLeft: scroll_left,
      clientW: client_w,
      clientH: client_h,
    };
    for (const position of order) this.append_note_indicator(notes, position, theme, frame);
  }

  /** The note's marker in the top-right corner of its cell, in each pane that shows the cell. */
  private append_note_indicator(
    notes: readonly CellNote[],
    position: number,
    theme: Theme,
    frame: ButtonFrame,
  ): void {
    const note = notes[this.note_index.itemAt(position)];
    if (!note) return;
    const box = this.deps.cellBox(this.note_index.rowAt(position), note.addr.col);
    // The marker scales with the zoom, as the cell does.
    const size = Math.min(
      NOTE_INDICATOR_SIZE * this.deps.zoom(),
      box.right - box.left,
      box.bottom - box.top,
    );
    this.for_each_pane(box, theme, frame, (rect) => {
      const indicator = this.acquire_rect(
        rect.right - size,
        rect.top,
        size,
        size,
        NOTE_INDICATOR_COLOR,
        "transparent",
      );
      indicator.style.clipPath = "polygon(0 0, 100% 0, 100% 100%)";
    });
  }

  private readonly append_selection_rect = (rect: SelRect): void => {
    const theme = this.paint_theme;
    const sheet = this.paint_sheet;
    if (!theme || !sheet) return;

    let { r0, c0, r1, c1 } = rect;
    const merges = sheet.merges;
    if (merges) {
      const merge_index = prepareMergeIndex(merges);
      let expanded: boolean;
      do {
        expanded = false;
        for (const merge of intersectingMerges(merge_index, r0, r1 + 1, [c0, c1])) {
          if (merge.r1 < r0 || merge.r0 > r1 || merge.c1 < c0 || merge.c0 > c1) continue;
          const next_r0 = Math.min(r0, merge.r0);
          const next_c0 = Math.min(c0, merge.c0);
          const next_r1 = Math.max(r1, merge.r1);
          const next_c1 = Math.max(c1, merge.c1);
          if (next_r0 === r0 && next_c0 === c0 && next_r1 === r1 && next_c1 === c1) continue;
          r0 = next_r0;
          c0 = next_c0;
          r1 = next_r1;
          c1 = next_c1;
          expanded = true;
        }
      } while (expanded);
    }

    this.append_clamped_range(
      r0,
      c0,
      r1,
      c1,
      theme.selection,
      theme.selectionBorder,
      theme,
      sheet,
      this.paint_content_top,
      this.paint_scroll_left,
      this.paint_client_w,
      this.paint_client_h,
    );
  };

  /**
   * The active cell's ring, in every pane that shows the cell. A cell
   * scrolled under another pane is cut at that pane's edge, not moved onto it.
   */
  private paint_focus(
    theme: Theme,
    content_top: number,
    scroll_left: number,
    client_w: number,
    client_h: number,
  ): void {
    const focus = this.deps.selection().focusCell;
    if (!focus || this.deps.isEditing()) return;

    const before = this.cursor;
    this.append_pane_rects(
      this.deps.cellBox(focus.row, focus.col),
      "transparent",
      theme.selectionBorder,
      theme,
      { contentTop: content_top, scrollLeft: scroll_left, clientW: client_w, clientH: client_h },
    );
    for (let index = before; index < this.cursor; index++) {
      const ring = this.pool[index];
      if (ring) ring.style.outlineWidth = "2px";
    }
  }

  private paint_fill_preview(
    theme: Theme,
    sheet: Sheet,
    content_top: number,
    scroll_left: number,
  ): void {
    const fill_target = this.deps.fillTarget();
    if (!fill_target) return;

    const before = this.cursor;
    this.append_clamped_range(
      fill_target.r0,
      fill_target.c0,
      fill_target.r1,
      fill_target.c1,
      "transparent",
      theme.selectionBorder,
      theme,
      sheet,
      content_top,
      scroll_left,
      this.paint_client_w,
      this.paint_client_h,
    );
    for (let i = before; i < this.cursor; i++) {
      const el = this.pool[i];
      if (el) el.style.outlineStyle = "dashed";
    }
  }

  private paint_fill_handle(theme: Theme, content_top: number, scroll_left: number): void {
    const fill_handle = this.deps.fillHandleScreen(content_top, scroll_left);
    if (!fill_handle || this.deps.isEditing()) return;
    // Scrolled away from the selection, the handle is not drawn at all, so a
    // scroll writes nothing to it.
    const { x, y } = fill_handle;
    if (x < -3 || y < -3 || x > this.paint_client_w + 3 || y > this.paint_client_h + 3) return;

    // Its own element, moved only by `translate`: a pooled box changes its
    // left and top as it is reused, and a handle that follows the selection
    // must make no layout shift (and no layout). `translate` composes with
    // the touch screen's `transform: scale(2)`.
    let handle = this.fill_handle_element;
    if (!handle) {
      handle = h("div", "sheetwrite-fill-handle");
      handle.style.cssText =
        "position:absolute;left:0;top:0;width:6px;height:6px;box-sizing:border-box;pointer-events:none;cursor:crosshair;outline-offset:-1px;outline-width:1.5px;outline-style:solid";
      this.overlay.appendChild(handle);
      this.fill_handle_element = handle;
    }
    // Written only when they change: many paints (an edit, a value arriving) leave it in place.
    if (!this.fill_handle_shown) {
      handle.hidden = false;
      this.fill_handle_shown = true;
    }
    if (this.fill_handle_color !== theme.selectionBorder) {
      this.fill_handle_color = theme.selectionBorder;
      handle.style.background = theme.selectionBorder;
      handle.style.outlineColor = theme.selectionBorder;
    }
    if (this.fill_handle_x !== fill_handle.x || this.fill_handle_y !== fill_handle.y) {
      this.fill_handle_x = fill_handle.x;
      this.fill_handle_y = fill_handle.y;
      handle.style.translate = `${fill_handle.x - 3}px ${fill_handle.y - 3}px`;
    }
    this.fill_handle_painted = true;
  }

  /** Excel's tip beside the dragged fill handle: the value the last cell will get. */
  private paint_fill_tip(): void {
    const tip = this.deps.fillTip();
    if (!tip) {
      if (this.tip_element) this.tip_element.hidden = true;
      return;
    }
    let element = this.tip_element;
    if (!element) {
      element = h("div", { class: "sheetwrite-tooltip sheetwrite-fill-tip", role: "tooltip" });
      this.popups.appendChild(element);
      this.tip_element = element;
    }
    element.hidden = false;
    element.textContent = tip.text;
    // Below and right of the pointer, clear of the crosshair.
    element.style.translate = `${tip.x + 12}px ${tip.y + 16}px`;
  }

  /** The Auto Fill Options button just outside the bottom-right corner of the last fill. */
  private paint_auto_fill_button(
    theme: Theme,
    content_top: number,
    scroll_left: number,
    client_w: number,
    client_h: number,
  ): void {
    const target = this.deps.autoFillTarget();
    const corner = target
      ? this.deps.screenRect(target.r1, target.c1, content_top, scroll_left)
      : null;
    const x = corner ? corner.x + corner.w + 1 : 0;
    const y = corner ? corner.y + corner.h + 1 : 0;
    if (
      !corner ||
      this.deps.isEditing() ||
      x < theme.rowHeaderWidth ||
      y < theme.headerHeight ||
      x >= client_w ||
      y >= client_h
    ) {
      if (this.auto_fill_button) this.auto_fill_button.hidden = true;
      return;
    }
    let button = this.auto_fill_button;
    if (!button) {
      button = h(
        "button",
        {
          type: "button",
          class: "sheetwrite-icon-button sheetwrite-auto-fill-options",
          "data-density": "compact",
          title: "Auto Fill Options",
          "aria-label": "Auto Fill Options",
          "aria-haspopup": "menu",
          tabIndex: -1,
        },
        iconNode("autoFillOptions", this.deps.icons()),
      );
      // The grid keeps the focus, so the menu's choice acts on the filled cells
      // (mousedown: WebKit drops a tap's click when its pointerdown is prevented).
      button.addEventListener("mousedown", (event) => event.preventDefault());
      button.addEventListener("click", () => {
        const box = button?.getBoundingClientRect();
        if (box) this.deps.openAutoFillOptions(box.left, box.bottom);
      });
      this.popups.appendChild(button);
      this.auto_fill_button = button;
    }
    button.hidden = false;
    button.style.translate = `${x}px ${y}px`;
  }

  private paint_flash(
    theme: Theme,
    sheet: Sheet,
    content_top: number,
    scroll_left: number,
    client_w: number,
    client_h: number,
  ): void {
    const active_sheet = this.deps.activeSheet();
    const tint = `color-mix(in srgb, ${theme.searchActiveMatch} 45%, transparent)`;
    for (const range of this.flash) {
      if (range.sheet !== active_sheet) continue;
      const first = this.deps.toViewRow(range.start.row);
      const last = this.deps.toViewRow(range.end.row);
      if (first === null || last === null) continue;
      const before = this.cursor;
      this.append_clamped_range(
        Math.min(first, last),
        Math.min(range.start.col, range.end.col),
        Math.max(first, last),
        Math.max(range.start.col, range.end.col),
        tint,
        "transparent",
        theme,
        sheet,
        content_top,
        scroll_left,
        client_w,
        client_h,
      );
      for (let index = before; index < this.cursor; index++) {
        this.pool[index]?.setAttribute("data-sheetwrite-flash", "");
      }
    }
  }

  /**
   * Draw the cut mark as dashes that run clockwise around the cells, the
   * "marching ants" of Excel; still dashes when the user asks for reduced
   * motion. Every piece runs on the document timeline, so a repaint while
   * scrolling does not restart the dashes.
   */
  private paint_cut_mark(
    theme: Theme,
    sheet: Sheet,
    content_top: number,
    scroll_left: number,
    client_w: number,
    client_h: number,
  ): void {
    const mark = this.cut_mark;
    if (!mark || mark.sheet !== this.deps.activeSheet()) return;
    const first = this.deps.toViewRow(mark.start.row);
    const last = this.deps.toViewRow(mark.end.row);
    if (first === null || last === null) return;

    const before = this.cursor;
    this.append_clamped_range(
      Math.min(first, last),
      mark.start.col,
      Math.max(first, last),
      mark.end.col,
      "transparent",
      "transparent",
      theme,
      sheet,
      content_top,
      scroll_left,
      client_w,
      client_h,
    );
    const color = theme.selectionBorder;
    const across = `linear-gradient(90deg, ${color} 50%, transparent 50%)`;
    const down = `linear-gradient(0deg, ${color} 50%, transparent 50%)`;
    const still =
      typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;
    for (let index = before; index < this.cursor; index++) {
      const el = this.pool[index];
      if (!el) continue;
      el.setAttribute("data-sheetwrite-cut", "");
      el.style.outlineStyle = "none";
      el.style.backgroundImage = `${across}, ${across}, ${down}, ${down}`;
      el.style.backgroundRepeat = "repeat-x, repeat-x, repeat-y, repeat-y";
      el.style.backgroundSize = "8px 2px, 8px 2px, 2px 8px, 2px 8px";
      el.style.backgroundPosition = CUT_DASHES_FROM;
      if (still || typeof el.animate !== "function") continue;
      const dashes = el.animate(
        [{ backgroundPosition: CUT_DASHES_FROM }, { backgroundPosition: CUT_DASHES_TO }],
        { duration: 400, iterations: Number.POSITIVE_INFINITY },
      );
      dashes.startTime = 0;
    }
  }

  private col_right(col: number, sheet: Sheet): number {
    // Column widths persist in base units; display geometry is zoomed.
    return this.deps.colLeftOf(col) + (sheet.columns[col]?.width ?? 0) * this.deps.zoom();
  }

  /**
   * The filter button of each header cell in view of the worksheet's
   * AutoFilter and of each table's (see `paint_filter_button`), but those
   * Table Design › Filter Button hides.
   */
  private paint_filter_buttons(sheet: Sheet, frame: ButtonFrame): void {
    for (const { autoFilter: auto_filter, filters, hiddenButtons: hidden } of filterScopes(sheet)) {
      const range = auto_filter?.range;
      const row = range ? this.deps.toViewRow(range.start.row) : null;
      if (!range || row === null) continue;
      for (let col = range.start.col; col <= range.end.col; col++) {
        if (hidden?.has(col) !== true)
          this.paint_filter_button(row, col, filters.has(col), false, frame);
      }
    }
  }

  /**
   * The filter button of a header cell at view `row`, `col`, at the cell's
   * right edge, and its glyph from the icon sheet: `filterArrow`, or
   * `filterActive` when the column or pivot field is `filtered`. A pivot's
   * field buttons are AutoFilter's, as in Excel.
   */
  private paint_filter_button(
    row: number,
    col: number,
    filtered: boolean,
    pivot: boolean,
    frame: ButtonFrame,
  ): void {
    const cell = this.deps.screenRect(row, col, frame.contentTop, frame.scrollLeft);
    if (cell.w <= 0 || cell.x >= frame.clientW || cell.y >= frame.clientH) return;
    // A header row scrolled under the column headers shows no button.
    if (cell.x + cell.w <= 0 || cell.y < this.deps.theme().headerHeight) return;
    const button = filterButtonRect(cell, this.deps.zoom());
    const el = this.acquire_rect(button.x, button.y, button.w, button.h, "", "transparent");
    el.className = "sheetwrite-autofilter-button";
    el.style.outlineStyle = "none";
    el.dataset.filtered = String(filtered);
    if (pivot) el.dataset.pivot = "true";
    const glyph = this.acquire_rect(button.x, button.y, button.w, button.h, "", "transparent");
    glyph.className = "sheetwrite-icon sheetwrite-autofilter-glyph";
    glyph.style.outlineStyle = "none";
    glyph.style.setProperty("--sheetwrite-icon-size", `${button.w}px`);
    glyph.dataset.icon = filtered ? "filterActive" : "filterArrow";
    checkStylePart(glyph, "icons", "The filter buttons");
  }

  /** The field buttons in the header cells of the sheet's pivots that are in view. */
  private paint_pivot_buttons(frame: ButtonFrame): void {
    for (const button of this.deps.pivotButtons()) {
      const row = this.deps.toViewRow(button.row);
      if (row !== null) this.paint_filter_button(row, button.col, button.filtered, true, frame);
    }
  }

  /**
   * The +/- buttons before the labels of pivot items whose field has inner
   * fields that are in view: `pivotCollapse` on an expanded item,
   * `pivotExpand` on a collapsed one, as Excel's buttons show.
   */
  private paint_expand_buttons(frame: ButtonFrame): void {
    if (this.deps.sheet().kind === "dashboard") return;
    const theme = this.deps.theme();
    const header = theme.headerHeight;
    const zoom = this.deps.zoom();
    const dpr = window.devicePixelRatio || 1;
    const glyphs = labelGlyphs(theme.font);
    const line = pivotExpandStroke(dpr, zoom);
    for (const button of this.deps.pivotExpandButtons(frame.contentTop, frame.clientH)) {
      const row = this.deps.toViewRow(button.row);
      if (row === null) continue;
      const cell = this.deps.screenRect(row, button.col, frame.contentTop, frame.scrollLeft);
      if (cell.w <= 0 || cell.x >= frame.clientW || cell.y >= frame.clientH) continue;
      if (cell.x + cell.w <= 0 || cell.y < header) continue;
      const rect = pivotExpandButtonRect(cell, button.indent, zoom, glyphs, dpr);
      if (rect.w <= 0 || rect.x + rect.w > cell.x + cell.w) continue;
      // Drawn as a box whose lines grow with the zoom on whole device
      // pixels, so its edges and sign stay crisp, as Excel's do.
      const box = this.acquire_rect(rect.x, rect.y, rect.w, rect.h, "", "transparent");
      box.className = "sheetwrite-pivot-expand-button";
      box.style.outlineStyle = "none";
      box.style.setProperty("--sheetwrite-expand-line", `${line}px`);
      // The sign keeps a fifth of the box clear at each end, as Excel's does,
      // and as many device pixels each side, so it stays centred.
      const inner = Math.round((rect.w - 2 * line) * dpr);
      const arm = inner - 2 * Math.max(1, Math.round(inner * EXPAND_SIGN_INSET));
      box.style.setProperty("--sheetwrite-expand-arm", `${Math.max(1, arm) / dpr}px`);
      // The glyph it shows: Excel's + on a collapsed item, - on an expanded one.
      box.dataset.icon = button.collapsed ? "pivotExpand" : "pivotCollapse";
      checkStylePart(box, "context-menu", "The +/- buttons");
    }
  }

  /**
   * Excel's empty PivotTable: until a field is added, a box over the cells
   * the report will take, with its name and how to start it.
   */
  private paint_pivot_placeholders(
    theme: Theme,
    sheet: Sheet,
    content_top: number,
    scroll_left: number,
    client_w: number,
    client_h: number,
  ): void {
    if (sheet.kind === "dashboard") return;
    for (const pivot of sheet.pivots ?? []) {
      if (pivot.rows.length > 0 || pivot.columns.length > 0 || pivot.values.length > 0) continue;
      // The report filter rows, one per Filters field and a blank row after
      // them, stay above the box, as the engine lays them out.
      const filters = pivot.filters?.length ?? 0;
      const top = pivot.anchor.row + (filters === 0 ? 0 : filters + 1);
      const first = this.deps.toViewRow(top);
      const last_row = Math.min(top + PIVOT_PLACEHOLDER_ROWS, sheet.rowCount) - 1;
      const last_col =
        Math.min(pivot.anchor.col + PIVOT_PLACEHOLDER_COLS, sheet.columns.length) - 1;
      const last = this.deps.toViewRow(last_row);
      if (first === null || last === null || last_col < pivot.anchor.col) continue;
      const start = this.deps.screenRect(first, pivot.anchor.col, content_top, scroll_left);
      const end = this.deps.screenRect(last, last_col, content_top, scroll_left);
      const width = end.x + end.w - start.x;
      const height = end.y + end.h - start.y;
      if (start.x >= client_w || start.y >= client_h || start.x + width <= 0) continue;
      if (start.y + height <= theme.headerHeight) continue;

      const box = this.acquire_rect(start.x, start.y, width, height, theme.bg, theme.gridLine);
      box.className = "sheetwrite-pivot-placeholder";
      box.style.outlineWidth = "1px";
      box.setAttribute("aria-hidden", "true");
      // The name on the second row, the hint below it, as in Excel's empty report.
      const lines: ReadonlyArray<readonly [number, number, string]> = [
        [start.y + start.h, start.h, pivot.name],
        [start.y + start.h * 2, height - start.h * 2, PIVOT_PLACEHOLDER_HINT],
      ];
      for (const [top, line_height, text] of lines) {
        const line = this.acquire_rect(start.x, top, width, line_height, "", "transparent");
        line.className = "sheetwrite-pivot-placeholder-text";
        line.style.outlineStyle = "none";
        line.style.font = theme.font;
        line.style.color = theme.fg;
        line.style.paddingLeft = `${PIVOT_PLACEHOLDER_PADDING}px`;
        line.setAttribute("aria-hidden", "true");
        line.textContent = text;
      }
    }
  }

  /**
   * What Excel shows beside the active cell of a validation rule: the
   * dropdown arrow of a list rule, and the input message in a box below the
   * cell, starting at its middle. Screen readers hear the input message as
   * the cell's description (`aria-mirror.ts`).
   */
  private paint_validation(
    theme: Theme,
    content_top: number,
    scroll_left: number,
    client_w: number,
    client_h: number,
  ): void {
    const focus = this.deps.selection().focusCell;
    const rule = focus ? this.deps.validationRuleAt(focus.row, focus.col) : undefined;
    const cell =
      focus && rule ? this.deps.screenRect(focus.row, focus.col, content_top, scroll_left) : null;
    if (
      !rule ||
      !cell ||
      cell.y + cell.h <= theme.headerHeight ||
      cell.y >= client_h ||
      cell.x + cell.w <= theme.rowHeaderWidth ||
      cell.x >= client_w
    ) {
      this.input_message?.remove();
      return;
    }

    if (hasListDropdown(rule)) {
      const button = listButtonRect(cell, this.deps.zoom());
      const el = this.acquire_rect(button.x, button.y, button.w, button.h, "", "transparent");
      el.className = "sheetwrite-list-button";
      el.style.outlineStyle = "none";
      const glyph = this.acquire_rect(button.x, button.y, button.w, button.h, "", "transparent");
      glyph.className = "sheetwrite-icon sheetwrite-list-glyph";
      glyph.style.outlineStyle = "none";
      glyph.style.setProperty("--sheetwrite-icon-size", `${button.w}px`);
      glyph.dataset.icon = "filterArrow";
    }
    if (!hasInputMessage(rule)) {
      this.input_message?.remove();
      return;
    }

    let card = this.input_message;
    if (!card) {
      card = h("div", {
        class: "sheetwrite-card sheetwrite-input-message",
        "aria-hidden": "true",
      });
      card.style.position = "absolute";
      card.style.pointerEvents = "none";
      this.input_message = card;
    }
    card.replaceChildren(
      h("strong", { hidden: !rule.inputTitle }, rule.inputTitle ?? ""),
      h("span", null, rule.inputMessage ?? ""),
    );
    card.style.left = `${Math.round(cell.x + cell.w / 2)}px`;
    card.style.top = `${Math.round(cell.y + cell.h + INPUT_MESSAGE_GAP)}px`;
    if (!card.isConnected) this.popups.appendChild(card);
  }

  /**
   * Hand out the next pooled rect div, applying the mutable style fields. Static
   * setup (position, pointer-events, outline-offset, box-sizing) is written once
   * at creation. Outline width/style are rewritten to their defaults each time
   * so a div previously used as a focus ring (2px) or fill preview (dashed)
   * comes back clean; a hidden div is re-shown and any leftover cursor cleared.
   */
  private acquire_rect(
    left: number,
    top: number,
    width: number,
    height: number,
    background: string,
    border: string,
  ): HTMLDivElement {
    let el = this.pool[this.cursor];
    if (!el) {
      el = h("div", {
        style: {
          position: "absolute",
          pointerEvents: "none",
          outlineOffset: "-1px",
          boxSizing: "border-box",
        },
      });
      this.pool[this.cursor] = el;
      this.overlay.appendChild(el);
    } else if (el.style.display === "none") {
      el.style.display = "";
    }
    this.cursor++;
    if (el.hasAttribute("data-sheetwrite-cut")) end_cut_dashes(el);

    el.style.clipPath = "";
    if (el.className) el.className = "";
    el.removeAttribute("data-filtered");
    el.removeAttribute("data-pivot");
    el.removeAttribute("data-icon");
    el.style.removeProperty("--sheetwrite-icon-size");
    el.style.removeProperty("--sheetwrite-expand-line");
    el.style.removeProperty("--sheetwrite-expand-arm");
    el.textContent = "";
    el.removeAttribute("data-sheetwrite-presence");
    el.removeAttribute("data-sheetwrite-flash");
    el.removeAttribute("data-sheetwrite-presence-range");
    el.removeAttribute("aria-hidden");
    el.removeAttribute("title");
    el.style.color = "";
    el.style.font = "";
    el.style.lineHeight = "";
    el.style.paddingLeft = "";
    el.style.left = `${left}px`;
    el.style.top = `${top}px`;
    el.style.width = `${Math.max(0, width)}px`;
    el.style.height = `${Math.max(0, height)}px`;
    el.style.background = background;
    el.style.outlineColor = border;
    el.style.outlineWidth = "1.5px";
    el.style.outlineStyle = "solid";
    if (el.style.cursor) el.style.cursor = "";
    return el;
  }

  /** Hide pool divs left over past `cursor` from earlier, busier passes. */
  private hide_surplus(): void {
    for (let i = this.cursor; i < this.pool.length; i++) {
      const el = this.pool[i]!;
      if (el.hasAttribute("data-sheetwrite-cut")) end_cut_dashes(el);
      el.removeAttribute("data-sheetwrite-presence");
      el.removeAttribute("data-sheetwrite-flash");
      // A hidden filter button must not stay one, for queries and styles alike.
      if (el.className) el.className = "";
      el.removeAttribute("data-filtered");
      el.removeAttribute("data-pivot");
      el.removeAttribute("data-icon");
      el.removeAttribute("data-sheetwrite-presence-range");
      el.removeAttribute("aria-hidden");
      el.removeAttribute("title");
      el.textContent = "";
      if (el.style.display !== "none") el.style.display = "none";
    }
  }

  private hide_surplus_presence_labels(): void {
    for (let index = this.presence_label_cursor; index < this.presence_label_pool.length; index++) {
      const label = this.presence_label_pool[index]!;
      label.removeAttribute("data-sheetwrite-presence-label");
      label.removeAttribute("data-presence-kind");
      label.removeAttribute("title");
      label.removeAttribute("aria-label");
      label.textContent = "";
      if (label.style.display !== "none") label.style.display = "none";
    }
  }
}
