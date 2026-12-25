/**
 * The canvas: it shows one sheet of formulas at a time, first as cells with
 * numbers and, further down the page, as a whole picture. The engine
 * calculates every point.
 */
import { initSheetwrite } from "@sheetwrite/core";

import {
  cellName,
  COLOR_COUNT,
  COLOR_PARTS,
  type Piece,
  type PieceCell,
  type PieceChange,
  type Point,
} from "./canvas-piece.js";
import { CANVAS_PIECES } from "./canvas-pieces.js";
import {
  buildSheet,
  CANVAS_SHEET,
  type CanvasSheet,
  readValues,
  wait,
  writeCells,
} from "./canvas-sheet.js";
import {
  type CanvasView,
  CHANGE_MS,
  createPicture,
  paintCanvas,
  pictureSize,
  placeSheet,
  readLook,
  smoothStep,
} from "./canvas-view.js";
import {
  cellAt,
  clamp,
  count,
  isStill,
  onThemeChange,
  part,
  showInBar,
  type StartScene,
} from "./page-sheet.js";

const FAMILY_WAIT_MS = 30;
/** What moves by itself may take this part of the time; a slow machine moves it less often, or not at all. */
const SHARE_OF_TIME = 0.4;
const LONGEST_STEP_MS = 60;
const FASTEST_STEP_MS = 45;
/** The picture's clock never jumps further than this between two frames. */
const LONGEST_FRAME_SECONDS = 0.1;
/** All rests this long after the reader last did something, and spares the battery. */
const REST_AFTER_MS = 20_000;
const THEME_CHANGE_MS = 1600;
const RESIZE_WAIT_MS = 250;
/** A new sheet's last frame shows it alone. */
const LAST_CHANGE_FRAME_MS = 50;
const TIMES_KEPT = 20;
const TELL_EACH_MS = 400;
/** A pointer that moved less than this pressed a cell. */
const DRAG_START_PX = 6;
/** How much of the page's scrolling each frame catches up with, and when the rest is too small to see. */
const FOLLOW_SHARE = 0.22;
const FOLLOW_END = 0.0008;
/** From here on the picture counts as whole, and what moves by itself moves. */
const WHOLE_FROM = 0.72;
const MOVES_FROM = 0.3;

interface Press {
  readonly id: number;
  readonly x: number;
  readonly y: number;
  readonly start: Point;
  readonly control: number;
  last: Point;
  farFrom: Point;
  moved: boolean;
}

class CanvasStage {
  private readonly canvas: HTMLCanvasElement;
  private readonly stage: HTMLElement;
  private readonly engine: HTMLElement;
  private readonly number: HTMLInputElement;
  private readonly slider: HTMLInputElement;
  private readonly words: HTMLInputElement;
  private readonly label: HTMLElement;
  private readonly took: HTMLElement;
  private readonly tabs: readonly HTMLElement[];
  private readonly view: CanvasView;
  private readonly is_still = isStill();

  /** The sheet that shows; none while the first one, or one for a new size, is made. */
  private running: CanvasSheet | null = null;
  /** Built sheets by their tab; a new size of the window builds them again. */
  private readonly built = new Map<number, CanvasSheet>();
  /** The pieces by their tab. They keep what the reader set when their sheet is built again. */
  private readonly pieces = new Map<number, Piece>();
  /** The tab that the reader asked for last, and how often one was asked for. */
  private wanted = 0;
  private asked = 0;
  private press: Press | null = null;

  /** How long the last changes took to calculate. */
  private readonly times: number[] = [];
  private told_at = 0;
  private step_cost = 0;
  private next_step = 0;
  /** The picture's own clock, which stands still while the picture rests. */
  private clock = 0;
  private last_frame = 0;
  private last_shown = -1;
  private last_touch = performance.now();
  private waiting = 0;
  private is_near = false;
  private is_dirty = true;

