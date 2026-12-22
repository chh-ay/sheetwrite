import { chartsInstalled, createChartRenderer } from "./chart-backend.js";
import { CHART_KIND_LABELS } from "./chart-definition.js";
import { h } from "./dom.js";
import type { GeometryLayoutController } from "./geometry-layout-controller.js";
import { iconNode } from "./icons/resolve.js";
import { ChartTools, keepFieldButtonsShown } from "./object-tools.js";
import { type PictureMenuActions, pictureMenuItems } from "./picture-menu.js";
import { PictureImages } from "./picture-view.js";
import { type MountedSlicer, mountSlicer, type SlicerSelection } from "./slicer-view.js";
import { checkStylePart } from "./style-parts.js";
import { TapMenu } from "./tap-menu.js";
import type {
  ChartAnchor,
  ChartDefinition,
  ChartKind,
  ChartRef,
  ChartRenderer,
  MountedChart,
} from "./types/chart.js";
import type { SheetId } from "./types/coordinates.js";
import type { ContextMenuItem, IconOverrides } from "./types/grid.js";
import type {
  PictureAnchor,
  PictureCell,
  PictureRef,
  SheetPicture,
  WorkbookMedia,
} from "./types/picture.js";
import type { Theme } from "./types/render.js";
import type { SheetSlicer } from "./types/slicer.js";
import type { Store } from "./types/store.js";

/** Smallest box, in document pixels, that a resize can make. */
const MIN_OBJECT_SIZE = 16;
/** Pointer travel, in screen pixels, before a press becomes a drag. */
const DRAG_THRESHOLD = 3;
/** Hidden data rows walked forward to find where a hidden anchor row collapses to. */
const HIDDEN_ROW_WALK_LIMIT = 4_096;
/** Pixels that one wheel "line" scrolls when the browser reports line deltas. */
const WHEEL_LINE_PX = 16;
/** Pixels that one wheel "page" scrolls when the browser reports page deltas. */
const WHEEL_PAGE_PX = 400;

/** Name of a chart kind as screen readers and the plain frame say it, such as "Column chart". */
function chart_name(kind: ChartKind): string {
  return `${CHART_KIND_LABELS[kind]} chart`;
}

/** Resize handle directions: the sign of each axis the handle moves. */
const HANDLES = [
  { name: "nw", x: -1, y: -1 },
  { name: "n", x: 0, y: -1 },
  { name: "ne", x: 1, y: -1 },
  { name: "e", x: 1, y: 0 },
  { name: "se", x: 1, y: 1 },
  { name: "s", x: 0, y: 1 },
  { name: "sw", x: -1, y: 1 },
  { name: "w", x: -1, y: 0 },
] as const;

type HandleDirection = (typeof HANDLES)[number];

type ArrowKey = "ArrowUp" | "ArrowDown" | "ArrowLeft" | "ArrowRight";
/** What opened an object's menu, which sets where it opens and what it focuses. */
type MenuOpener = "pointer" | "touch" | "keyboard";

/**
 * Frozen panes and a split: an object lives in the pane of its anchor cell,
 * and a copy shows in each other pane that shows part of it.
 */
type PaneName = "top-left" | "top-right" | "bottom-left" | "bottom-right";
const PANE_NAMES: readonly PaneName[] = ["top-left", "top-right", "bottom-left", "bottom-right"];

/** One field button of a PivotChart, as Excel draws them on the chart. */
export interface PivotChartFieldButton {
  /** Row fields sit on the axis, column fields in the legend. */
  readonly axis: "rows" | "columns";
  /** The pivot's source field. */
  readonly field: number;
  readonly label: string;
  /** Whether a filter of the field hides items, which the button's glyph shows. */
  readonly filtered: boolean;
}

export interface ObjectLayerOptions {
  viewport: HTMLElement;
  scroller: HTMLElement;
  store: Store;
  geometry: GeometryLayoutController;
  activeSheet: () => SheetId;
  /** Charts on the active sheet, in drawing order. */
  charts: () => readonly ChartDefinition[];
  theme: () => Theme;
  zoom: () => number;
  readOnly: () => boolean;
  /** Commit one `setChart` on the active sheet; one undo step. */
  setChart: (chart: ChartDefinition) => void;
  /** Commit one `removeChart` on the active sheet; one undo step. */
  removeChart: (id: string) => void;
  focusGrid: () => void;
  /** The host's glyph overrides, for the Edit chart button. */
  icons: () => IconOverrides | undefined;
  onSelect: (chart: ChartRef | null) => void;
  /** Emits `chart-activate`: Enter, and Edit chart on its menu or its frame. */
  onActivate: (chart: ChartRef) => void;
  /** Open the chart panel of an activated chart; with the charts add-on only. */
  openPanel: (chart: ChartRef) => void;
  /** Open the Chart Elements flyout of a selected chart beside its button. */
  onElements: (chart: ChartRef, anchor: HTMLElement) => void;
  /** Open the Format pane of a chart, from Format Chart Area…. */
  onFormat: (chart: ChartRef) => void;
  /** Open a context menu at a client point; with `bar`, the touch action bar by that box. */
  openMenu: (
    items: readonly ContextMenuItem[],
    clientX: number,
    clientY: number,
    opening: { readonly keyboard: boolean; readonly bar?: DOMRect },
  ) => void;
  /** Slicers and timelines on the active sheet, drawn over its charts. */
  slicers: () => readonly SheetSlicer[];
  /** Commit one `setSlicer` on the active sheet; one undo step. */
  setSlicer: (slicer: SheetSlicer) => void;
  /** Commit one `removeSlicer`; one undo step. */
  removeSlicer: (id: string) => void;
  /** Filter the PivotTables of a slicer or timeline; one undo step. */
  selectSlicerItems: (slicer: SheetSlicer, selection: SlicerSelection) => void;
  /** The selected slicer or timeline, whose contextual tab shows; null when none is. */
  onSelectSlicer: (slicer: SheetSlicer | null) => void;
  /** The field buttons of a chart over a pivot: its row fields on the axis, its column fields in the legend. */
  pivotChartFields: (chart: ChartDefinition) => readonly PivotChartFieldButton[];
  /** Open the dropdown of a PivotChart field button under it, as its pivot's header button does. */
  openPivotChartField: (chart: ChartDefinition, button: PivotChartFieldButton, at: DOMRect) => void;
  /** Whether a key press is the grid's undo or redo shortcut, which works with an object focused. */
  isHistoryShortcut: (event: KeyboardEvent) => boolean;
  /**
   * Run the grid's Copy, Cut or Paste for a key press on a focused picture;
   * returns whether the key was one of them.
   */
  pictureClipboardKey: (event: KeyboardEvent, picture: PictureRef) => boolean;
  /** Pictures on the active sheet, in drawing order, drawn under its charts and slicers. */
  pictures: () => readonly SheetPicture[];
  /** The workbook's image with ID `id`. */
  media: (id: string) => WorkbookMedia | undefined;
  /** Commit one `setPicture` on the active sheet; one undo step. */
  setPicture: (picture: SheetPicture) => void;
  /** Commit one `removePicture` on the active sheet; one undo step. */
  removePicture: (id: string) => void;
  /** What the menu of the picture `id` on the active sheet runs. */
  pictureMenu: (id: string) => PictureMenuActions;
  /** The selected picture; null when none is. */
  onSelectPicture: (picture: PictureRef | null) => void;
}

