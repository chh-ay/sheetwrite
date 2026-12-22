// The paint worker. It receives the transferred canvas and the frames from the
// main thread and paints them with the shared `paintFrame`, so a busy main
// thread cannot stall scrolling. Custom (function) cell renderers do not cross
// the worker boundary, so the renderer registry here (`NO_RENDERERS`) is
// always empty.
import {
  blitScroll,
  installExcelTextLayout,
  paintFrame,
  paintFreezeDivider,
  paneDamage,
  type PaneFrame,
  sidewaysBlitSafe,
} from "./canvas-paint.js";
import { conditionalDraw } from "./conditional-draw-slot.js";
import { conditionalDrawing } from "./conditional-draw.js";
import { EXCEL_TEXT_LAYOUT } from "./excel-text-layout.js";
import { KIND_ERROR, KIND_NUMBER, KIND_STRING, NO_STRING } from "./store/wire-tags.js";
import type { CellScalar } from "./types/cell.js";
import type {
  CellRenderer,
  FilterHeaderSpan,
  RowChecks,
  RenderLayout,
  Theme,
  Viewport,
} from "./types/render.js";
import type { PaintedWindow, VisibleWindowView, WindowNumbers } from "./types/store.js";

// The worker draws data bars and icons with its own copy: a worker built as
// one file cannot load a chunk.
conditionalDraw.current = conditionalDrawing;

/** Packed window payload (data fields shared by single-frame and pane paints). */
interface PackedPaintData {
  sheet: string;
  rows: { start: number; end: number };
  cols: readonly number[];
  styles: VisibleWindowView["styles"];
  styleIds: Uint32Array;
  valueKinds: Uint8Array;
  numberValues: Float64Array;
  stringPoolEpoch: number;
  stringPoolIds: Uint32Array;
  stringLocalIds: Int32Array;
  stringPoolUpdateIds?: Uint32Array;
  stringPoolUpdateValues?: readonly string[];
  localStrings?: readonly string[];
  numbers: WindowNumbers;
}

interface PackedPaintMessage extends PackedPaintData {
  type: "paintPacked";
}

interface WorkerPane {
  packed?: PackedPaintData;
  view?: PaintedWindow;
  clip: { x: number; y: number; w: number; h: number };
  scrollTop: number;
  scrollLeft: number;
  rowTops?: Float64Array;
  rowHeights?: Float64Array;
  rowNumbers?: Uint32Array;
  filteredRows?: { start: number; end: number };
  filterHeaders?: readonly FilterHeaderSpan[];
  rowChecks?: RowChecks;
}

interface PanesMessage {
  type: "paintPanes";
  panes: WorkerPane[];
  divider: { x: number | null; y: number | null };
}

interface SharedPackedMessage {
  type: "paintPackedShared";
  sheet: string;
  rows: { start: number; end: number };
  cols: readonly number[];
  styles: VisibleWindowView["styles"];
  stringPoolEpoch: number;
  stringPoolUpdateValues?: readonly string[];
  localStrings?: readonly string[];
  numbers: WindowNumbers;
  shared: {
    buffer: SharedArrayBuffer;
    generation: number;
    offsets: {
      valueKinds: number;
      numberValues: number;
      stringPoolIds: number;
      stringLocalIds: number;
      styleIds: number;
      stringPoolUpdateIds: number;
    };
    lengths: {
      valueKinds: number;
      numberValues: number;
      stringPoolIds: number;
      stringLocalIds: number;
      styleIds: number;
      stringPoolUpdateIds: number;
    };
  };
}

type WorkerMessage =
  | { type: "init"; canvas: OffscreenCanvas; theme: Theme }
  | { type: "layout"; layout: RenderLayout }
  | { type: "theme"; theme: Theme }
  | { type: "viewport"; viewport: Viewport; dpr: number }
  | { type: "paint"; view: PaintedWindow }
  | PackedPaintMessage
  | SharedPackedMessage
  | PanesMessage
  | { type: "trim" }
  | { type: "destroy" };

const NO_RENDERERS: ReadonlyMap<string, CellRenderer> = new Map();