  constructor(private readonly section: HTMLElement) {
    this.canvas = part(section, ".picture > canvas");
    this.stage = part(section, ".stage");
    this.engine = part(section, ".engine");
    this.number = part(section, "[data-number]");
    this.slider = part(section, "[data-slide]");
    this.words = part(section, "[data-words]");
    this.label = part(section, "[data-label]");
    this.took = part(section, "[data-took]");
    this.tabs = [...section.querySelectorAll<HTMLElement>("[role=tab]")];
    const context = this.canvas.getContext("2d", { alpha: false });
    if (context === null) throw new Error("This browser has no canvas");
    this.view = {
      canvas: this.canvas,
      context,
      picture: createPicture(pictureSize(this.canvas.clientWidth, this.canvas.clientHeight)),
      oldPixels: null,
      changedAt: -Infinity,
      colors: new Float32Array(COLOR_COUNT * COLOR_PARTS),
      look: readLook(section, context),
      shown: this.is_still ? 1 : 0,
      picked: null,
    };
  }

  async start(): Promise<void> {
    this.tell_count();
    this.connect_controls();
    this.connect_tabs();
    this.connect_pointer();
    this.connect_page();
    await this.show(0);
    this.view.shown = this.scrolled();
    this.wake();
  }

  /* ── A piece and its sheet ──────────────────────────────────────── */
  private tell_count(): void {
    for (const element of this.section.querySelectorAll("[data-count]")) {
      element.textContent = count(this.view.picture.count);
    }
  }

  /** Reads the picture's values; says whether every cell has a number. */
  private read(sheet: CanvasSheet): boolean {
    const is_calculated = readValues(sheet);
    const { store } = sheet.grid;
    this.view.colors = sheet.piece.colors(
      (row, col) => store.getCell(cellAt(CANVAS_SHEET, row, col)).resolved,
    );
    return is_calculated;
  }

  private change(cells: readonly PieceCell[]): void {
    const { running, times } = this;
    if (running === null || cells.length === 0) return;
    const start = performance.now();
    writeCells(running.grid, cells);
    times.push(performance.now() - start);
    if (times.length > TIMES_KEPT) times.shift();
    for (const [row, col, content] of cells) running.piece.wrote?.(row, col, content);
    this.read(running);
    this.is_dirty = true;
  }

  private async open(index: number): Promise<CanvasSheet> {
    const { picture } = this.view;
    const had = this.built.get(index);
    if (had?.picture.cols === picture.cols && had.picture.rows === picture.rows) {
      const kept = { ...had, picture };
      this.built.set(index, kept);
      return kept;
    }
    had?.grid.destroy();
    this.built.delete(index);
    const piece = this.pieces.get(index) ?? CANVAS_PIECES[index]?.();
    if (piece === undefined) throw new Error(`The canvas has no sheet ${index}`);
    this.pieces.set(index, piece);
    const made = await buildSheet({
      piece,
      picture,
      engine: this.engine,
      isShowing: () => this.running !== null,
    });
    this.built.set(index, made);
    return made;
  }

  private async show(index: number): Promise<void> {
    const { section, view, tabs } = this;
    const turn = ++this.asked;
    this.wanted = index;
    tabs.forEach((tab, at) => {
      tab.setAttribute("aria-selected", String(at === index));
      tab.tabIndex = at === index ? 0 : -1;
    });
    section.toggleAttribute("data-opening", true);
    const next = await this.open(index);
    if (turn !== this.asked) return;
    if (this.running !== null && !this.is_still) {
      view.oldPixels = new Uint8ClampedArray(view.picture.pixels.data);
    }
    this.running = next;
    // Some functions load with their first use; the picture is right when they are there. Later a
    // cell may hold a text that the reader wrote, and there is nothing to wait for.
    while (!this.read(next) && !next.isCalculated) {
      await wait(FAMILY_WAIT_MS);
      if (turn !== this.asked) return;
    }
    next.isCalculated = true;
    section.toggleAttribute("data-opening", false);
    this.times.length = 0;
    this.step_cost = 0;
    view.picked = null;
    view.changedAt = performance.now();
    this.canvas.style.cursor = next.piece.cursor;
    this.show_control(next.piece);
    this.describe();
    this.wake();
  }