/** Live preview of a drag, in screen pixels, applied on top of the committed anchor. */
interface DragPreview {
  dx: number;
  dy: number;
  dw: number;
  dh: number;
}

interface PlacedBox {
  pane: PaneName;
  x: number;
  y: number;
  width: number;
  height: number;
}

/** A picture as the layer holds it, tagged so it tells apart from charts and slicers. */
interface PictureObject {
  readonly kind: "picture";
  readonly id: string;
  readonly picture: SheetPicture;
}

/** What a frame holds: a chart, a slicer or timeline, or a picture. */
type LayerObject = ChartDefinition | SheetSlicer | PictureObject;

function is_slicer(object: LayerObject): object is SheetSlicer {
  return object.kind === "slicer" || object.kind === "timeline";
}

function is_picture(object: LayerObject): object is PictureObject {
  return object.kind === "picture";
}

function is_chart(object: LayerObject): object is ChartDefinition {
  return !is_slicer(object) && !is_picture(object);
}

/** The entry key of an object: charts, slicers and pictures each have IDs of their own. */
function object_key(object: LayerObject): string {
  const kind = is_slicer(object) ? "slicer" : is_picture(object) ? "picture" : "chart";
  return `${kind}:${object.id}`;
}

interface ObjectEntry {
  object: LayerObject;
  readonly frame: HTMLDivElement;
  readonly mounted: MountedChart | null;
  readonly fallbackTitle: HTMLElement | null;
  readonly slicer: MountedSlicer | null;
  /** A PivotChart's field buttons; null for any other object. */
  readonly fields: HTMLDivElement | null;
  /** A chart's Chart Elements and Edit chart buttons; null without the charts add-on or for another object. */
  tools: ChartTools | null;
  label: string;
  /** Last box written to the DOM; `null` until the first placement. */
  box: PlacedBox | null;
  preview: DragPreview | null;
  /** Copies in the other panes that show part of the object; `null` until one does. */
  copies: Map<PaneName, ObjectCopy> | null;
}

/**
 * A chart drawn again in another pane that shows part of it, as Excel draws
 * an object in every pane of a split or frozen panes. The entry's own frame
 * stays in the pane of its anchor cell and takes focus; a copy is hidden from
 * screen readers, and a press on it selects, moves or resizes the chart.
 */
interface ObjectCopy {
  readonly frame: HTMLDivElement;
  readonly mounted: MountedChart | null;
  readonly fallbackTitle: HTMLElement | null;
  x: number;
  y: number;
  width: number;
  height: number;
}

/** Sizes of the leading and trailing panes on each axis, in screen pixels. */
interface PaneExtents {
  leadWidth: number;
  bodyWidth: number;
  leadHeight: number;
  bodyHeight: number;
}

interface DragSession {
  readonly entry: ObjectEntry;
  readonly pointerId: number;
  readonly startX: number;
  readonly startY: number;
  /** `null` moves the object; a direction resizes it from that handle. */
  readonly handle: HandleDirection | null;
  isActive: boolean;
}

/** A content position, in zoomed pixels from the top-left of the cell area. */
interface ContentPoint {
  x: number;
  y: number;
}

/** The view row and visible column an anchor resolves to, and whether either collapsed. */
interface ResolvedAnchor {
  viewRow: number;
  col: number;
  isRowCollapsed: boolean;
  isColCollapsed: boolean;
}

/**
 * Accessible name of an object: a chart's title and kind, a slicer's
 * caption, or a picture's alt text, else its name. A decorative picture
 * says so, as screen readers skip it while reading the sheet.
 */
function object_label(object: LayerObject): string {
  if (is_slicer(object)) return `${object.caption ?? object.name}, ${object.kind}`;
  if (is_picture(object)) {
    const { picture } = object;
    const name = picture.name ?? "Picture";
    if (picture.decorative) return `${name}, decorative`;
    return picture.altText?.trim() || name;
  }
  const title = object.title?.trim();
  return title ? `${title}, ${chart_name(object.kind).toLowerCase()}` : chart_name(object.kind);
}

/**
 * Floating objects inside the grid viewport. Mounts one host element per chart
 * on the active sheet, places it from its anchor on every render frame and owns
 * object selection, move, resize, nudge and delete. Content comes from the
 * registered `ChartRenderer`; without one, a plain frame shows the title.
 */
export class ObjectLayer {
  private readonly root: HTMLDivElement;
  private readonly panes: Record<PaneName, HTMLDivElement>;
  private readonly entries = new Map<string, ObjectEntry>();
  private renderer: ChartRenderer | null = null;
  private sheet: SheetId | null = null;
  /** `object_key` of the selected object. */
  private selected_key: string | null = null;
  private drag: DragSession | null = null;
  private last_content_top = 0;
  private last_scroll_left = 0;
  private readonly pane_extents: PaneExtents = {
    leadWidth: 0,
    bodyWidth: 0,
    leadHeight: 0,
    bodyHeight: 0,
  };
  private is_read_only_shown: boolean | null = null;
  private destroyed = false;
  /** On touch, a tap on the selected chart opens its menu. */
  private readonly tap_menu = new TapMenu();
  private readonly pictures: PictureImages;

  constructor(private readonly options: ObjectLayerOptions) {
    this.pictures = new PictureImages(options.media);
    const root = h("div", "sheetwrite-object-layer");
    root.style.cssText = "position:absolute;inset:0;pointer-events:none;";
    this.panes = {
      "top-left": create_pane("top-left"),
      "top-right": create_pane("top-right"),
      "bottom-left": create_pane("bottom-left"),
      "bottom-right": create_pane("bottom-right"),
    };
    for (const name of PANE_NAMES) root.appendChild(this.panes[name]);
    this.root = root;
    this.setTheme(options.theme());
    root.addEventListener("wheel", this.on_wheel, { passive: false });
    options.viewport.appendChild(root);

    // A press on a cell belongs to the grid and ends object selection.
    options.scroller.addEventListener("pointerdown", this.on_grid_pointer_down);
  }

  get selected(): ChartRef | null {
    const entry = this.selected_key === null ? undefined : this.entries.get(this.selected_key);
    return entry === undefined || !is_chart(entry.object) || this.sheet === null
      ? null
      : { sheet: this.sheet, id: entry.object.id };
  }

  get selectedPicture(): PictureRef | null {
    const entry = this.selected_key === null ? undefined : this.entries.get(this.selected_key);
    return entry === undefined || !is_picture(entry.object) || this.sheet === null
      ? null
      : { sheet: this.sheet, id: entry.object.id };
  }