/**
 * Hard cap on the worker's pool-id→string cache. The window reader on the
 * main thread has its own cap. Without a cap, a full-sheet sweep would grow
 * the cache to one entry per distinct string; at the cap it is cleared and
 * refilled from the frame's `stringPoolUpdate*` payload.
 */
const STRING_CACHE_CAP = 65_536;

interface WorkerRuntimeState {
  stringCache: Map<number, string>;
  stringPoolEpoch: number | undefined;
  valuesScratch: CellScalar[];
  canvas: OffscreenCanvas | null;
  ctx: OffscreenCanvasRenderingContext2D | null;
  layout: RenderLayout | null;
  theme: Theme | null;
  viewport: Viewport;
  dpr: number;
  lastViewport: Viewport | null;
  lastDpr: number;
  lastSidewaysSafe: boolean;
  /** What each pane painted last, by slot; see `paint_panes_frame`. */
  lastPanes: PaneFrame[];
}

function unpack_packed_view(msg: PackedPaintData, state: WorkerRuntimeState): PaintedWindow {
  const update_ids = msg.stringPoolUpdateIds;
  const update_values = msg.stringPoolUpdateValues;

  if (state.stringPoolEpoch !== msg.stringPoolEpoch) {
    state.stringCache.clear();
    state.stringPoolEpoch = msg.stringPoolEpoch;
  }
  if (state.stringCache.size >= STRING_CACHE_CAP) state.stringCache.clear();
  if (update_ids && update_values) {
    for (let i = 0; i < update_ids.length; i++) {
      state.stringCache.set(update_ids[i] ?? NO_STRING, update_values[i] ?? "");
    }
  }

  if (state.valuesScratch.length !== msg.valueKinds.length) {
    state.valuesScratch = new Array(msg.valueKinds.length);
  }
  const local_strings = msg.localStrings ?? [];
  for (let i = 0; i < msg.valueKinds.length; i++) {
    if (msg.valueKinds[i] === KIND_NUMBER) {
      state.valuesScratch[i] = msg.numberValues[i] ?? null;
    } else if (msg.valueKinds[i] === KIND_STRING) {
      const pool_id = msg.stringPoolIds[i] ?? NO_STRING;
      if (pool_id !== NO_STRING) {
        state.valuesScratch[i] = state.stringCache.get(pool_id) ?? null;
      } else {
        const local_id = msg.stringLocalIds[i] ?? -1;
        state.valuesScratch[i] = local_id >= 0 ? (local_strings[local_id] ?? null) : null;
      }
    } else if (msg.valueKinds[i] === KIND_ERROR) {
      // A typed error constant: its sentinel, as a formula's error.
      state.valuesScratch[i] = local_strings[msg.stringLocalIds[i] ?? -1] ?? null;
    } else {
      state.valuesScratch[i] = null;
    }
  }

  return {
    sheet: msg.sheet,
    stringPoolEpoch: msg.stringPoolEpoch,
    rows: msg.rows,
    cols: msg.cols,
    values: state.valuesScratch,
    styleIds: msg.styleIds,
    // The paint tells a typed `#GETTING_DATA` from a value still loading by its kind.
    valueKinds: msg.valueKinds,
    styles: msg.styles,
    numbers: msg.numbers,
  };
}

function unpack_shared_packed_view(
  msg: SharedPackedMessage,
  state: WorkerRuntimeState,
): PaintedWindow {
  const { buffer, offsets, lengths } = msg.shared;
  const packed: PackedPaintMessage = {
    type: "paintPacked",
    sheet: msg.sheet,
    stringPoolEpoch: msg.stringPoolEpoch,
    rows: msg.rows,
    cols: msg.cols,
    styles: msg.styles,
    styleIds: new Uint32Array(buffer, offsets.styleIds, lengths.styleIds),
    valueKinds: new Uint8Array(buffer, offsets.valueKinds, lengths.valueKinds),
    numberValues: new Float64Array(buffer, offsets.numberValues, lengths.numberValues),
    stringPoolIds: new Uint32Array(buffer, offsets.stringPoolIds, lengths.stringPoolIds),
    stringLocalIds: new Int32Array(buffer, offsets.stringLocalIds, lengths.stringLocalIds),
    stringPoolUpdateIds:
      lengths.stringPoolUpdateIds > 0
        ? new Uint32Array(buffer, offsets.stringPoolUpdateIds, lengths.stringPoolUpdateIds)
        : undefined,
    stringPoolUpdateValues: msg.stringPoolUpdateValues,
    localStrings: msg.localStrings,
    numbers: msg.numbers,
  };
  return unpack_packed_view(packed, state);
}