  private show_control({ kind, control }: Piece): void {
    const { number, slider, words } = this;
    this.label.textContent = control.label;
    this.section.toggleAttribute("data-text", kind === "text");
    if ("longest" in control) {
      words.maxLength = control.longest;
      words.value = control.value;
      return;
    }
    for (const field of [number, slider]) {
      field.min = String(control.min);
      field.max = String(control.max);
      field.step = String(control.step);
      field.value = String(control.value);
    }
    slider.setAttribute("aria-label", control.label);
  }

  private describe = (): void => {
    if (this.running === null) return;
    this.canvas.setAttribute(
      "aria-label",
      `${this.running.piece.about()} Each of its points is a cell with a formula.`,
    );
  };

  private set_number(value: number, is_by_reader = true): void {
    const piece = this.running?.piece;
    if (piece?.kind !== "number" || !Number.isFinite(value)) return;
    const { control } = piece;
    control.value = clamp(value, control.min, control.max);
    // The field that the reader types in keeps what was typed.
    if (document.activeElement !== this.number || !is_by_reader) {
      this.number.value = control.value.toFixed(control.step < 1 ? 1 : 0);
    }
    this.slider.value = String(control.value);
    this.change(piece.set(control.value, is_by_reader));
    this.wake();
  }

  private connect_controls(): void {
    const { number, slider, words } = this;
    number.addEventListener("input", () => {
      if (number.value !== "") this.set_number(Number(number.value));
    });
    number.addEventListener("blur", () => {
      const piece = this.running?.piece;
      if (piece?.kind === "number") this.set_number(piece.control.value, false);
    });
    slider.addEventListener("input", () => this.set_number(Number(slider.value)));
    words.addEventListener("input", () => {
      const piece = this.running?.piece;
      if (piece?.kind !== "text") return;
      piece.control.value = words.value;
      this.change(piece.set(words.value));
      this.wake();
    });
    for (const field of [number, slider, words]) field.addEventListener("change", this.describe);
  }

  private connect_tabs(): void {
    const { tabs } = this;
    tabs.forEach((tab, index) => {
      tab.addEventListener("click", () => void this.show(index));
      tab.addEventListener("keydown", ({ key }) => {
        if (key !== "ArrowRight" && key !== "ArrowLeft") return;
        const to = (index + (key === "ArrowRight" ? 1 : -1) + tabs.length) % tabs.length;
        tabs[to]?.focus();
        void this.show(to);
      });
    });
  }

  /* ── The pointer: move the picture, or pick a cell ──────────────── */
  private cell_under(event: PointerEvent, piece: Piece): Point {
    const { cols, rows } = this.view.picture;
    const { cell, left, top } = placeSheet(this.view, piece);
    const bounds = this.canvas.getBoundingClientRect();
    return {
      col: clamp(Math.floor((event.clientX - bounds.left - left) / cell.width), 0, cols - 1),
      row: clamp(Math.floor((event.clientY - bounds.top - top) / cell.height), 0, rows - 1),
    };
  }

  private act(change: PieceChange): void {
    if ("control" in change) this.set_number(change.control);
    else this.change(change.cells);
    this.wake();
  }

  private connect_pointer(): void {
    const { canvas } = this;
    canvas.addEventListener("pointerdown", (event) => {
      if (event.button !== 0 || this.running === null) return;
      const { piece } = this.running;
      const at = this.cell_under(event, piece);
      this.press = {
        id: event.pointerId,
        x: event.clientX,
        y: event.clientY,
        start: at,
        control: piece.kind === "number" ? piece.control.value : 0,
        last: at,
        farFrom: at,
        moved: false,
      };
    });
    canvas.addEventListener("pointermove", (event) => this.drag(event));
    canvas.addEventListener("pointerup", (event) => this.release(event));
    canvas.addEventListener("pointercancel", (event) => this.release(event));
  }