  /** Mount and unmount hosts to match the pictures, charts and slicers on the active sheet. */
  sync(): void {
    if (this.destroyed) return;
    const sheet = this.options.activeSheet();
    if (sheet !== this.sheet) {
      this.clear();
      this.sheet = sheet;
    }

    // Drawing order: pictures in their list's order, then charts, then slicers.
    const objects: LayerObject[] = [
      ...this.options.pictures().map((picture) => picture_object(picture)),
      ...this.options.charts(),
      ...this.options.slicers(),
    ];
    const present = new Set<string>();
    let is_reordered = false;
    let previous_frame: Element | null = null;
    for (const object of objects) {
      const key = object_key(object);
      present.add(key);
      let entry = this.entries.get(key);
      // A picture that shows another image is drawn again.
      if (
        entry &&
        is_picture(object) &&
        is_picture(entry.object) &&
        entry.object.picture.media !== object.picture.media
      ) {
        this.unmount(entry);
        entry = undefined;
      }
      if (entry) this.update(entry, object);
      else {
        entry = this.mount(object, sheet);
        this.entries.set(key, entry);
      }
      // A frame that sits before the one drawn under it was moved in the drawing order.
      if (
        previous_frame !== null &&
        previous_frame.parentNode === entry.frame.parentNode &&
        entry.frame.compareDocumentPosition(previous_frame) & Node.DOCUMENT_POSITION_FOLLOWING
      ) {
        is_reordered = true;
      }
      previous_frame = entry.frame;
    }

    for (const [key, entry] of this.entries) {
      if (!present.has(key)) this.unmount(entry);
    }
    if (is_reordered) this.restack(objects);
  }

  /** Put every frame back in drawing order, a later one over an earlier one. */
  private restack(objects: readonly LayerObject[]): void {
    for (const object of objects) {
      const entry = this.entries.get(object_key(object));
      if (!entry) continue;
      const had_focus = entry.frame.contains(document.activeElement);
      entry.frame.parentNode?.appendChild(entry.frame);
      if (had_focus) entry.frame.focus({ preventScroll: true });
      for (const copy of entry.copies?.values() ?? [])
        copy.frame.parentNode?.appendChild(copy.frame);
    }
  }

  /** Place every host for the current scroll position; the grid calls this each render frame. */
  place(contentTop: number, scrollLeft: number): void {
    if (this.destroyed) return;
    this.last_content_top = contentTop;
    this.last_scroll_left = scrollLeft;
    const read_only = this.options.readOnly();
    if (read_only !== this.is_read_only_shown) {
      this.is_read_only_shown = read_only;
      this.root.dataset.readonly = String(read_only);
    }
    if (this.entries.size === 0) return;

    this.place_panes();
    for (const entry of this.entries.values()) this.place_entry(entry, contentTop, scrollLeft);
  }

  /** Select the chart `id` on the active sheet, or deselect with `null`. */
  select(id: string | null, focus = false): void {
    this.select_key(id === null ? null : `chart:${id}`, focus);
  }

  /** Select the picture `id` on the active sheet, or deselect with `null`. */
  selectPicture(id: string | null, focus = false): void {
    this.select_key(id === null ? null : `picture:${id}`, focus);
  }

  /** The size a picture on the active sheet shows at now, in CSS pixels. */
  pictureSize(picture: SheetPicture): { width: number; height: number } {
    const { width, height } = this.box_anchor({ kind: "picture", id: picture.id, picture });
    return { width, height };
  }

  /** An anchor of `picture`'s mode, `size` large, with its top-left corner at the top-left of `at`. */
  pictureAnchorAt(
    picture: SheetPicture,
    at: { readonly row: number; readonly col: number },
    size: { readonly width: number; readonly height: number },
  ): PictureAnchor {
    const box = { row: at.row, col: at.col, offsetX: 0, offsetY: 0, ...size };
    return this.picture_anchor(picture, box);
  }

  /** Select the object of `key`, or deselect with `null`. */
  private select_key(key: string | null, focus = false): void {
    const entry = key === null ? undefined : this.entries.get(key);
    const next_key = entry ? object_key(entry.object) : null;
    if (next_key !== this.selected_key) {
      const previous = this.selected_key === null ? undefined : this.entries.get(this.selected_key);
      if (previous) {
        show_selected(previous, false);
        if (previous.tools?.clear()) reserve_field_buttons(previous);
      }
      this.selected_key = next_key;
      if (entry) {
        show_selected(entry, true);
        this.place_tools(entry);
      }
      this.options.onSelect(this.selected);
      this.options.onSelectSlicer(
        entry !== undefined && is_slicer(entry.object) ? entry.object : null,
      );
      this.options.onSelectPicture(this.selectedPicture);
    }
    // Placement follows the grid's scroll, so focus must not scroll the pane.
    if (focus && entry) entry.frame.focus({ preventScroll: true });
  }

  /**
   * Copy the grid's theme into the custom properties charts paint with, so a
   * `theme` option or `setTheme` reaches the charts as it does the cells. They
   * are set on the layer, an ancestor of every chart, so a host rule on
   * `.sheetwrite-object` still overrides them.
   */
  setTheme(theme: Theme): void {
    const style = this.root.style;
    style.setProperty("--sheetwrite-bg", theme.bg);
    style.setProperty("--sheetwrite-fg", theme.fg);
    style.setProperty("--sheetwrite-grid-line", theme.gridLine);
    style.setProperty("--sheetwrite-selection-border", theme.selectionBorder);
    style.setProperty("--sheetwrite-font", theme.font);
  }

  destroy(): void {
    if (this.destroyed) return;
    this.destroyed = true;
    this.cancel_drag();
    this.tap_menu.cancel();
    this.options.scroller.removeEventListener("pointerdown", this.on_grid_pointer_down);
    for (const entry of this.entries.values()) dispose_entry(entry);
    this.entries.clear();
    this.renderer?.dispose();
    this.renderer = null;
    this.root.remove();
  }

  private clear(): void {
    this.cancel_drag();
    if (this.selected_key !== null) this.select_key(null);
    for (const entry of this.entries.values()) dispose_entry(entry);
    this.entries.clear();
  }

  private mount(object: LayerObject, sheet: SheetId): ObjectEntry {
    const { frame, host } = create_frame(object);
    frame.tabIndex = -1;
    // A chart is a group, not an image: the renderer's SVG is the image and
    // carries the series description, and children of an image are hidden
    // from screen readers. A picture is the image, named by its alt text.
    frame.setAttribute("role", is_picture(object) ? "img" : "group");
    frame.setAttribute(
      "aria-roledescription",
      is_slicer(object) ? object.kind : is_picture(object) ? "picture" : "chart",
    );
    frame.setAttribute("aria-current", "false");

    // Objects paint in document order, so a later one covers an earlier one.
    this.panes["bottom-right"].appendChild(frame);
    checkStylePart(frame, "charts", "The chart");

    let drawn: Pick<ObjectEntry, "mounted" | "fallbackTitle"> = {
      mounted: null,
      fallbackTitle: null,
    };
    let slicer: MountedSlicer | null = null;
    if (is_picture(object)) {
      drawn = { mounted: this.pictures.draw(host, frame, object.picture), fallbackTitle: null };
    } else if (is_slicer(object)) {
      slicer = mountSlicer(
        host,
        {
          store: this.options.store,
          sheet,
          readOnly: this.options.readOnly,
          icons: this.options.icons,
          select: this.options.selectSlicerItems,
          save: this.options.setSlicer,
        },
        object,
      );
    } else {
      const zoom = this.options.zoom();
      const size = { width: object.anchor.width * zoom, height: object.anchor.height * zoom };
      drawn = this.draw(host, { sheet, id: object.id }, size);
    }
    // Excel's PivotChart field buttons: axis fields at the bottom left, legend fields at the top right.
    let fields: HTMLDivElement | null = null;
    if (is_chart(object) && object.pivot !== undefined) {
      fields = h("div", "sheetwrite-chart-fields");
      frame.append(fields);
    }

    const entry: ObjectEntry = {
      object,
      frame,
      ...drawn,
      slicer,
      fields,
      tools: null,
      label: "",
      box: null,
      preview: null,
      copies: null,
    };
    this.update(entry, object);
    // Without the charts add-on a chart is a frame with its title, and its
    // editing tools come with the add-on.
    if (is_chart(object) && chartsInstalled()) this.add_chart_tools(frame, entry);
    this.listen(frame, entry);
    frame.addEventListener("keydown", (event) => this.on_object_key_down(event, entry));
    return entry;
  }

