import {
  blitScroll,
  paintFrame,
  paintFreezeDivider,
  paneDamage,
  type PaneFrame,
  sidewaysBlitSafe,
} from "./canvas-paint.js";
import { errorMessage } from "./error-text.js";
import { SheetwriteError } from "./errors.js";
import type {
  CellRenderer,
  PanePaint,
  Renderer,
  RenderLayout,
  Theme,
  Viewport,
} from "./types/render.js";
import type { VisibleWindowView } from "./types/store.js";

/**
 * Canvas 2D backend (main thread). Owns Layer 1 (the cell canvas) and paints the
 * visible window in one pass via the shared `paintFrame`. Never reads the store.
 */
export class CanvasRenderer implements Renderer {
  private canvas: HTMLCanvasElement | null = null;
  private ctx: CanvasRenderingContext2D | null = null;
  private theme: Theme | null = null;
  private layout: RenderLayout | null = null;
  private viewport: Viewport = { scrollTop: 0, scrollLeft: 0, width: 0, height: 0 };
  private dpr = 1;
  private renderers: ReadonlyMap<string, CellRenderer> = new Map();
  private css_width = -1;
  private css_height = -1;
  private last_viewport: Viewport | null = null;
  private last_dpr = 1;
  private last_sideways_safe = false;
  /** What each pane painted last, by slot; see `paintPanes`. */
  private readonly last_panes: PaneFrame[] = [];

  mount(host: HTMLElement, theme: Theme): void {
    this.theme = theme;
    const canvas = document.createElement("canvas");
    canvas.className = "sheetwrite-canvas";
    canvas.style.position = "absolute";
    canvas.style.top = "0";
    canvas.style.left = "0";
    canvas.style.pointerEvents = "none";
    host.appendChild(canvas);
    const ctx = canvas.getContext("2d", { alpha: false });
    if (!ctx) {
      throw new SheetwriteError(
        "unavailable",
        "create-grid",
        errorMessage("canvas-context-unavailable", "Sheetwrite: 2D canvas context is unavailable"),
      );
    }
    this.canvas = canvas;
    this.ctx = ctx;
  }

  setLayout(layout: RenderLayout): void {
    this.layout = layout;
    this.last_viewport = null;
    this.last_panes.length = 0;
  }

  setTheme(theme: Theme): void {
    this.theme = theme;
    this.last_viewport = null;
    this.last_panes.length = 0;
  }

  setRenderers(renderers: ReadonlyMap<string, CellRenderer>): void {
    this.renderers = renderers;
    this.last_viewport = null;
    this.last_panes.length = 0;
  }

  setViewport(viewport: Viewport): void {
    this.viewport = viewport;
    const canvas = this.canvas;
    if (!canvas) return;
    this.dpr = globalThis.devicePixelRatio ?? 1;
    const w = Math.max(1, Math.round(viewport.width * this.dpr));
    const h = Math.max(1, Math.round(viewport.height * this.dpr));
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    if (this.css_width !== viewport.width || this.css_height !== viewport.height) {
      canvas.style.width = `${viewport.width}px`;
      canvas.style.height = `${viewport.height}px`;
      this.css_width = viewport.width;
      this.css_height = viewport.height;
    }
  }

  paint(view: VisibleWindowView): void {
    if (!this.ctx || !this.canvas || !this.layout || !this.theme) return;
    const round = Math.round;
    this.viewport.scrollTop = round(this.viewport.scrollTop * this.dpr) / this.dpr;
    this.viewport.scrollLeft = round(this.viewport.scrollLeft * this.dpr) / this.dpr;
    const sideways_safe = sidewaysBlitSafe(view, this.layout);
    const damage = blitScroll(
      this.ctx,
      this.canvas,
      this.theme,
      this.last_viewport,
      this.viewport,
      this.dpr,
      this.last_dpr,
      this.last_sideways_safe && sideways_safe,
    );
    paintFrame(
      this.ctx,
      view,
      this.layout,
      this.theme,
      this.viewport,
      this.dpr,
      this.renderers,
      damage,
    );
    this.last_viewport = { ...this.viewport };
    this.last_panes.length = 0;
    this.last_dpr = this.dpr;
    this.last_sideways_safe = sideways_safe;
  }

  /**
   * Paint one frame as clipped panes. A pane keeps its pixels when it shows
   * what it painted last, and a split's pane that scrolled moves them and
   * paints the strip it exposed, as a frame without panes does; frozen
   * panes' lines overlap the panes' edges, so their panes repaint whole.
   */
  paintPanes(panes: readonly PanePaint[], divider: { x: number | null; y: number | null }): void {
    const { ctx, canvas, layout, theme } = this;
    if (!ctx || !canvas || !layout || !theme) return;

    // The whole-frame blit cache does not hold once panes paint.
    this.last_viewport = null;
    const can_move = divider.x === null && divider.y === null;
    for (let slot = 0; slot < panes.length; slot++) {
      const pane = panes[slot]!;
      const viewport: Viewport = {
        scrollTop: Math.round(pane.scrollTop * this.dpr) / this.dpr,
        scrollLeft: Math.round(pane.scrollLeft * this.dpr) / this.dpr,
        width: this.viewport.width,
        height: this.viewport.height,
        contentRevision: this.viewport.contentRevision,
        rowTops: pane.rowTops,
        rowHeights: pane.rowHeights,
        rowNumbers: pane.rowNumbers,
        filteredRows: pane.filteredRows,
        filterHeaders: pane.filterHeaders,
      };
      const frame: PaneFrame = {
        viewport,
        clip: pane.clip,
        dpr: this.dpr,
        sidewaysSafe: sidewaysBlitSafe(pane.view, layout),
      };
      const damage = paneDamage(ctx, canvas, theme, this.last_panes[slot], frame, can_move);
      this.last_panes[slot] = frame;
      if (damage === null) continue;
      paintFrame(
        ctx,
        pane.view,
        layout,
        theme,
        viewport,
        this.dpr,
        this.renderers,
        damage,
        pane.clip,
      );
    }
    this.last_panes.length = panes.length;

    paintFreezeDivider(ctx, theme, this.viewport, this.dpr, divider);
  }

  destroy(): void {
    this.canvas?.remove();
    this.canvas = null;
    this.ctx = null;
  }
}