  private drag(event: PointerEvent): void {
    const { press, running } = this;
    if (press === null || running === null || event.pointerId !== press.id) return;
    const { piece } = running;
    if (!press.moved) {
      if (Math.hypot(event.clientX - press.x, event.clientY - press.y) < DRAG_START_PX) return;
      press.moved = true;
      this.canvas.setPointerCapture(event.pointerId);
      this.act({ cells: piece.press?.(press.start) ?? [] });
    }
    const at = this.cell_under(event, piece);
    const from_far = Math.hypot(at.col - press.farFrom.col, at.row - press.farFrom.row);
    const is_far = from_far > this.view.picture.cols / 12;
    if (is_far) press.farFrom = at;
    this.act(
      piece.drag({
        ...at,
        moved: at.col - press.start.col,
        step: at.col - press.last.col,
        control: press.control,
        far: is_far,
      }),
    );
    press.last = at;
  }

  private release(event: PointerEvent): void {
    const { press, running } = this;
    if (press === null || event.pointerId !== press.id) return;
    this.press = null;
    if (running === null) return;
    if (press.moved || event.type !== "pointerup") {
      this.describe();
      return;
    }
    const { row, col } = press.start;
    const { store } = running.grid;
    const address = cellAt(CANVAS_SHEET, row, col);
    this.view.picked = press.start;
    showInBar({
      name: cellName(row, col),
      input: () => String(store.getFormula(address) ?? store.getCell(address).resolved ?? ""),
      write: (content) => {
        this.change([[row, col, content]]);
        this.wake();
      },
    });
    this.act({ cells: running.piece.press?.(press.start) ?? [] });
  }

  /* ── Frames, only while the picture is on the screen ────────────── */
  private moves(): boolean {
    return (
      !this.is_still &&
      this.view.shown > MOVES_FROM &&
      this.step_cost < LONGEST_STEP_MS &&
      performance.now() - this.last_touch < REST_AFTER_MS
    );
  }

  /** How far the page has scrolled through the section, from 0 to 1. */
  private scrolled(): number {
    if (this.is_still) return 1;
    const distance = this.section.offsetHeight - this.stage.offsetHeight;
    const passed =
      this.stage.getBoundingClientRect().top - this.section.getBoundingClientRect().top;
    return clamp(passed / distance, 0, 1);
  }

  private paint_frame = (): void => {
    this.waiting = 0;
    const { running, view } = this;
    if (running === null) return;
    const goal = this.scrolled();
    const now = performance.now();
    const rest = goal - view.shown;
    view.shown = Math.abs(rest) < FOLLOW_END ? goal : view.shown + rest * FOLLOW_SHARE;
    this.section.toggleAttribute("data-whole", view.shown > WHOLE_FROM);
    this.move_by_itself(running.piece, now);
    let is_changing = false;
    if (
      this.is_dirty ||
      view.shown !== this.last_shown ||
      now - view.changedAt < CHANGE_MS + LAST_CHANGE_FRAME_MS
    ) {
      is_changing = paintCanvas(view, running.piece, now);
    }
    this.last_shown = view.shown;
    this.is_dirty = false;
    this.tell_time(now);
    if (this.is_near && (view.shown !== goal || this.moves() || is_changing)) this.request();
  };