  /** The Edit chart and Chart Elements buttons of a chart's frame. */
  private add_chart_tools(frame: HTMLDivElement, entry: ObjectEntry): void {
    // iOS opens no menu on a long press, so on a touch screen the selected
    // chart shows its Edit chart command, as Excel mobile shows a toolbar on
    // a selected chart; styles show it for a coarse pointer only.
    const edit = h(
      "button",
      { type: "button", class: "sheetwrite-button sheetwrite-object-edit", tabIndex: -1 },
      iconNode("chart", this.options.icons()),
      "Edit chart",
    );

    // Excel's Chart Elements button (+) beside a selected chart; styles show
    // it on the selected frame of an editable grid only.
    const elements = h(
      "button",
      {
        type: "button",
        class: "sheetwrite-button sheetwrite-object-elements",
        tabIndex: -1,
        title: "Chart Elements",
        "aria-label": "Chart Elements",
        "aria-haspopup": "dialog",
        "aria-expanded": "false",
      },
      iconNode("chartElements", this.options.icons()),
    );
    const tools = h("div", "sheetwrite-object-tools", edit, elements);
    frame.append(tools);
    entry.tools = new ChartTools(frame, tools);

    // A press on a button is not a move of the chart or a tap on it.
    edit.addEventListener("pointerdown", (event) => event.stopPropagation());
    edit.addEventListener("click", (event) => {
      if (entry.tools?.isOwnClick(event)) this.activate(entry);
    });
    elements.addEventListener("pointerdown", (event) => event.stopPropagation());
    elements.addEventListener("click", (event) => {
      if (this.options.readOnly() || !entry.tools?.isOwnClick(event)) return;
      this.options.onElements(this.ref_of(entry), elements);
    });
  }

  /** Draw `chart` into `host` with the registered renderer, else a frame with its title. */
  private draw(
    host: HTMLElement,
    chart: ChartRef,
    size: { width: number; height: number },
  ): { mounted: MountedChart | null; fallbackTitle: HTMLElement | null } {
    // Resolved on each mount, so a renderer registered after the grid was made still draws.
    this.renderer ??= createChartRenderer(this.options.store);
    if (this.renderer)
      return { mounted: this.renderer.mount(host, chart, size), fallbackTitle: null };
    const fallback_title = h("div", "sheetwrite-object-fallback");
    host.append(fallback_title);
    return { mounted: null, fallbackTitle: fallback_title };
  }

  /** A press or a context menu on `frame`, the entry's own or a copy, acts on the chart. */
  private listen(frame: HTMLDivElement, entry: ObjectEntry): void {
    frame.addEventListener("pointerdown", (event) => this.on_object_pointer_down(event, entry));
    frame.addEventListener("contextmenu", (event) => {
      // Ours replaces the browser's menu, and the grid's cell menu must not open too.
      event.preventDefault();
      event.stopPropagation();
      // A long press on Android comes as a touch context menu.
      const touch = event instanceof PointerEvent && event.pointerType === "touch";
      this.open_menu(entry, event.clientX, event.clientY, touch ? "touch" : "pointer");
    });
  }

  private update(entry: ObjectEntry, object: LayerObject): void {
    entry.object = object;
    const label = object_label(object);
    if (label !== entry.label) {
      entry.label = label;
      entry.frame.setAttribute("aria-label", label);
    }
    if (is_slicer(object)) {
      // A slicer shows its PivotTables' filters, which any change may move.
      entry.slicer?.update(object);
      return;
    }
    if (is_picture(object)) return;
    if (entry.fields !== null) {
      this.draw_field_buttons(entry.fields, object);
      reserve_field_buttons(entry);
    }
    // Without a renderer the frame shows the title, else the kind, so a chart is never blank.
    const text = object.title?.trim() || chart_name(object.kind);
    if (entry.fallbackTitle && entry.fallbackTitle.textContent !== text) {
      entry.fallbackTitle.textContent = text;
    }
    for (const copy of entry.copies?.values() ?? []) {
      if (copy.fallbackTitle && copy.fallbackTitle.textContent !== text) {
        copy.fallbackTitle.textContent = text;
      }
    }
  }

  /** A PivotChart's field buttons, drawn again on each change: its pivot's filters may have moved. */
  private draw_field_buttons(container: HTMLDivElement, chart: ChartDefinition): void {
    const zones = {
      rows: h("div", { "data-zone": "axis" }),
      columns: h("div", { "data-zone": "legend" }),
    };
    for (const field of this.options.pivotChartFields(chart)) {
      const button = h(
        "button",
        {
          type: "button",
          class: "sheetwrite-chart-field",
          "aria-haspopup": "dialog",
          "aria-label": `${field.label}, field button`,
        },
        field.label,
        iconNode(field.filtered ? "filterActive" : "filterArrow", this.options.icons()),
      );
      button.addEventListener("click", () =>
        this.options.openPivotChartField(chart, field, button.getBoundingClientRect()),
      );
      zones[field.axis].appendChild(button);
    }
    container.replaceChildren(zones.rows, zones.columns);
  }

  private unmount(entry: ObjectEntry): void {
    if (this.drag?.entry === entry) this.cancel_drag();
    const had_focus = entry.frame.contains(document.activeElement);
    dispose_entry(entry);
    const key = object_key(entry.object);
    this.entries.delete(key);
    if (this.selected_key === key) this.select_key(null);

    // Focus would fall to the document body; keep keyboard users in the grid.
    if (had_focus) this.options.focusGrid();
  }

  private place_panes(): void {
    const { geometry } = this.options;
    const theme = this.options.theme();
    const left = theme.rowHeaderWidth;
    const top = theme.headerHeight;
    // The scroller's client box leaves out its scroll bars, which objects must not cover.
    const right = Math.max(left, this.options.scroller.clientWidth);
    const bottom = Math.max(top, this.options.scroller.clientHeight);
    const columns = geometry.columnPanes();
    const rows = geometry.rowPanes();
    // A split bar between the panes belongs to none of them.
    const lead_right = Math.min(right, left + columns.lead);
    const lead_bottom = Math.min(bottom, top + rows.lead);
    const body_left = Math.min(right, left + columns.start);
    const body_top = Math.min(bottom, top + rows.start);
    const extents = this.pane_extents;
    extents.leadWidth = lead_right - left;
    extents.bodyWidth = right - body_left;
    extents.leadHeight = lead_bottom - top;
    extents.bodyHeight = bottom - body_top;
    write_pane(this.panes["top-left"], left, top, lead_right, lead_bottom);
    write_pane(this.panes["top-right"], body_left, top, right, lead_bottom);
    write_pane(this.panes["bottom-left"], left, body_top, lead_right, bottom);
    write_pane(this.panes["bottom-right"], body_left, body_top, right, bottom);
  }