function release_shared_packed_view(msg: SharedPackedMessage): void {
  Atomics.store(new Int32Array(msg.shared.buffer, 0, 2), 0, 0);
}

function paint_view(state: WorkerRuntimeState, view: PaintedWindow): boolean {
  if (!state.ctx || !state.canvas || !state.layout || !state.theme) return false;
  const round = Math.round;
  state.viewport.scrollTop = round(state.viewport.scrollTop * state.dpr) / state.dpr;
  state.viewport.scrollLeft = round(state.viewport.scrollLeft * state.dpr) / state.dpr;
  const sideways_safe = sidewaysBlitSafe(view, state.layout);
  const damage = blitScroll(
    state.ctx,
    state.canvas,
    state.theme,
    state.lastViewport,
    state.viewport,
    state.dpr,
    state.lastDpr,
    state.lastSidewaysSafe && sideways_safe,
  );
  paintFrame(
    state.ctx,
    view,
    state.layout,
    state.theme,
    state.viewport,
    state.dpr,
    NO_RENDERERS,
    damage,
  );
  state.lastViewport = { ...state.viewport };
  state.lastPanes.length = 0;
  state.lastDpr = state.dpr;
  state.lastSidewaysSafe = sideways_safe;
  return true;
}

/** Paint one frame as clipped panes; see `CanvasRenderer.paintPanes`. */
function paint_panes_frame(state: WorkerRuntimeState, msg: PanesMessage): boolean {
  const { ctx, canvas, layout, theme } = state;
  if (!ctx || !canvas || !layout || !theme) return false;
  state.lastViewport = null;

  const can_move = msg.divider.x === null && msg.divider.y === null;
  for (let slot = 0; slot < msg.panes.length; slot++) {
    const pane = msg.panes[slot]!;
    // A packed pane carries string pool updates, so it unpacks even when it keeps its pixels.
    const view = pane.packed ? unpack_packed_view(pane.packed, state) : pane.view;
    if (!view) continue;
    const pane_viewport: Viewport = {
      scrollTop: Math.round(pane.scrollTop * state.dpr) / state.dpr,
      scrollLeft: Math.round(pane.scrollLeft * state.dpr) / state.dpr,
      width: state.viewport.width,
      height: state.viewport.height,
      contentRevision: state.viewport.contentRevision,
      rowTops: pane.rowTops,
      rowHeights: pane.rowHeights,
      rowNumbers: pane.rowNumbers,
      filteredRows: pane.filteredRows,
      filterHeaders: pane.filterHeaders,
      rowChecks: pane.rowChecks,
    };
    const frame: PaneFrame = {
      viewport: pane_viewport,
      clip: pane.clip,
      dpr: state.dpr,
      sidewaysSafe: sidewaysBlitSafe(view, layout),
    };
    const damage = paneDamage(ctx, canvas, theme, state.lastPanes[slot], frame, can_move);
    state.lastPanes[slot] = frame;
    if (damage === null) continue;
    paintFrame(ctx, view, layout, theme, pane_viewport, state.dpr, NO_RENDERERS, damage, pane.clip);
  }
  state.lastPanes.length = msg.panes.length;

  paintFreezeDivider(ctx, theme, state.viewport, state.dpr, msg.divider);
  return true;
}

/** Lifecycle and frame acknowledgements posted back to the sender. */
export type WorkerAcknowledgement =
  | { type: "ready" }
  | { type: "fatal"; reason: string }
  | { type: "painted" };

/**
 * Build the worker-side protocol handler. Keeping the mutable render state
 * inside the returned closure lets tests exercise the real message contract
 * without booting a browser Worker.
 *
 * @param postAcknowledgement - Sends a status message back to the main thread.
 * @returns The function to call with each message the worker receives.
 */