  private move_by_itself(piece: Piece, now: number): void {
    const passed = Math.min(LONGEST_FRAME_SECONDS, (now - this.last_frame) / 1000);
    this.last_frame = now;
    if (!this.moves()) return;
    this.clock += passed;
    const is_held = this.press?.moved === true && piece.press === undefined;
    if (is_held || document.activeElement === this.number || now < this.next_step) return;
    const change = piece.tick(this.clock, this.view.picture.values);
    if ("cells" in change) this.change(change.cells);
    else if (piece.kind === "number") {
      // Not set_number: that counts as something the reader did, and the picture would never rest.
      piece.control.value = change.control;
      this.number.value = change.control.toFixed(0);
      this.slider.value = String(change.control);
      this.change(piece.set(change.control, false));
    }
    const cost = performance.now() - now;
    this.step_cost = this.step_cost === 0 ? cost : this.step_cost * 0.9 + cost * 0.1;
    this.next_step = now + Math.max(FASTEST_STEP_MS, this.step_cost / SHARE_OF_TIME);
  }

  private tell_time(now: number): void {
    const { times } = this;
    if (times.length === 0 || now - this.told_at <= TELL_EACH_MS) return;
    this.told_at = now;
    const mean = times.reduce((total, time) => total + time, 0) / times.length;
    this.took.textContent = mean < 1 ? "under 1 ms" : `${mean.toFixed(1)} ms`;
  }

  private request(): void {
    this.waiting ||= requestAnimationFrame(this.paint_frame);
  }

  /** The reader did something: paint, and let all move again. */
  private wake(): void {
    this.last_touch = performance.now();
    this.is_dirty = true;
    this.request();
  }

  /** The picture follows the page's light, where it has one and the reader hasn't set it. */
  private follow_theme(): void {
    const piece = this.running?.piece;
    if (piece?.kind !== "number") return;
    const to = piece.themeValue?.() ?? null;
    const from = piece.control.value;
    if (to === null || from === to) return;
    if (this.is_still || !this.is_near) {
      this.set_number(to, false);
      return;
    }
    const begin = performance.now();
    const move = (time: number): void => {
      if (this.running?.piece !== piece || piece.themeValue?.() !== to) return;
      const passed = clamp((time - begin) / THEME_CHANGE_MS, 0, 1);
      this.set_number(from + (to - from) * smoothStep(passed), false);
      if (passed < 1) requestAnimationFrame(move);
    };
    requestAnimationFrame(move);
  }

  /** Gives the sheet as many cells as fit into the canvas now. */
  private resize(): void {
    const { clientWidth: width, clientHeight: height } = this.canvas;
    // A canvas that could not start is hidden.
    if (width === 0 || height === 0) return;
    const { view } = this;
    const size = pictureSize(width, height);
    if (size.cols === view.picture.cols && size.rows === view.picture.rows) return;
    view.picture = createPicture(size);
    view.oldPixels = null;
    this.tell_count();
    this.running = null;
    void this.show(this.wanted);
  }

  private connect_page(): void {
    const { section, view } = this;
    new IntersectionObserver((entries) => {
      this.is_near = entries.at(-1)?.isIntersecting ?? false;
      if (this.is_near) this.wake();
    }).observe(section);
    addEventListener(
      "scroll",
      () => {
        if (this.is_near) this.wake();
      },
      { passive: true },
    );
    section.addEventListener(
      "pointermove",
      () => {
        this.last_touch = performance.now();
      },
      { passive: true },
    );
    section.addEventListener("pointerdown", () => this.wake(), { passive: true });
    let resizing = 0;
    new ResizeObserver(() => {
      this.wake();
      // Painted at once at the new size; the sheet gets as many cells as fit when the size has settled.
      clearTimeout(resizing);
      resizing = window.setTimeout(() => this.resize(), RESIZE_WAIT_MS);
    }).observe(this.canvas);
    onThemeChange(() => {
      view.look = readLook(section, view.context);
      this.follow_theme();
      this.wake();
    });
  }
}

export const startCanvas: StartScene = async (section) => {
  try {
    await initSheetwrite();
    await new CanvasStage(section).start();
  } catch (error) {
    // The section's still image shows instead.
    section.removeAttribute("data-live");
    throw error;
  }
};