  /**
   * Place a chart in the pane of its anchor cell, and a copy in each other
   * pane that shows part of it, clipped by that pane, as Excel draws objects
   * in every pane of a split or frozen panes. A split's panes can both show
   * the anchor cell; the chart then lives in the one the cell places in (see
   * `GeometryLayoutController.rowInLead`), the active pane first.
   */
  private place_entry(entry: ObjectEntry, content_top: number, scroll_left: number): void {
    const { geometry } = this.options;
    const zoom = this.options.zoom();
    const anchor = this.box_anchor(entry.object);
    const resolved = this.resolve_anchor(anchor);
    const rows = geometry.rowPanes();
    const columns = geometry.columnPanes();

    // The box in content space, from the geometry that places the cell editor and the note card.
    let x =
      geometry.columnLeft(resolved.col) + (resolved.isColCollapsed ? 0 : anchor.offsetX * zoom);
    let y =
      geometry.rowOffset(resolved.viewRow) + (resolved.isRowCollapsed ? 0 : anchor.offsetY * zoom);
    let width = anchor.width * zoom;
    let height = anchor.height * zoom;
    const preview = entry.preview;
    if (preview) {
      x += preview.dx;
      y += preview.dy;
      width = Math.max(MIN_OBJECT_SIZE * zoom, width + preview.dw);
      height = Math.max(MIN_OBJECT_SIZE * zoom, height + preview.dh);
    }
    // Content offset at each pane's near edge: a leading pane's own scroll,
    // the trailing pane's from the scroller (see `trailingScroll`).
    const left_shift = columns.leadScroll;
    const right_shift = scroll_left + columns.shift;
    const top_shift = rows.leadScroll;
    const bottom_shift = content_top + rows.shift;

    const is_top = geometry.rowInLead(resolved.viewRow, content_top);
    const is_left = geometry.columnInLead(resolved.col, scroll_left);
    this.write_box(entry, {
      pane: pane_name(is_top, is_left),
      x: x - (is_left ? left_shift : right_shift),
      y: y - (is_top ? top_shift : bottom_shift),
      width,
      height,
    });
    // One pane: no copies.
    if (rows.lead <= 0 && columns.lead <= 0) {
      if (entry.copies) for (const name of PANE_NAMES) drop_copy(entry, name);
      return;
    }

    const extents = this.pane_extents;
    for (const name of PANE_NAMES) {
      const top = name === "top-left" || name === "top-right";
      const left = name === "top-left" || name === "bottom-left";
      if ((top && rows.lead <= 0) || (left && columns.lead <= 0)) {
        drop_copy(entry, name);
        continue;
      }
      const copy_x = x - (left ? left_shift : right_shift);
      const copy_y = y - (top ? top_shift : bottom_shift);
      const shows =
        (top !== is_top || left !== is_left) &&
        copy_x < (left ? extents.leadWidth : extents.bodyWidth) &&
        copy_x + width > 0 &&
        copy_y < (top ? extents.leadHeight : extents.bodyHeight) &&
        copy_y + height > 0;
      if (shows) this.show_copy(entry, name, copy_x, copy_y, width, height);
      else hide_copy(entry, name);
    }
  }

  /** Show the copy of `entry` in `pane` at a pane-local box, drawing it the first time. */
  private show_copy(
    entry: ObjectEntry,
    pane: PaneName,
    x: number,
    y: number,
    width: number,
    height: number,
  ): void {
    // A slicer shows in the pane of its anchor cell only.
    if (is_slicer(entry.object)) return;
    entry.copies ??= new Map();
    let copy = entry.copies.get(pane);
    if (!copy) {
      const { frame, host } = create_frame(entry.object);
      frame.setAttribute("aria-hidden", "true");
      frame.toggleAttribute("data-selected", this.selected_key === object_key(entry.object));
      frame.style.width = `${width}px`;
      frame.style.height = `${height}px`;
      this.panes[pane].appendChild(frame);
      const sheet = this.sheet ?? this.options.activeSheet();
      const object = entry.object;
      const drawn = is_picture(object)
        ? { mounted: this.pictures.draw(host, frame, object.picture), fallbackTitle: null }
        : this.draw(host, { sheet, id: object.id }, { width, height });
      copy = { frame, ...drawn, x: Number.NaN, y: Number.NaN, width, height };
      entry.copies.set(pane, copy);
      this.update(entry, entry.object);
      this.listen(frame, entry);
    }
    const { frame } = copy;
    if (frame.style.display === "none") frame.style.display = "";
    if (copy.x !== x || copy.y !== y) {
      copy.x = x;
      copy.y = y;
      frame.style.transform = `translate(${x}px, ${y}px)`;
    }
    if (copy.width !== width || copy.height !== height) {
      copy.width = width;
      copy.height = height;
      frame.style.width = `${width}px`;
      frame.style.height = `${height}px`;
      copy.mounted?.resize(width, height);
    }
  }

  private write_box(entry: ObjectEntry, box: PlacedBox): void {
    const previous = entry.box;
    const { frame } = entry;
    if (previous?.pane !== box.pane) {
      const had_focus = frame.contains(document.activeElement);
      this.panes[box.pane].appendChild(frame);
      // Moving a node to another parent drops its focus.
      if (had_focus) frame.focus({ preventScroll: true });
    }
    if (previous?.x !== box.x || previous.y !== box.y) {
      frame.style.transform = `translate(${box.x}px, ${box.y}px)`;
    }
    const is_resized = previous?.width !== box.width || previous.height !== box.height;
    if (is_resized) {
      frame.style.width = `${box.width}px`;
      frame.style.height = `${box.height}px`;
    }
    entry.box = box;

    // The first placement uses the size that `mount` received.
    if (is_resized && previous) entry.mounted?.resize(box.width, box.height);
    // Buttons that wrap at a new width, or a frame placed for the first time, take new room.
    if (entry.fields !== null) {
      keepFieldButtonsShown(entry.fields, box, this.pane_extents);
      if (is_resized || previous?.pane !== box.pane) reserve_field_buttons(entry);
    }
    if (this.selected_key === object_key(entry.object)) this.place_tools(entry);
  }

  /** Put a selected chart's buttons on the first side of it that its pane shows. */
  private place_tools(entry: ObjectEntry): void {
    if (entry.box && entry.tools?.place(entry.box, this.pane_extents)) reserve_field_buttons(entry);
  }

  /** The view row and visible column of an anchor; hidden rows and columns collapse forward. */
  private resolve_anchor(anchor: ChartAnchor): ResolvedAnchor {
    const { geometry } = this.options;
    const row_count = geometry.rowCount;
    let view_row: number | null = null;
    let is_row_collapsed = false;
    for (let walked = 0; walked < HIDDEN_ROW_WALK_LIMIT; walked++) {
      view_row = geometry.toViewRow(anchor.row + walked);
      if (view_row !== null) {
        is_row_collapsed = walked > 0;
        break;
      }
    }
    if (view_row === null) {
      view_row = row_count;
      is_row_collapsed = true;
    }

    const columns = geometry.columnIndices;
    const col = columns[lower_bound(columns, anchor.col)];
    return {
      viewRow: Math.min(view_row, row_count),
      isRowCollapsed: is_row_collapsed,
      // Past the last visible column, the object sits at the right edge of the cells.
      col: col ?? anchor.col,
      isColCollapsed: col !== anchor.col,
    };
  }