export function createWorkerMessageHandler(
  postAcknowledgement: (message: WorkerAcknowledgement) => void,
): (message: unknown) => void {
  // The worker chunk loads once per grid, so it carries the text layout
  // painter instead of loading it later and repainting.
  installExcelTextLayout(EXCEL_TEXT_LAYOUT);
  const state: WorkerRuntimeState = {
    stringCache: new Map(),
    stringPoolEpoch: undefined,
    valuesScratch: [],
    canvas: null,
    ctx: null,
    layout: null,
    theme: null,
    viewport: { scrollTop: 0, scrollLeft: 0, width: 0, height: 0 },
    dpr: 1,
    lastViewport: null,
    lastDpr: 1,
    lastSidewaysSafe: false,
    lastPanes: [],
  };

  const acknowledge_frame = (painted: boolean): void => {
    if (painted) postAcknowledgement({ type: "painted" });
  };

  let fatal = false;
  const report_fatal = (reason: string): void => {
    if (fatal) return;
    fatal = true;
    postAcknowledgement({ type: "fatal", reason });
  };

  return (input: unknown): void => {
    if (input === null || typeof input !== "object" || !("type" in input)) {
      report_fatal("Sheetwrite: paint worker received a request it cannot read");
      return;
    }

    const msg = input as WorkerMessage;
    switch (msg.type) {
      case "init": {
        state.canvas = msg.canvas;
        state.ctx = state.canvas.getContext("2d", { alpha: false });
        state.theme = msg.theme;
        state.lastViewport = null;
        state.lastPanes.length = 0;
        if (!state.ctx) {
          report_fatal("Sheetwrite: Paint worker could not acquire a 2D context");
          break;
        }

        // A lost canvas invalidates the previous frame assumed by scroll blits;
        // falling back is safer than attempting restoration from stale pixels.
        state.canvas.addEventListener(
          "contextlost",
          () => report_fatal("Sheetwrite: Paint worker lost its 2D context"),
          { once: true },
        );
        postAcknowledgement({ type: "ready" });
        break;
      }

      case "layout":
        state.layout = msg.layout;
        state.lastViewport = null;
        state.lastPanes.length = 0;
        break;

      case "theme":
        state.theme = msg.theme;
        state.lastViewport = null;
        state.lastPanes.length = 0;
        break;

      case "viewport":
        state.viewport = msg.viewport;
        state.dpr = msg.dpr;
        if (state.canvas) {
          const w = Math.max(1, Math.round(state.viewport.width * state.dpr));
          const h = Math.max(1, Math.round(state.viewport.height * state.dpr));
          if (state.canvas.width !== w || state.canvas.height !== h) {
            state.canvas.width = w;
            state.canvas.height = h;
            state.lastViewport = null;
            state.lastPanes.length = 0;
          }
        }

        break;

      case "paint":
        acknowledge_frame(paint_view(state, msg.view));
        break;

      case "paintPacked":
        acknowledge_frame(paint_view(state, unpack_packed_view(msg, state)));
        break;

      case "paintPanes":
        acknowledge_frame(paint_panes_frame(state, msg));
        break;

      case "paintPackedShared": {
        let painted = false;
        try {
          painted = paint_view(state, unpack_shared_packed_view(msg, state));
        } finally {
          release_shared_packed_view(msg);
        }

        acknowledge_frame(painted);
        break;
      }

      case "trim":
        // The host trims its own string cache at the same time, so its next
        // frame sends every string again as a pool update.
        state.stringCache.clear();
        state.valuesScratch = [];
        break;

      case "destroy":
        state.ctx = null;
        state.canvas = null;
        state.lastViewport = null;
        state.lastPanes.length = 0;
        break;

      default:
        // A renderer from another release (a stale `workerUrl` copy) can send
        // requests this worker does not know; painting on would be guesswork.
        report_fatal("Sheetwrite: paint worker received an unknown request");
    }
  };
}

const handle_worker_message = createWorkerMessageHandler((message) => postMessage(message));
addEventListener("message", (event: MessageEvent) => {
  handle_worker_message(event.data);
});
// A request that cannot be deserialized takes the unreadable-request path.
addEventListener("messageerror", () => {
  handle_worker_message(null);
});
