// Excel's chart buttons beside a selected chart: Chart Elements (+), and Edit
// chart on a touch screen. Excel puts them just outside the chart's right
// edge, so they never cover the chart's own title, legend or PivotChart field
// buttons. Here the pane that clips the chart must show them too, so they go
// to the first side with room: right, left, below, above. Only a chart that
// leaves no room on any side takes them inside, in the top row a PivotChart
// keeps clear for its legend field buttons, left of those: a press that
// selects the chart then moves no button under the pointer. Where that row
// is too narrow for both, they take the row under it ("inside-under"). The
// chart keeps the rows they take clear (see `reserve_field_buttons`).

/** How far from the frame's right edge the buttons sit while inside it (charts.css). */
const TOOLS_INSET = "--sheetwrite-object-tools-inset";

/** Where the buttons sit; also the frame's `data-tools`, which styles them. */
export type ToolsSide = "right" | "left" | "below" | "above" | "inside" | "inside-under";

/** A box in its pane's coordinates, in screen pixels. */
interface PaneBox {
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
}

/** A chart's box in the pane it lives in, named as the object layer names panes. */
interface PlacedBox extends PaneBox {
  readonly pane: "top-left" | "top-right" | "bottom-left" | "bottom-right";
}

/** Sizes of the leading and trailing panes on each axis, in screen pixels. */
interface PaneExtents {
  readonly leadWidth: number;
  readonly bodyWidth: number;
  readonly leadHeight: number;
  readonly bodyHeight: number;
}

/**
 * The buttons' outer size stacked in a column, beside the chart, and in a
 * row, over, under or inside it; the padding around them; and the room a
 * PivotChart's legend field buttons take from the frame's right edge.
 */
interface ToolsSize {
  readonly column: { readonly width: number; readonly height: number };
  readonly row: { readonly width: number; readonly height: number };
  readonly padding: number;
  readonly legend: number;
}

/** The first side of `box` where the pane, `pane` large, shows the whole of the buttons. */
function tools_side(
  box: PaneBox,
  pane: { readonly width: number; readonly height: number },
  size: ToolsSize,
): ToolsSide {
  if (box.x + box.width + size.column.width <= pane.width) return "right";
  if (box.x - size.column.width >= 0) return "left";
  if (box.y + box.height + size.row.height <= pane.height) return "below";
  if (box.y - size.row.height >= 0) return "above";
  const shown = Math.min(pane.width, box.x + box.width) - Math.max(0, box.x);
  return size.row.width + size.legend <= shown ? "inside" : "inside-under";
}

/** The shift last written to each field-button zone: the browser rewrites `translate` as it parses it. */
const zone_shifts = new WeakMap<HTMLElement, string>();

/** A zone's inset from its own side of the chart, plus the same from the pane's edge it must not cross. */
const ZONE_INSETS = "2 * var(--sheetwrite-space-xs)";

/**
 * One axis of a field-button zone's shift: `cut` pixels, which bring it to
 * the shown part's edge, and then back into the pane when the shown part is
 * a strip narrower than the zone. `room` is the distance from the zone's own
 * side of the chart to the pane's edge it must not cross: the start edge
 * (left or top) when `is_start_edge`, else the end edge. `100%` in
 * `translate` is the zone's own size, so this needs no layout read.
 */
function zone_shift(cut: number, room: number, is_start_edge: boolean): string {
  return is_start_edge
    ? `max(${cut}px, calc(${ZONE_INSETS} + 100% - ${room}px))`
    : `min(${cut}px, calc(${room}px - ${ZONE_INSETS} - 100%))`;
}

/**
 * Keep a PivotChart's field buttons whole on the part of the chart its pane
 * shows, as Excel keeps them on the chart: the legend's at the visible top
 * right, the axis's at the visible bottom left. A chart wider or taller than
 * the pane would otherwise leave them cut by the pane's edge; a chart out of
 * view keeps them on it, out of view.
 */
export function keepFieldButtonsShown(
  fields: HTMLElement,
  box: PlacedBox,
  extents: PaneExtents,
): void {
  const pane = pane_size(box, extents);
  const cut_right = Math.min(0, pane.width - box.x - box.width);
  const cut_bottom = Math.min(0, pane.height - box.y - box.height);
  const cut_left = Math.max(0, -box.x);
  const cut_top = Math.max(0, -box.y);
  const is_cut = cut_right !== 0 || cut_bottom !== 0 || cut_left !== 0 || cut_top !== 0;
  const right = box.x + box.width;
  const bottom = box.y + box.height;
  const shows = box.x < pane.width && right > 0 && box.y < pane.height && bottom > 0;
  for (const zone of fields.children) {
    if (!(zone instanceof HTMLElement)) continue;
    const is_legend = zone.dataset.zone === "legend";
    const shift =
      !is_cut || !shows
        ? ""
        : is_legend
          ? `${zone_shift(cut_right, right, true)} ${zone_shift(cut_top, pane.height - box.y, false)}`
          : `${zone_shift(cut_left, pane.width - box.x, false)} ${zone_shift(cut_bottom, bottom, true)}`;
    if ((zone_shifts.get(zone) ?? "") === shift) continue;
    zone_shifts.set(zone, shift);
    zone.style.translate = shift;
  }
}