  /** Top-left of an object in content space, in zoomed pixels. */
  private content_origin(anchor: ChartAnchor): ContentPoint {
    const { geometry } = this.options;
    const zoom = this.options.zoom();
    const resolved = this.resolve_anchor(anchor);
    const offset_x = resolved.isColCollapsed ? 0 : anchor.offsetX * zoom;
    const offset_y = resolved.isRowCollapsed ? 0 : anchor.offsetY * zoom;
    return {
      x: geometry.columnLeft(resolved.col) + offset_x,
      y: geometry.rowOffset(resolved.viewRow) + offset_y,
    };
  }

  /** The cell and offsets of a content point; the inverse of `content_origin`. */
  private anchor_at(point: ContentPoint, size: { width: number; height: number }): ChartAnchor {
    const { geometry } = this.options;
    const zoom = this.options.zoom();
    const columns = geometry.columnIndices;
    const x = Math.max(0, point.x);
    const y = Math.max(0, point.y);

    const hit_column = geometry.columnAtX(x);
    const col = hit_column === -1 ? (columns[columns.length - 1] ?? 0) : hit_column;
    const last_row = Math.max(0, geometry.rowCount - 1);
    const view_row = Math.min(geometry.rowAtOffset(y), last_row);
    return {
      row: geometry.toDataRow(view_row),
      col,
      offsetX: Math.max(0, Math.round((x - geometry.columnLeft(col)) / zoom)),
      offsetY: Math.max(0, Math.round((y - geometry.rowOffset(view_row)) / zoom)),
      width: Math.round(size.width),
      height: Math.round(size.height),
    };
  }

  /**
   * The box an object sits in, as a chart's anchor: its top-left cell, the
   * offsets into it and its size, in document pixels. A picture's box comes
   * from its own anchor and, for `twoCell` and `absolute`, from where the
   * view puts its cells now, so it follows resized and hidden rows.
   */
  private box_anchor(object: LayerObject): ChartAnchor {
    if (!is_picture(object)) return object.anchor;
    const anchor = object.picture.anchor;
    if (anchor.kind === "oneCell") {
      const { from } = anchor;
      return { ...from, width: anchor.width, height: anchor.height };
    }
    const zoom = this.options.zoom();
    if (anchor.kind === "absolute") {
      const size = { width: anchor.width, height: anchor.height };
      return this.anchor_at({ x: anchor.x * zoom, y: anchor.y * zoom }, size);
    }
    const from = this.content_origin({ ...anchor.from, width: 0, height: 0 });
    const to = this.content_origin({ ...anchor.to, width: 0, height: 0 });
    return {
      ...anchor.from,
      width: Math.max(0, (to.x - from.x) / zoom),
      height: Math.max(0, (to.y - from.y) / zoom),
    };
  }

  /** `picture`'s anchor for the box `box`, of the same kind as its current one. */
  private picture_anchor(picture: SheetPicture, box: ChartAnchor): PictureAnchor {
    const kind = picture.anchor.kind;
    const from: PictureCell = {
      row: box.row,
      col: box.col,
      offsetX: box.offsetX,
      offsetY: box.offsetY,
    };
    if (kind === "oneCell") return { kind, from, width: box.width, height: box.height };
    const zoom = this.options.zoom();
    const origin = this.content_origin(box);
    if (kind === "absolute") {
      return {
        kind,
        x: Math.round(origin.x / zoom),
        y: Math.round(origin.y / zoom),
        width: box.width,
        height: box.height,
      };
    }
    const end = this.anchor_at(
      { x: origin.x + box.width * zoom, y: origin.y + box.height * zoom },
      { width: 0, height: 0 },
    );
    return {
      kind,
      from,
      to: { row: end.row, col: end.col, offsetX: end.offsetX, offsetY: end.offsetY },
    };
  }

  private commit_anchor(entry: ObjectEntry, anchor: ChartAnchor): void {
    const current = this.box_anchor(entry.object);
    const is_same =
      anchor.row === current.row &&
      anchor.col === current.col &&
      anchor.offsetX === current.offsetX &&
      anchor.offsetY === current.offsetY &&
      anchor.width === current.width &&
      anchor.height === current.height;
    if (is_same) return;
    const object = entry.object;
    if (is_picture(object)) {
      const picture = structuredClone(object.picture);
      this.options.setPicture({ ...picture, anchor: this.picture_anchor(picture, anchor) });
    } else if (is_slicer(object)) {
      this.options.setSlicer({ ...structuredClone(object), anchor });
    } else {
      this.options.setChart({ ...structuredClone(object), anchor });
    }
  }

  private readonly on_grid_pointer_down = (): void => {
    this.select(null);
  };

  private readonly on_wheel = (event: WheelEvent): void => {
    // Objects sit outside the scroller, so a wheel over one would not scroll the cells.
    if (!(event.target instanceof Element) || !event.target.closest(".sheetwrite-object")) return;
    const scale =
      event.deltaMode === WheelEvent.DOM_DELTA_LINE
        ? WHEEL_LINE_PX
        : event.deltaMode === WheelEvent.DOM_DELTA_PAGE
          ? WHEEL_PAGE_PX
          : 1;
    event.preventDefault();
    this.options.scroller.scrollTop += event.deltaY * scale;
    this.options.scroller.scrollLeft += event.deltaX * scale;
  };

  private on_object_pointer_down(event: PointerEvent, entry: ObjectEntry): void {
    if (event.button !== 0 || this.drag) return;
    const key = object_key(entry.object);
    const was_selected = this.selected_key === key;
    // A slicer's buttons and menus take their own presses; the slicer is selected too.
    if (event.target instanceof Element && event.target.closest("button, select") !== null) {
      this.select_key(key);
      return;
    }
    // Keep the press away from text selection and from the grid's own pointer handling.
    event.preventDefault();
    event.stopPropagation();
    this.select_key(key, true);
    if (event.pointerType === "touch") {
      const { clientX: x, clientY: y } = event;
      // A press that moves the object is no tap.
      this.tap_menu.press(
        event,
        DRAG_THRESHOLD,
        was_selected
          ? () => {
              if (this.entries.get(key) === entry) this.open_menu(entry, x, y, "touch");
            }
          : null,
      );
    }
    if (this.options.readOnly()) return;

    const target = event.target instanceof HTMLElement ? event.target : null;
    const handle_name = target?.dataset.handle;
    this.drag = {
      entry,
      pointerId: event.pointerId,
      startX: event.clientX,
      startY: event.clientY,
      handle: HANDLES.find((candidate) => candidate.name === handle_name) ?? null,
      isActive: false,
    };
    // Document listeners follow the pointer outside the object; pointer capture
    // is not needed and fails for synthetic pointers.
    document.addEventListener("pointermove", this.on_drag_move);
    document.addEventListener("pointerup", this.on_drag_end);
    document.addEventListener("pointercancel", this.on_drag_cancel);
  }

  private readonly on_drag_move = (event: PointerEvent): void => {
    const drag = this.drag;
    if (!drag || event.pointerId !== drag.pointerId) return;
    const dx = this.options.geometry.layoutDx(event.clientX - drag.startX);
    const dy = event.clientY - drag.startY;
    if (!drag.isActive && Math.hypot(dx, dy) < DRAG_THRESHOLD) return;
    drag.isActive = true;
    event.preventDefault();
    drag.entry.preview = this.preview_of(drag, dx, dy, event.shiftKey);
    this.place_again(drag.entry);
  };

  private readonly on_drag_end = (event: PointerEvent): void => {
    const drag = this.drag;
    if (!drag || event.pointerId !== drag.pointerId) return;
    const preview = this.preview_of(
      drag,
      this.options.geometry.layoutDx(event.clientX - drag.startX),
      event.clientY - drag.startY,
      event.shiftKey,
    );
    const is_active = drag.isActive;
    this.end_drag();
    if (is_active) this.commit_preview(drag.entry, preview);
    // A no-op commit leaves the box at its preview position.
    this.place_again(drag.entry);
  };

  private readonly on_drag_cancel = (event: PointerEvent): void => {
    if (this.drag && event.pointerId === this.drag.pointerId) this.cancel_drag();
  };

  private cancel_drag(): void {
    const drag = this.drag;
    if (!drag) return;
    this.end_drag();
    this.place_again(drag.entry);
  }

  private end_drag(): void {
    const drag = this.drag;
    if (!drag) return;
    this.drag = null;
    drag.entry.preview = null;
    document.removeEventListener("pointermove", this.on_drag_move);
    document.removeEventListener("pointerup", this.on_drag_end);
    document.removeEventListener("pointercancel", this.on_drag_cancel);
  }

  /** Place one object at once for the last frame's scroll position. */
  private place_again(entry: ObjectEntry): void {
    if (this.destroyed || this.entries.get(object_key(entry.object)) !== entry) return;
    this.place_entry(entry, this.last_content_top, this.last_scroll_left);
  }

  /**
   * The preview of a drag. A corner handle keeps a picture's proportions, as
   * Excel's Lock aspect ratio does; Shift keeps them for an unlocked one.
   */
  private preview_of(drag: DragSession, dx: number, dy: number, shift: boolean): DragPreview {
    const preview = preview_for(drag.handle, dx, dy);
    const object = drag.entry.object;
    const handle = drag.handle;
    if (!is_picture(object) || handle === null || handle.x === 0 || handle.y === 0) return preview;
    if ((object.picture.lockAspectRatio ?? true) === shift) return preview;
    const zoom = this.options.zoom();
    const box = this.box_anchor(object);
    return keep_ratio(preview, handle, box.width * zoom, box.height * zoom);
  }

  /** Turn a screen-pixel preview into one anchor change. */
  private commit_preview(entry: ObjectEntry, preview: DragPreview): void {
    const zoom = this.options.zoom();
    const anchor = this.box_anchor(entry.object);
    const origin = this.content_origin(anchor);
    const width = Math.max(MIN_OBJECT_SIZE, anchor.width + preview.dw / zoom);
    const height = Math.max(MIN_OBJECT_SIZE, anchor.height + preview.dh / zoom);
    const next = this.anchor_at(
      { x: origin.x + preview.dx, y: origin.y + preview.dy },
      { width, height },
    );
    this.commit_anchor(entry, next);
  }

  private on_object_key_down(event: KeyboardEvent, entry: ObjectEntry): void {
    // Undo and redo belong to the grid. Other keys must not reach it: it would
    // move the cell cursor, start an edit, or cut and paste the cells behind.
    if (this.options.isHistoryShortcut(event)) return;
    // A slicer's buttons and its time level menu take their own keys.
    if (event.target !== entry.frame) return;
    event.stopPropagation();
    if (is_picture(entry.object) && this.options.pictureClipboardKey(event, this.ref_of(entry))) {
      event.preventDefault();
      return;
    }
    if (event.ctrlKey || event.metaKey || event.altKey) return;

    // Shift+F10 and the ContextMenu key open the menu at the chart, as on a cell.
    if (event.key === "ContextMenu" || (event.key === "F10" && event.shiftKey)) {
      event.preventDefault();
      const box = entry.frame.getBoundingClientRect();
      this.open_menu(entry, box.left, box.top, "keyboard");
      return;
    }

    const is_read_only = this.options.readOnly();
    switch (event.key) {
      case "Escape":
        event.preventDefault();
        this.select_key(null);
        this.options.focusGrid();
        return;
      case "Enter":
        event.preventDefault();
        this.activate(entry);
        return;
      case "Delete":
      case "Backspace": {
        event.preventDefault();
        if (is_read_only) return;
        const object = entry.object;
        if (is_picture(object)) this.options.removePicture(object.id);
        else if (is_slicer(object)) this.options.removeSlicer(object.id);
        else this.options.removeChart(object.id);
        return;
      }
      case "ArrowUp":
      case "ArrowDown":
      case "ArrowLeft":
      case "ArrowRight":
        event.preventDefault();
        if (!is_read_only) this.nudge(entry, event.key, event.shiftKey);
        return;
      default:
        return;
    }
  }

  /** Open the chart's panel: Enter, and Edit chart on its menu or its frame. */
  private activate(entry: ObjectEntry): void {
    if (!is_chart(entry.object)) return;
    this.select(entry.object.id);
    const ref = this.ref_of(entry);
    this.options.onActivate(ref);
    // The chart panel comes with the charts add-on; without it, a chart is a frame with its title.
    if (chartsInstalled()) this.options.openPanel(ref);
  }

  private ref_of(entry: ObjectEntry): ChartRef {
    return { sheet: this.sheet ?? this.options.activeSheet(), id: entry.object.id };
  }

  /**
   * Select the chart and open its menu; Escape gives focus back to it. Edit
   * chart does what Enter does; a read-only grid can open the chart's panel
   * but not delete the chart. Edit chart and Format Chart Area come with the
   * charts add-on.
   */
  private open_menu(entry: ObjectEntry, client_x: number, client_y: number, by: MenuOpener): void {
    const object = entry.object;
    this.select_key(object_key(object), true);
    const keyboard = by === "keyboard";
    if (is_picture(object)) {
      const { options } = this;
      const items = pictureMenuItems(
        object.picture,
        options.pictures(),
        options.pictureMenu(object.id),
      );
      // On touch a picture's menu is the action bar beside it, as a cell's is.
      const bar = by === "touch" ? entry.frame.getBoundingClientRect() : undefined;
      options.openMenu(items, client_x, client_y, { keyboard, ...(bar ? { bar } : {}) });
      return;
    }
    if (!is_chart(object)) return;
    const ref = this.ref_of(entry);
    const editable = (): boolean => !this.options.readOnly();
    const items: ContextMenuItem[] = [
      {
        id: "editChart",
        label: "Edit chart",
        icon: "chart",
        visible: chartsInstalled,
        onClick: () => this.activate(entry),
      },
      {
        id: "formatChartArea",
        label: "Format Chart Area…",
        icon: "formatChartArea",
        visible: () => chartsInstalled() && editable(),
        onClick: () => this.options.onFormat(ref),
      },
      { action: "separator" },
      {
        id: "deleteChart",
        label: "Delete chart",
        icon: "delete",
        visible: editable,
        onClick: () => {
          this.options.removeChart(object.id);
          // The menu would hand focus back to the chart it opened on, which no
          // longer exists; whether its frame is gone yet depends on timing.
          // Focus the grid so Ctrl+Z, arrows and typing keep working.
          this.options.focusGrid();
        },
      },
    ];
    this.options.openMenu(items, client_x, client_y, { keyboard });
  }