function pane_size(box: PlacedBox, extents: PaneExtents): { width: number; height: number } {
  return {
    width: box.pane.endsWith("left") ? extents.leadWidth : extents.bodyWidth,
    height: box.pane.startsWith("top") ? extents.leadHeight : extents.bodyHeight,
  };
}

/** The buttons of one chart frame and the side they sit on while it is selected. */
export class ChartTools {
  readonly element: HTMLDivElement;
  private size: ToolsSize | null = null;
  #side: ToolsSide | null = null;
  private shift = "";
  private inset = "";

  /** The button a pointer press began on; a click it did not begin on is not this button's. */
  private pressed: EventTarget | null = null;

  constructor(
    private readonly frame: HTMLElement,
    element: HTMLDivElement,
  ) {
    this.element = element;
    // Capture: each button stops its press from reaching the chart.
    frame.addEventListener(
      "pointerdown",
      (event) => {
        const target = event.target instanceof Element ? event.target : null;
        this.pressed =
          target !== null && element.contains(target) ? target.closest("button") : null;
      },
      { capture: true },
    );
  }

  /**
   * Whether a click belongs to the button it reached. Inside the chart the
   * buttons appear where the press that selected it landed, and the click
   * that ends that press must not run them; a keyboard click (detail 0) does.
   */
  isOwnClick(event: MouseEvent): boolean {
    const is_own = event.detail === 0 || this.pressed === event.currentTarget;
    this.pressed = null;
    return is_own;
  }

  get side(): ToolsSide | null {
    return this.#side;
  }

  /**
   * Put the buttons on the first side of `box` with room, measuring them the
   * first time after a selection. Returns whether they moved into or out of
   * the chart, which changes the room the chart keeps clear.
   */
  place(box: PlacedBox, extents: PaneExtents): boolean {
    const pane = pane_size(box, extents);
    this.size ??= this.measure();
    const side = tools_side(box, pane, this.size);
    // Beside a chart cut by the pane's top, the buttons come down to its first
    // row on screen; over, under or inside one cut by the pane's far edge,
    // they come back to that edge.
    const is_beside = side === "right" || side === "left";
    const x = is_beside ? 0 : Math.min(0, pane.width - box.x - box.width);
    const y = is_beside ? Math.max(0, Math.min(-box.y, box.height - this.size.column.height)) : 0;
    const shift = x === 0 && y === 0 ? "" : `${x}px ${y}px`;
    if (shift !== this.shift) {
      this.shift = shift;
      this.element.style.translate = shift;
    }
    const inset = `${this.size.legend}px`;
    if (inset !== this.inset) {
      this.inset = inset;
      this.frame.style.setProperty(TOOLS_INSET, inset);
    }
    return this.set_side(side);
  }

  /** Forget the side and the size, as the frame is no longer selected; returns whether they were inside. */
  clear(): boolean {
    this.size = null;
    return this.set_side(null);
  }

  /** How far down the frame the buttons reach while they sit inside it, else 0. */
  insideBottom(): number {
    if (this.#side?.startsWith("inside") !== true || this.size === null) return 0;
    return this.element.offsetTop + this.element.offsetHeight - this.size.padding;
  }

  private set_side(side: ToolsSide | null): boolean {
    const previous = this.#side;
    if (side === previous) return false;
    this.#side = side;
    if (side === null) this.frame.removeAttribute("data-tools");
    else this.frame.dataset.tools = side;
    return side?.startsWith("inside") === true || previous?.startsWith("inside") === true;
  }

  /** The buttons shown now, with the padding that keeps them clear of the frame. */
  private measure(): ToolsSize {
    const style = getComputedStyle(this.element);
    const padding = Number.parseFloat(style.paddingTop) || 0;
    const edges = 2 * padding;
    const gap = Number.parseFloat(style.rowGap) || 0;
    let summed_width = 0;
    let summed_height = 0;
    let widest = 0;
    let tallest = 0;
    let shown = 0;
    for (const button of this.element.children) {
      // Edit chart takes no room where it is hidden, off a touch screen.
      if (!(button instanceof HTMLElement) || button.offsetWidth === 0) continue;
      summed_width += button.offsetWidth;
      summed_height += button.offsetHeight;
      widest = Math.max(widest, button.offsetWidth);
      tallest = Math.max(tallest, button.offsetHeight);
      shown += 1;
    }
    const gaps = Math.max(0, shown - 1) * gap;
    const legend = this.frame.querySelector<HTMLElement>('[data-zone="legend"]');
    return {
      column: { width: widest + edges, height: summed_height + gaps + edges },
      row: { width: summed_width + gaps + edges, height: tallest + edges },
      padding,
      legend:
        legend === null || legend.childElementCount === 0
          ? 0
          : this.frame.clientWidth - legend.offsetLeft,
    };
  }
}