  /** Move by one document pixel, or by one cell with `by_cell`; one commit per press. */
  private nudge(entry: ObjectEntry, key: ArrowKey, by_cell: boolean): void {
    const dx = this.options.geometry.layoutDx(
      key === "ArrowLeft" ? -1 : key === "ArrowRight" ? 1 : 0,
    );
    const dy = key === "ArrowUp" ? -1 : key === "ArrowDown" ? 1 : 0;
    const anchor = this.box_anchor(entry.object);
    if (!by_cell) {
      const zoom = this.options.zoom();
      const origin = this.content_origin(anchor);
      const moved = { x: origin.x + dx * zoom, y: origin.y + dy * zoom };
      this.commit_anchor(entry, this.anchor_at(moved, anchor));
      return;
    }

    const { geometry } = this.options;
    const resolved = this.resolve_anchor(anchor);
    const last_row = Math.max(0, geometry.rowCount - 1);
    const view_row = Math.min(last_row, Math.max(0, resolved.viewRow + dy));
    this.commit_anchor(entry, {
      ...anchor,
      row: dy === 0 ? anchor.row : geometry.toDataRow(view_row),
      col: dx === 0 ? anchor.col : geometry.nextVisibleColumn(resolved.col, dx === 1 ? 1 : -1),
    });
  }
}

function create_pane(name: PaneName): HTMLDivElement {
  const pane = h("div", { class: "sheetwrite-object-pane", "data-pane": name });
  // `clip`, not `hidden`: a hidden overflow still scrolls when a chart gets
  // focus or scrollIntoView, which would slide every chart off its cells.
  pane.style.cssText = "position:absolute;overflow:clip;pointer-events:none;";
  return pane;
}

function write_pane(
  pane: HTMLDivElement,
  left: number,
  top: number,
  right: number,
  bottom: number,
): void {
  write_style(pane.style, "left", `${left}px`);
  write_style(pane.style, "top", `${top}px`);
  write_style(pane.style, "width", `${Math.max(0, right - left)}px`);
  write_style(pane.style, "height", `${Math.max(0, bottom - top)}px`);
}

/** Write only changed values: this runs on every scroll frame. */
function write_style(
  style: CSSStyleDeclaration,
  property: "left" | "top" | "width" | "height",
  value: string,
): void {
  if (style[property] !== value) style[property] = value;
}

function show_selected(entry: ObjectEntry, is_selected: boolean): void {
  entry.frame.toggleAttribute("data-selected", is_selected);
  entry.frame.setAttribute("aria-current", String(is_selected));
  entry.frame.tabIndex = is_selected ? 0 : -1;
  for (const copy of entry.copies?.values() ?? []) {
    copy.frame.toggleAttribute("data-selected", is_selected);
  }
}

/**
 * Tell a chart how much of its top and bottom its PivotChart field buttons,
 * and its own buttons while they sit inside it, cover, so its legend, title
 * and plot sit clear of them, as Excel lays them out.
 * Reads the buttons' layout, so it runs only once the frame is in the page.
 */
function reserve_field_buttons(entry: ObjectEntry): void {
  const { fields, tools } = entry;
  if (fields === null && tools === null) return;
  if (!entry.frame.isConnected || entry.mounted?.reserve === undefined) return;
  let top = tools?.insideBottom() ?? 0;
  let bottom = 0;
  for (const zone of fields?.children ?? []) {
    if (!(zone instanceof HTMLElement) || zone.childElementCount === 0) continue;
    if (zone.dataset.zone === "legend") top = Math.max(top, zone.offsetTop + zone.offsetHeight);
    else bottom = Math.max(bottom, entry.frame.clientHeight - zone.offsetTop);
  }
  entry.mounted.reserve({ top, bottom });
}

function dispose_entry(entry: ObjectEntry): void {
  entry.mounted?.dispose();
  entry.slicer?.dispose();
  entry.frame.remove();
  for (const name of PANE_NAMES) drop_copy(entry, name);
}

/** An object's frame: the host it draws in and the resize handles, the parts a chart's copies share. */
function create_frame(object: LayerObject): { frame: HTMLDivElement; host: HTMLDivElement } {
  const frame = h("div", {
    class: "sheetwrite-ring sheetwrite-object",
    "data-slicer-id": is_slicer(object) ? object.id : null,
    "data-chart-id": is_chart(object) ? object.id : null,
    "data-picture-id": is_picture(object) ? object.id : null,
  });
  frame.style.cssText = "position:absolute;left:0;top:0;pointer-events:auto;";

  const host = h("div", "sheetwrite-object-host");
  frame.append(
    host,
    ...HANDLES.map((handle) =>
      h("div", {
        class: "sheetwrite-object-handle",
        "data-handle": handle.name,
        "aria-hidden": "true",
      }),
    ),
  );
  return { frame, host };
}

function pane_name(is_top: boolean, is_left: boolean): PaneName {
  if (is_top) return is_left ? "top-left" : "top-right";
  return is_left ? "bottom-left" : "bottom-right";
}

/** Hide the copy of `entry` in `pane` while that pane shows none of it; it stays drawn. */
function hide_copy(entry: ObjectEntry, pane: PaneName): void {
  const copy = entry.copies?.get(pane);
  if (copy && copy.frame.style.display !== "none") copy.frame.style.display = "none";
}

/** Dispose of the copy of `entry` in `pane`, which no longer exists. */
function drop_copy(entry: ObjectEntry, pane: PaneName): void {
  const copy = entry.copies?.get(pane);
  if (!copy) return;
  copy.mounted?.dispose();
  copy.frame.remove();
  entry.copies?.delete(pane);
}

/** Screen-pixel change of position and size for a move (`handle` null) or a resize. */
function preview_for(handle: HandleDirection | null, dx: number, dy: number): DragPreview {
  if (handle === null) return { dx, dy, dw: 0, dh: 0 };
  return {
    // A left or top handle moves that edge: the box moves and shrinks by the same amount.
    dx: handle.x === -1 ? dx : 0,
    dy: handle.y === -1 ? dy : 0,
    dw: handle.x * dx,
    dh: handle.y * dy,
  };
}

/**
 * `preview` of a corner handle, scaled on both axes by the axis that moved
 * the box more, so the box keeps its proportions.
 */
function keep_ratio(
  preview: DragPreview,
  handle: HandleDirection,
  width: number,
  height: number,
): DragPreview {
  if (width <= 0 || height <= 0) return preview;
  const scale_x = (width + preview.dw) / width;
  const scale_y = (height + preview.dh) / height;
  const scale = Math.abs(scale_x - 1) >= Math.abs(scale_y - 1) ? scale_x : scale_y;
  const dw = width * scale - width;
  const dh = height * scale - height;
  return { dx: handle.x === -1 ? -dw : 0, dy: handle.y === -1 ? -dh : 0, dw, dh };
}

/** A picture as the layer holds it. */
function picture_object(picture: SheetPicture): PictureObject {
  return { kind: "picture", id: picture.id, picture };
}

/** First index in ascending `values` whose value is at least `target`. */
function lower_bound(values: readonly number[], target: number): number {
  let low = 0;
  let high = values.length;
  while (low < high) {
    const middle = (low + high) >>> 1;
    if ((values[middle] ?? Number.POSITIVE_INFINITY) < target) low = middle + 1;
    else high = middle;
  }
  return low;
}
