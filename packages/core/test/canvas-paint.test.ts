import { beforeAll, expect, it } from "bun:test";

import {
  blitScroll,
  cellAlign,
  filterButtonHitRect,
  filterButtonRect,
  filterTextRight,
  fontFor,
  getMergeIndexResourceStatsForTest,
  installExcelTextLayout,
  layoutTextLines,
  paintFrame,
  resetExcelTextLayoutForTest,
  resetMergeIndexResourceStatsForTest,
  onExcelTextLayoutInstalled,
  pivotExpandButtonHitRect,
  pivotExpandButtonRect,
  pivotExpandStroke,
  sidewaysBlitSafe,
  themeFontSize,
} from "../src/canvas-paint.js";
import { contrastRatio, parseRgbColor, relativeLuminance } from "../src/color-contrast.js";
import { EXCEL_TEXT_LAYOUT } from "../src/excel-text-layout.js";
import { DEFAULT_THEME, initSheetwrite } from "../src/grid.js";
import { listButtonRect } from "../src/overlay-painter.js";
import type { PaintDamage } from "../src/scroll-strip.js";
import { SheetwriteStore } from "../src/store.js";
import { KIND_ERROR, KIND_STRING } from "../src/store/wire-tags.js";
import type {
  CellScalar,
  CellStyle,
  RenderLayout,
  Theme,
  Viewport,
  VisibleWindowView,
} from "../src/types.js";
import { withNumberTexts } from "../src/window-numbers.js";

// happy-dom has no 2D canvas context, so paint against a recording stub and
// read back the rectangles, text and stroked lines `paintFrame` emitted.
type Rect = { x: number; y: number; w: number; h: number };
type LineSegment = { x0: number; y0: number; x1: number; y1: number };

interface RecordingCtx {
  fillStyle: string;
  strokeStyle: string;
  font: string;
  fillRects: (Rect & { fillStyle: string })[];
  /** Each text with its font and the clip rectangles in effect when it was drawn (all apply at once). */
  fillTexts: {
    text: string;
    x: number;
    y: number;
    fillStyle: string;
    font: string;
    clips: Rect[];
  }[];
  clipRects: Rect[];
  strokes: { style: string; segments: LineSegment[] }[];
  /** Each `rotate` angle, in radians. */
  rotations: number[];
  [op: string]: unknown;
}

function make_recording_ctx(): RecordingCtx {
  const ctx: RecordingCtx = {
    fillStyle: "",
    strokeStyle: "",
    font: "",
    fillRects: [],
    fillTexts: [],
    clipRects: [],
    strokes: [],
    rotations: [],
  };
  // Capture the live `fillStyle` at call time, since it mutates between draws.
  ctx.fillRect = (x: number, y: number, w: number, h: number) =>
    ctx.fillRects.push({ x, y, w, h, fillStyle: ctx.fillStyle });
  // Track the clip stack and the font across save/restore so each draw knows its own.
  let active_clips: Rect[] = [];
  const saved: { clips: Rect[]; font: string }[] = [];
  ctx.fillText = (text: string, x: number, y: number) =>
    ctx.fillTexts.push({
      text,
      x,
      y,
      fillStyle: ctx.fillStyle,
      font: ctx.font,
      clips: [...active_clips],
    });
  ctx.rotate = (angle: number) => ctx.rotations.push(angle);
  let segments: LineSegment[] = [];
  let at: { x: number; y: number } | undefined;
  ctx.moveTo = (x: number, y: number) => (at = { x, y });
  ctx.lineTo = (x: number, y: number) => {
    if (!at) return;
    segments.push({ x0: at.x, y0: at.y, x1: x, y1: y });
    at = { x, y };
  };
  ctx.beginPath = () => (segments = []);
  ctx.stroke = () => ctx.strokes.push({ style: ctx.strokeStyle, segments: [...segments] });
  // A deterministic run width, 7 px per code unit.
  ctx.measureText = (text: string) => ({ width: text.length * 7 });
  let pending_rect: Rect | undefined;
  ctx.rect = (x: number, y: number, w: number, h: number) => (pending_rect = { x, y, w, h });
  ctx.clip = () => {
    if (!pending_rect) return;
    ctx.clipRects.push(pending_rect);
    active_clips = [...active_clips, pending_rect];
  };
  ctx.save = () => saved.push({ clips: active_clips, font: ctx.font });
  ctx.restore = () => {
    const state = saved.pop();
    active_clips = state?.clips ?? [];
    if (state) ctx.font = state.font;
  };
  for (const op of ["setTransform", "setLineDash", "roundRect", "fill", "closePath", "translate"]) {
    ctx[op] = () => {};
  }
  return ctx;
}

const NO_RENDERERS = new Map<string, never>();

beforeAll(async () => {
  await initSheetwrite();
});

it("paints virtual columns without borrowing the first real cell's fill or borders", () => {
  const column_width = 100;
  const stored_column_count = 5;
  const painted_column_count = 7;
  const fill = "#ffc000";
  const border = "#123456";
  const columns = text_columns(Array<number>(painted_column_count).fill(column_width));
  const store = new SheetwriteStore({
    activeSheet: "s1",
    sheets: [
      { id: "s1", name: "Sheet", rowCount: 3, columns: columns.slice(0, stored_column_count) },
    ],
  });
  store.applyTransaction({
    patches: [
      {
        op: "setRangeStyle",
        range: { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 0, col: 0 } },
        style: { backgroundColor: fill, border: { all: { color: border, width: 1 } } },
      },
    ],
  });
  const view = store.getVisibleWindow("s1", { start: 0, end: 3 }, [...columns.keys()]);
  const width = painted_column_count * column_width;
  const ctx = render(view, make_layout(columns), { ...UNIFORM_VIEWPORT, width });
  expect(ctx.fillRects.filter((rect) => rect.fillStyle === fill)).toEqual([
    { x: 0, y: HEADER_HEIGHT, w: column_width, h: ROW_HEIGHT, fillStyle: fill },
  ]);
  const border_lines = ctx.strokes
    .filter((stroke) => stroke.style === border)
    .flatMap((stroke) => stroke.segments);
  expect(border_lines).toHaveLength(4);
  expect(border_lines.every((line) => line.x0 <= column_width && line.x1 <= column_width)).toBe(
    true,
  );
});

// Excel draws a border without a colour in its automatic colour: black on a light
// sheet, light on a dark one. An explicit colour stays as set.
it("strokes a border without a colour in the theme's automatic border colour", () => {
  const columns = text_columns([100, 100]);
  const store = new SheetwriteStore({
    activeSheet: "s1",
    sheets: [{ id: "s1", name: "Sheet", rowCount: 2, columns: [...columns] }],
  });
  const cell = (col: number) => ({ start: { row: 0, col }, end: { row: 0, col } });
  store.applyTransaction({
    patches: [
      {
        op: "setRangeStyle",
        range: { sheet: "s1", ...cell(0) },
        style: { border: { bottom: {} } },
      },
      {
        op: "setRangeStyle",
        range: { sheet: "s1", ...cell(1) },
        style: { border: { bottom: { color: "#ff0000" } } },
      },
    ],
  });
  const view = store.getVisibleWindow("s1", { start: 0, end: 2 }, [0, 1]);
  const dark = make_theme({ bg: "#0b0b0c", fg: "#e7e7e7", automaticBorder: "#e7e7e7" });
  const styles = render(view, make_layout(columns), UNIFORM_VIEWPORT, dark).strokes.map(
    (stroke) => stroke.style,
  );
  expect(styles).toContain("#e7e7e7");
  expect(styles).toContain("#ff0000");
  expect(styles).not.toContain("#000000");
});

const ROW_HEIGHT = 24;
const HEADER_HEIGHT = 20;

function make_theme(overrides: Partial<Theme> = {}): Theme {
  const sizes = { rowHeight: ROW_HEIGHT, headerHeight: HEADER_HEIGHT, rowHeaderWidth: 0 };
  return { ...DEFAULT_THEME, ...sizes, ...overrides };
}

function make_layout(
  columns: RenderLayout["columns"],
  merges?: RenderLayout["merges"],
): RenderLayout {
  return { columns, rowHeight: ROW_HEIGHT, headerHeight: HEADER_HEIGHT, totalRows: 3, merges };
}

/** Text columns A, B, C, ... of the given widths. */
function text_columns(widths: number[]): RenderLayout["columns"] {
  return widths.map((width, col) => {
    const header = String.fromCharCode(65 + col);
    return { key: header, header, width, type: "text" };
  });
}

function make_view(
  style_ids: Uint32Array,
  styles: readonly CellStyle[],
  cols: readonly number[] = [0, 1],
): VisibleWindowView {
  const rows = { start: 0, end: 3 };
  const cell_count = (rows.end - rows.start) * cols.length;
  const values = new Array<string>(cell_count).fill("x");
  return { sheet: "s1", stringPoolEpoch: 0, rows, cols, values, styleIds: style_ids, styles };
}

/** Paint `view` against a fresh recording context and return it for inspection. */
function render(
  view: VisibleWindowView,
  layout: RenderLayout,
  viewport: Viewport,
  theme: Theme = make_theme(),
  damage?: PaintDamage,
): RecordingCtx {
  const ctx = make_recording_ctx();
  const canvas = ctx as unknown as CanvasRenderingContext2D;
  const numbered = withNumberTexts(view, layout.columns, layout.zoom ?? 1, themeFontSize(theme));
  paintFrame(canvas, numbered, layout, theme, viewport, 1, NO_RENDERERS, damage);
  return ctx;
}

const UNIFORM_VIEWPORT: Viewport = { scrollTop: 0, scrollLeft: 0, width: 400, height: 300 };

/** Paint one column with a row per style, row `i` holding `values[i]` in `styles[i]`. */
function paint_column(
  styles: readonly CellStyle[],
  values: VisibleWindowView["values"] = styles.map((_, row) => `r${row}`),
  {
    theme = make_theme(),
    ...column
  }: Partial<RenderLayout["columns"][number]> & { theme?: Theme } = {},
): RecordingCtx {
  const view: VisibleWindowView = {
    sheet: "s1",
    stringPoolEpoch: 0,
    rows: { start: 0, end: styles.length },
    cols: [0],
    values,
    styleIds: Uint32Array.from(styles, (_, row) => row),
    styles,
  };
  const layout: RenderLayout = {
    ...make_layout([{ key: "a", header: "A", width: 100, type: "text", ...column }]),
    totalRows: styles.length,
  };
  return render(view, layout, { ...UNIFORM_VIEWPORT, height: 1_000 }, theme);
}

it("puts a cell font family first and keeps the theme families as fallbacks", () => {
  const theme = make_theme({ font: 'normal 450 13px "Inter Variable", sans-serif' });
  expect(fontFor(theme, { fontFamily: "Calibri" })).toBe(
    '450 13px "Calibri", "Inter Variable", sans-serif',
  );
  expect(fontFor(theme, { fontFamily: "Times New Roman", bold: true, fontSize: 16 })).toBe(
    'bold 16px "Times New Roman", "Inter Variable", sans-serif',
  );
});

it.each([
  {
    name: "lets a cell number format override the column, and General opt out of it",
    column: { width: 150, type: "number" as const, numberFormat: "$#,##0" },
    values: [0.5, 0.5, 0.5],
    styles: [{}, { numberFormat: "0.0%" }, { numberFormat: "General" }],
    painted: ["$1", "50.0%", "0.5"],
  },
  {
    // 60 px wide: 48 px for text, 6 characters at the stub's 7 px each.
    name: "narrows a General number to a narrow cell as Excel does, and fills a fixed format with #",
    column: { width: 60, type: "general" as const },
    values: [1234.5678, 123456789012, 1234567],
    styles: [{}, {}, { numberFormat: "#,##0" }],
    painted: ["1234.6", "1E+11", "######"],
  },
  {
    // 115 px wide less the padding and 45 px of indent: 58 px, 8 characters.
    name: "narrows an indented General number to the room its indent leaves",
    column: { width: 115, type: "general" as const },
    values: [1234.56789],
    styles: [{ indent: 5 }],
    painted: ["1234.568"],
  },
  {
    // Excel 16.0 fills the cell with # at any width for a date it cannot show.
    name: "fills the cell of a date before 1900 or after 9999 with #, however wide",
    column: { width: 150, type: "number" as const, numberFormat: "yyyy-mm-dd" },
    values: [-1, 2_958_466, 45_351],
    styles: [{}, {}, {}],
    painted: ["#".repeat(19), "#".repeat(19), "2024-02-29"],
  },
  {
    name: "paints a loading cell as a static bar instead of its #GETTING_DATA text",
    column: { width: 100, type: "text" as const },
    values: ["#GETTING_DATA", "Ready"],
    styles: [{}, {}],
    painted: ["Ready"],
  },
])("$name", ({ column, values, styles, painted }) => {
  const ctx = paint_column(styles, values, column);
  const texts = ctx.fillTexts.filter((call) => call.y > HEADER_HEIGHT).map((call) => call.text);
  expect(texts).toEqual([...painted]);
});

// Excel 16.0.20625 shows `#########` for #GETTING_DATA at the default width
// and `####` for #DIV/0! in a narrow column, as for a number, while text
// that reads `#DIV/0!` spills on. A value still loading paints its bar.
it("fills an error value too wide for its cell with #, as a number, and text spills", () => {
  // 60 px wide: 48 px for text, 6 characters at the stub's 7 px each.
  const view: VisibleWindowView = {
    sheet: "s1",
    stringPoolEpoch: 0,
    rows: { start: 0, end: 5 },
    cols: [0],
    values: ["#DIV/0!", "#N/A", "#DIV/0!", "#GETTING_DATA", "#GETTING_DATA"],
    styleIds: new Uint32Array(5),
    styles: [{}],
    // The fourth is a typed constant; the fifth a formula still loading.
    valueKinds: Uint8Array.from([KIND_STRING, KIND_STRING, KIND_STRING, KIND_ERROR, KIND_STRING]),
    stringLocalIds: Int32Array.from([0, 1, -1, 2, 2]),
    localStrings: ["#DIV/0!", "#N/A", "#GETTING_DATA"],
  };
  const layout: RenderLayout = {
    ...make_layout([{ key: "a", header: "A", width: 60, type: "general" }]),
    totalRows: 5,
  };
  const ctx = render(view, layout, { ...UNIFORM_VIEWPORT, height: 1_000 });
  const texts = ctx.fillTexts.filter((call) => call.y > HEADER_HEIGHT).map((call) => call.text);
  expect(texts).toEqual(["######", "#N/A", "#DIV/0!", "######"]);
});

it("examines only visible merge intersections with thousands offscreen", () => {
  const merges = Array.from({ length: 10_000 }, (_, index) => ({
    r0: 10_000 + index * 2,
    c0: 0,
    r1: 10_000 + index * 2,
    c1: 1,
  }));
  merges.push({ r0: 0, c0: 0, r1: 1, c1: 1 });
  const layout = make_layout(text_columns([100, 100]), merges);
  const view = make_view(new Uint32Array(6), [{}]);
  resetMergeIndexResourceStatsForTest();
  render(view, layout, UNIFORM_VIEWPORT);
  const stats = getMergeIndexResourceStatsForTest();
  expect(stats.indexConstructions).toBe(1);
  expect(stats.candidatesExamined).toBeLessThanOrEqual(20);
});

it("lets a per-cell style override the column cellStyle", () => {
  const layout = make_layout([
    { key: "a", header: "A", width: 100, type: "text", cellStyle: { backgroundColor: "#ff0000" } },
  ]);
  // Row 0 overrides the column fill with its own; rows 1-2 keep the column's.
  const view = make_view(Uint32Array.from([1, 0, 0]), [{}, { backgroundColor: "#0000ff" }], [0]);
  const ctx = render(view, layout, UNIFORM_VIEWPORT);
  expect(ctx.fillRects.find((r) => r.y === HEADER_HEIGHT)?.fillStyle).toBe("#0000ff");
  expect(ctx.fillRects.filter((r) => r.fillStyle === "#ff0000").length).toBe(2);
});

it.each([
  { name: "a date at the right, as every number", value: 46023, at: "right" },
  { name: "Hebrew text at the right", value: "שלום", at: "right" },
  { name: "text whose first letter is Arabic at the right", value: "12 مرحبا", at: "right" },
] as const)("General alignment puts $name, as Excel does", ({ value, at }) => {
  expect(cellAlign({}, value, "general")).toBe(at);
});

it("keeps a General number at the right of its cell on a right-to-left sheet, and text at the left", () => {
  // Verified in Excel 16.0.20625. The frame is laid out left to right and the
  // screen mirrors it, so the screen's right is the frame's left.
  const view = make_view(new Uint32Array(6), [{}]);
  (view.values as CellScalar[]).splice(0, 3, 42, "", "Total");
  const layout = { ...make_layout(text_columns([100, 100])), rightToLeft: true };
  const ctx = render(view, layout, UNIFORM_VIEWPORT);
  const number = ctx.fillTexts.find((call) => call.text === "42");
  const text = ctx.fillTexts.find((call) => call.text === "Total");
  expect(number?.x).toBeLessThan(text?.x ?? Number.NEGATIVE_INFINITY);
});

it("lets text spill through empty cells but stops before occupied neighbours", () => {
  const view = make_view(new Uint32Array(9), [{}], [0, 1, 2]);
  (view.values as string[]).splice(0, 3, "Long label", "", "occupied");
  const ctx = render(view, make_layout(text_columns([20, 24, 30])), UNIFORM_VIEWPORT);
  expect(ctx.clipRects).toContainEqual({ x: 0, y: HEADER_HEIGHT, w: 44, h: ROW_HEIGHT });
  // As in Excel, no gridline crosses the spilled text; the occupied cell keeps its own.
  const grid_line = make_theme().gridLine;
  const crosses_first_row = (boundary: number): boolean =>
    ctx.fillRects.some(
      (rect) =>
        rect.fillStyle === grid_line &&
        rect.w === 1 &&
        rect.x === boundary - 1 &&
        rect.y < HEADER_HEIGHT + ROW_HEIGHT &&
        rect.y + rect.h > HEADER_HEIGHT,
    );
  expect([crosses_first_row(20), crosses_first_row(44)]).toEqual([false, true]);
});

it("leaves out cell gridlines below 40% zoom, as Excel does", () => {
  // Verified in Excel 16.0.20625: none at 10%, 25% and 30%; back at 40%.
  const grid_line = make_theme().gridLine;
  const cell_gridlines = (zoom: number): number => {
    const layout = { ...make_layout(text_columns([40, 40])), zoom };
    const ctx = render(make_view(new Uint32Array(6), [{}]), layout, UNIFORM_VIEWPORT);
    return ctx.fillRects.filter((rect) => rect.fillStyle === grid_line && rect.y >= HEADER_HEIGHT)
      .length;
  };
  expect([cell_gridlines(0.3), cell_gridlines(0.4) > 0]).toEqual([0, true]);
});

it("lays out header text before the filter button for every alignment, as Excel does", () => {
  const layout = make_layout(text_columns([100, 100, 100, 100]));
  const style_ids = Uint32Array.from({ length: 12 }, (_, cell) => (cell < 2 ? cell + 1 : 0));
  const view = make_view(style_ids, [{}, { align: "right" }, { align: "center" }], [0, 1, 2, 3]);
  (view.values as string[]).splice(0, 4, "Revenue", "Units", "Region of sale", "");
  const filter_headers = [{ row: 0, start: 0, end: 3 }];
  const ctx = render(view, layout, { ...UNIFORM_VIEWPORT, filterHeaders: filter_headers });

  // Each 100 px cell's 16 px button sits 6 px from the right gridline, at
  // 78 px, and its text box ends 6 px before it, at 72 px.
  const text = (label: string) => ctx.fillTexts.find((call) => call.text === label);
  expect(text("Revenue")?.x).toBe(72);
  expect(text("Units")?.x).toBe(100 + (6 + 72) / 2);
  // Left-aligned text clips at its text box, not under the button or in the empty cell beside.
  const clip = { x: 200, y: HEADER_HEIGHT, w: 72, h: ROW_HEIGHT };
  expect(text("Region of sale")?.clips).toContainEqual(clip);
});

// Excel's +/- button: a square about the digits' height (9 px with 11 pt
// Calibri at 100 %), a clear gap before the item's label, centred on the
// label's digits, at every zoom and on every screen.
it("sets a pivot item's +/- button apart from its label, as tall as its digits and centred on them", () => {
  for (const zoom of [1, 2]) {
    for (const dpr of [1, 2]) {
      for (const indent of [0, 1]) {
        // A 13 px font whose digits stand 9.2 px tall, their middle 0.8 px
        // above the text's middle origin, which sits on the row's middle.
        const glyphs = { fontPx: 13 * zoom, capHeight: 9.2 * zoom, capMiddle: -0.8 * zoom };
        const cell = { x: 0, y: 0, w: 100 * zoom, h: 28 * zoom };
        const button = pivotExpandButtonRect(cell, indent, zoom, glyphs, dpr);
        const label = (6 + (indent + 1) * 9) * zoom;
        const device = 1 / dpr;
        // About 0.3 em between the box and the label, less only where the box
        // reaches the cell's left gridline.
        const gap = label - (button.x + button.w);
        expect(gap).toBeGreaterThanOrEqual(0.3 * 13 * zoom - zoom - device);
        expect(gap).toBeLessThanOrEqual(0.3 * 13 * zoom + device);
        // Centred on the digits' middle, not the row's.
        expect(Math.abs(button.y + button.h / 2 - (14 * zoom - 0.8 * zoom))).toBeLessThanOrEqual(
          device / 2,
        );
        // About 1.1 times the digits' height, never under 9 px at 100 %.
        expect(button.w).toBeGreaterThanOrEqual(9 * zoom);
        expect(Math.abs(button.w - 1.1 * 9.2 * zoom)).toBeLessThanOrEqual(2 * device);
        expect(button.h).toBe(button.w);
        // On the device pixel grid, sized so one-pixel lines centre in it.
        // Its lines thicken with the zoom, as the text does: one pixel at
        // 100 %, two at 200 %, on whole device pixels.
        const stroke = pivotExpandStroke(dpr, zoom) * dpr;
        expect(stroke).toBe(Math.max(1, Math.round(zoom * dpr)));
        expect(Number.isInteger(stroke)).toBe(true);
        expect((button.w * dpr) % 2).toBe(stroke % 2);
        for (const edge of [button.x, button.y]) expect(Number.isInteger(edge * dpr)).toBe(true);

        // A mouse hits the box and a margin of 2 px; a finger the whole row
        // before the label.
        const mouse = pivotExpandButtonHitRect(cell, indent, zoom, glyphs);
        expect(mouse.x).toBeLessThanOrEqual(button.x);
        expect(mouse.x + mouse.w).toBeLessThanOrEqual(label);
        expect(mouse.h).toBeLessThan(cell.h);
        expect(mouse.w).toBeLessThanOrEqual(button.w + 4 * zoom + 1);
        expect(pivotExpandButtonHitRect(cell, indent, zoom, glyphs, true)).toEqual({
          x: 0,
          y: 0,
          w: label,
          h: 28 * zoom,
        });
      }
    }
  }
});

it("scales the filter button, its room and the text padding with the zoom, as Excel does", () => {
  for (const zoom of [0.5, 1, 1.5, 2]) {
    for (const height of [20, 32]) {
      const cell = { x: 0, y: 0, w: 100 * zoom, h: height * zoom };
      const button = filterButtonRect(cell, zoom);
      // A 16 px button, 6 px from the right gridline as the text is from the
      // left one, centred in the row: all at the zoom.
      expect(button).toEqual({
        x: (100 - 6 - 16) * zoom,
        y: ((height - 16) / 2) * zoom,
        w: 16 * zoom,
        h: 16 * zoom,
      });
      // The text box ends that room again before the button.
      expect(filterTextRight(cell, zoom)).toBe((100 - 6 - 16 - 6) * zoom);
      // A pointer opens the dropdown over the button and the inset, at least 24 px wide for touch.
      const hit = filterButtonHitRect(cell, zoom);
      expect([hit.x + hit.w, hit.w]).toEqual([100 * zoom, Math.max(24, 22 * zoom)]);
      // A list cell's arrow grows with the cell too.
      expect(listButtonRect(cell, zoom).w).toBe(Math.min(18 * zoom, cell.h));
    }
  }

  // Cell text keeps 12 px from its gridlines at 200%, not 6.
  const style_ids = new Uint32Array(6);
  style_ids[1] = 1;
  const view = make_view(style_ids, [{ align: "right" }, {}], [0, 1]);
  (view.values as string[]).splice(0, 2, "Units", "Region");
  const ctx = render(view, { ...make_layout(text_columns([100, 100])), zoom: 2 }, UNIFORM_VIEWPORT);
  const text = (label: string) => ctx.fillTexts.find((call) => call.text === label);
  expect([text("Units")?.x, text("Region")?.x]).toEqual([100 - 12, 100 + 12]);
});

it("marks text too small to read with one line instead of drawing its glyphs", () => {
  // 3 px text is under the 4 px mark size; 4 px text still draws.
  const ctx = paint_column([{ fontSize: 3 }, { fontSize: 4 }], ["abcd", "efgh"]);
  const drawn = ctx.fillTexts.map((call) => call.text);
  expect([drawn.includes("abcd"), drawn.includes("efgh")]).toEqual([false, true]);
  // Half an em per character: 4 × 3 × 0.5 = 6 px, after the 6 px padding, at the row's middle.
  const row_middle = Math.round(HEADER_HEIGHT + ROW_HEIGHT / 2);
  expect(ctx.fillRects).toContainEqual(
    expect.objectContaining({ x: 6, y: row_middle, w: 6, h: 1 }),
  );
});

// One width unit per character, so expected breaks can be worked out by hand.
const monospace = {
  measureText: (text: string) => ({ width: text.length }),
} as unknown as Parameters<typeof layoutTextLines>[0];

it.each([
  ["breaks after the last whitespace", "aa bb cc", 4, ["aa ", "bb ", "cc"]],
  ["keeps a whitespace that overflows on its line", "aa bb cc", 5, ["aa bb ", "cc"]],
  ["breaks a word with no whitespace mid-word", "abcdef", 4, ["abcd", "ef"]],
  ["gives a too-wide first character its own line", "ab", 0.5, ["a", "b"]],
  ["keeps empty paragraphs", "a\n\nb", 4, ["a", "", "b"]],
  [
    "wraps a long paragraph line by line",
    "word ".repeat(6).trim(),
    12,
    ["word word ", "word word ", "word word"],
  ],
  // The fake measure counts code units, so a cluster is wider than the cell.
  ["keeps an emoji ZWJ sequence whole", "ab 👨‍👩‍👧‍👦 cd", 4, ["ab ", "👨‍👩‍👧‍👦", " cd"]],
  ["keeps a combining mark with its letter", "cafe\u0301s", 4, ["caf", "e\u0301s"]],
  [
    "ends a clustered paragraph whose last line fills the cell",
    "e\u0301".repeat(6),
    4,
    ["e\u0301e\u0301", "e\u0301e\u0301", "e\u0301e\u0301"],
  ],
  [
    "breaks a clustered paragraph after its last whitespace",
    "e\u0301e\u0301 e\u0301e\u0301 e\u0301",
    10,
    ["e\u0301e\u0301 e\u0301e\u0301 ", "e\u0301"],
  ],
])("%s", (_, text, width, expected) => {
  expect(layoutTextLines(monospace, text, width)).toEqual(expected);
});

/** Paint `text` wrapped in a `width` px cell 48 px tall and return the lines drawn inside it. */
function paint_wrapped(text: string, width: number): RecordingCtx["fillTexts"] {
  const layout = make_layout([{ key: "a", header: "A", width, type: "text" }]);
  const view = make_view(Uint32Array.from([1, 0, 0]), [{}, { wrap: true }], [0]);
  (view.values as string[])[0] = text;
  const viewport = {
    ...UNIFORM_VIEWPORT,
    rowTops: Float64Array.from([0, 48, 72]),
    rowHeights: Float64Array.from([48, 24, 24]),
  };
  return render(view, layout, viewport).fillTexts.filter(
    (call) => call.y >= HEADER_HEIGHT && call.y < HEADER_HEIGHT + 48,
  );
}

it("breaks an overlong token at character boundaries", () => {
  const painted = paint_wrapped("abcdef", 26);
  expect(painted.map((call) => call.text).join("")).toBe("abcdef");
  expect(painted.length).toBeGreaterThan(1);
});

it("paints the first lines of a long clustered paragraph inside its cell, whole clusters only", () => {
  const painted = paint_wrapped("e\u0301".repeat(20_000), 40);
  expect(painted.length).toBeGreaterThan(1);
  expect(painted.length).toBeLessThan(5);
  expect(painted.every((call) => /^(?:e\u0301)+$/u.test(call.text))).toBe(true);
  expect(painted.every((call) => call.x >= 0 && call.x < 40)).toBe(true);
});

const blit_viewport = (at: Partial<Viewport>): Viewport => ({
  scrollTop: 0,
  scrollLeft: 0,
  width: 400,
  height: 300,
  contentRevision: 7,
  ...at,
});

function run_blit(prev: Partial<Viewport>, next: Partial<Viewport>, sideways_safe = true) {
  const ctx = make_recording_ctx();
  const draws: unknown[][] = [];
  ctx.drawImage = (...args: unknown[]) => {
    draws.push(args);
  };
  const damage = blitScroll(
    ctx as unknown as CanvasRenderingContext2D,
    {} as HTMLCanvasElement,
    make_theme(),
    blit_viewport(prev),
    blit_viewport(next),
    1,
    1,
    sideways_safe,
  );
  return { damage, draws };
}

// A rounded copy plus an exact-offset repaint leaves sub-pixel-shifted glyph
// slices that accumulate into ghosting on touchpad scrolls.
it.each([
  ["refuses a fractional device-pixel shift", { scrollTop: 100 }, { scrollTop: 100.4 }, undefined],
  [
    "blits an exact device-pixel shift",
    { scrollTop: 100 },
    { scrollTop: 103 },
    { x: 0, y: 297, w: 400, h: 3, seam: "top" },
  ],
  [
    "blits a scroll right, leaving the exposed columns",
    { scrollLeft: 100 },
    { scrollLeft: 130 },
    { x: 370, y: 0, w: 30, h: 300, seam: "left" },
  ],
  [
    "blits a scroll left, leaving the exposed columns",
    { scrollLeft: 130 },
    { scrollLeft: 100 },
    { x: 0, y: 0, w: 30, h: 300, seam: "right" },
  ],
] as const)("%s", (_, prev, next, damage) => {
  const blit = run_blit(prev, next);
  expect(blit.damage).toEqual(damage);
  expect(blit.draws).toHaveLength(damage ? 1 : 0);
});

it("repaints a sideways scroll in full when text can spill, and shifts borders", () => {
  const dense = make_view(new Uint32Array(9), [{}], [0, 1, 2]);
  const layout = make_layout(text_columns([20, 20, 20, 20, 20]));
  expect(sidewaysBlitSafe(dense, layout)).toBe(true);
  // Text beside an empty cell spills only as far as the painted window
  // reaches, so shifted pixels need not match the next full repaint.
  const values = Array.from(dense.values);
  values[4] = null;
  expect(sidewaysBlitSafe({ ...dense, values }, layout)).toBe(false);
  // Not beside it when the empty cell's column is not the next one.
  expect(sidewaysBlitSafe({ ...dense, cols: [0, 2, 4], values }, layout)).toBe(true);
  // Text centered across a selection spans the cells beside it, as spilled text does.
  const across = make_view(new Uint32Array(9), [{ align: "centerAcrossSelection" }], [0, 1, 2]);
  expect(sidewaysBlitSafe(across, layout)).toBe(false);
  // Borders shift with their cells; the strip grows past its seam instead.
  const bordered = make_view(
    new Uint32Array(9).fill(1),
    [{}, { border: { all: { color: "#000000" } } }],
    [0, 1, 2],
  );
  expect(sidewaysBlitSafe(bordered, layout)).toBe(true);

  const sideways = run_blit({ scrollLeft: 100 }, { scrollLeft: 130 }, false);
  expect(sideways.damage).toBeUndefined();
  expect(sideways.draws).toHaveLength(0);
  const vertical = run_blit({ scrollTop: 100 }, { scrollTop: 103 }, false);
  expect(vertical.draws).toHaveLength(1);
});

// A border on the seam was half clipped at the canvas or gutter edge in the
// frame the blit copied, so a bordered frame repaints the strip from the
// nearest cell edge that no stroke on the seam reaches.
it.each([
  // Columns A to D span [0, 100), [100, 200), [200, 300) and [300, 400).
  ["scroll right, seam on a column edge", { x: 300, w: 100, seam: "left" }, [202, 198]],
  ["scroll right, seam inside a column", { x: 350, w: 50, seam: "left" }, [302, 98]],
  ["scroll right, seam 1 px past an edge", { x: 301, w: 99, seam: "left" }, [202, 198]],
  ["scroll left, seam on a column edge", { x: 0, w: 100, seam: "right" }, [0, 198]],
  ["scroll left, no edge far enough", { x: 0, w: 399, seam: "right" }, [0, 400]],
] as const)("grows a bordered sideways strip: %s", (_, at, [x, w]) => {
  const layout = make_layout(text_columns([100, 100, 100, 100]));
  const strip = { ...at, y: 0, h: 300 };
  const bordered = make_view(
    new Uint32Array(12).fill(1),
    [{}, { border: { all: { color: "#000000" } } }],
    [0, 1, 2, 3],
  );
  expect(render(bordered, layout, UNIFORM_VIEWPORT, make_theme(), strip).clipRects).toContainEqual({
    x,
    y: 0,
    w,
    h: 300,
  });
  // Without a border nothing straddles the seam, and the strip stays as it is.
  const plain = make_view(new Uint32Array(12), [{}], [0, 1, 2, 3]);
  expect(render(plain, layout, UNIFORM_VIEWPORT, make_theme(), strip).clipRects).toContainEqual({
    x: at.x,
    y: 0,
    w: at.w,
    h: 300,
  });
});

it.each([
  // Below the 20 px header, rows 1 to 3 span [20, 44), [44, 68) and [68, 92).
  ["scroll down, seam on a row edge", { y: 68, h: 232, seam: "top" }, [46, 254]],
  ["scroll up, seam on a row edge", { y: 20, h: 24, seam: "bottom" }, [20, 46]],
] as const)("grows a bordered vertical strip: %s", (_, at, [y, h]) => {
  const layout = make_layout(text_columns([100, 100, 100, 100]));
  const strip = { ...at, x: 0, w: 400 };
  const bordered = make_view(
    new Uint32Array(12).fill(1),
    [{}, { border: { all: { color: "#000000" } } }],
    [0, 1, 2, 3],
  );
  expect(render(bordered, layout, UNIFORM_VIEWPORT, make_theme(), strip).clipRects).toContainEqual({
    x: 0,
    y,
    w: 400,
    h,
  });
});

it("strokes each kind of border line once a frame, whatever the cell count", () => {
  const layout = make_layout(text_columns([100, 100, 100, 100]));
  const thin = { color: "#1f4e79", width: 1 };
  const thick = { color: "#c00000", width: 3 };
  // Style 3's border is another object of the same kind as style 1's.
  const view = make_view(
    Uint32Array.from([1, 3, 2, 1, 1, 3, 2, 1, 1, 3, 2, 1]),
    [{}, { border: { all: thin } }, { border: { all: thick } }, { border: { all: { ...thin } } }],
    [0, 1, 2, 3],
  );
  const ctx = render(view, layout, UNIFORM_VIEWPORT);
  const strokes = ctx.strokes.filter((stroke) => [thin.color, thick.color].includes(stroke.style));
  expect(strokes.map((stroke) => [stroke.style, stroke.segments.length])).toEqual([
    [thin.color, 9 * 4],
    [thick.color, 3 * 4],
  ]);
});

it("fills a run of equal fills side by side as one rectangle, under the text of its cells", () => {
  const layout = make_layout(text_columns([100, 100, 100, 100]));
  const band = "#d9e1f2";
  // Row 1 fills A:D, row 2 fills A:B and D, row 3 has no fill.
  const view = make_view(
    Uint32Array.from([1, 1, 1, 1, 1, 1, 0, 1, 0, 0, 0, 0]),
    [{}, { backgroundColor: band }],
    [0, 1, 2, 3],
  );
  const ctx = render(view, layout, UNIFORM_VIEWPORT);
  expect(ctx.fillRects.filter((rect) => rect.fillStyle === band)).toEqual([
    { x: 0, y: HEADER_HEIGHT, w: 400, h: ROW_HEIGHT, fillStyle: band },
    { x: 0, y: HEADER_HEIGHT + ROW_HEIGHT, w: 200, h: ROW_HEIGHT, fillStyle: band },
    { x: 300, y: HEADER_HEIGHT + ROW_HEIGHT, w: 100, h: ROW_HEIGHT, fillStyle: band },
  ]);
});

it("paints only the cells and header labels inside a sideways strip", () => {
  const layout = make_layout(text_columns([100, 100, 100, 100]));
  const view = make_view(new Uint32Array(12), [{}], [0, 1, 2, 3]);
  // Column D spans x in [300, 400), the strip a sideways blit left.
  const strip = { x: 300, y: 0, w: 100, h: 300 };
  const ctx = render(view, layout, UNIFORM_VIEWPORT, make_theme(), strip);
  expect(ctx.fillTexts.map((call) => call.text).filter((text) => text !== "x")).toEqual(["D"]);
  expect(ctx.fillTexts.filter((call) => call.text === "x")).toHaveLength(3);
});

it("paints a row label whose band overlaps the damage strip but whose center does not", () => {
  const layout = make_layout([{ key: "a", header: "A", width: 100, type: "text" }]);
  const view = make_view(new Uint32Array(3), [{}], [0]);
  const theme = make_theme({ rowHeaderWidth: 40 });
  // Row 1 band: y in [44, 68), center 56. Strip covers only its lower
  // quarter [62, 80): center-point culling would skip the label and let the
  // strip's background erase the glyph half inside it - sliced digits.
  const ctx = render(view, layout, UNIFORM_VIEWPORT, theme, { x: 0, y: 62, w: 400, h: 18 });
  const label = ctx.fillTexts.find((call) => call.text === "2");
  expect(label?.y).toBe(56);
});

const LIGHT = make_theme({
  fg: "#1f2328",
  bg: "#ffffff",
  headerFg: "#1f2328",
  headerBg: "#f6f8fa",
});
const DARK = make_theme({
  fg: "#e6edf3",
  bg: "#0d1117",
  headerFg: "#e6edf3",
  headerBg: "#161b22",
});
// Black to white, the #706 repro fill, saturated fills and a translucent fill.
const FILLS = [
  "#000000",
  "#1e293b",
  "#475569",
  "#7f7f7f",
  "#94a3b8",
  "#cbd5e1",
  "#e6f2ec",
  "#ffffff",
  "#1d4ed8",
  "#fde047",
  "#dc2626",
  "rgba(0, 0, 0, 0.1)",
];

function luminance_of(css: string): number {
  const color = parseRgbColor(css);
  if (!color) throw new Error(`unparsed colour ${css}`);
  return relativeLuminance(color);
}

for (const [name, theme] of [
  ["light", LIGHT],
  ["dark", DARK],
] as const) {
  it(`contrasts automatic text with each fill in the ${name} theme`, () => {
    const ctx = paint_column(
      FILLS.map((background_color) => ({ backgroundColor: background_color })),
      undefined,
      { theme },
    );
    FILLS.forEach((fill, row) => {
      const text = ctx.fillTexts.find((call) => call.text === `r${row}`);
      if (!text) throw new Error(`row ${row} painted no text`);
      // Judged over the theme background, as the fill is painted.
      const fill_luminance = fill.startsWith("rgba")
        ? luminance_of(name === "light" ? "#e6e6e6" : "#0c0f15")
        : luminance_of(fill);
      const text_luminance = luminance_of(text.fillStyle);
      const dark_text = text_luminance < 0.2;
      // Dark text on light fills, light text on dark fills.
      expect({ fill, darkText: dark_text }).toEqual({ fill, darkText: fill_luminance > 0.18 });
      expect([theme.fg, invert(theme.fg)]).toContain(text.fillStyle);
      expect(contrastRatio(text_luminance, fill_luminance)).toBeGreaterThanOrEqual(
        contrastRatio(
          luminance_of(text.fillStyle === theme.fg ? invert(theme.fg) : theme.fg),
          fill_luminance,
        ),
      );
    });
  });
}

it("keeps the theme foreground without a fill and an explicit text colour on a fill", () => {
  const ctx = paint_column([{}, { backgroundColor: "#e6f2ec", color: "#ff00ff" }], undefined, {
    theme: DARK,
  });
  expect(ctx.fillTexts.find((call) => call.text === "r0")?.fillStyle).toBe(DARK.fg);
  expect(ctx.fillTexts.find((call) => call.text === "r1")?.fillStyle).toBe("#ff00ff");
});

it("applies Column.headerStyle, contrasting a label with its own fill", () => {
  const layout = make_layout([
    {
      key: "a",
      header: "A",
      width: 100,
      type: "text",
      headerStyle: { backgroundColor: "#fde047" },
    },
    {
      key: "b",
      header: "B",
      width: 80,
      type: "text",
      headerStyle: { backgroundColor: "#112233", color: "#ffcc00" },
    },
    { key: "c", header: "C", width: 100, type: "text" },
  ]);
  const view = make_view(new Uint32Array(9), [{}], [0, 1, 2]);
  const ctx = render(view, layout, UNIFORM_VIEWPORT, DARK);
  const label_color = (text: string) => ctx.fillTexts.find((call) => call.text === text)?.fillStyle;
  expect([label_color("A"), label_color("B"), label_color("C")]).toEqual([
    invert(DARK.headerFg),
    "#ffcc00",
    DARK.headerFg,
  ]);
  // Column B's header gets its own background fill at the column's position.
  const bg = ctx.fillRects.find((r) => r.fillStyle === "#112233");
  expect(bg && { x: bg.x, w: bg.w, h: bg.h }).toEqual({ x: 100, w: 80, h: HEADER_HEIGHT });
});

// As Excel does.
it("paints a number in its section's color, over the font color", () => {
  const styles: CellStyle[] = [
    { numberFormat: "#,##0;[Red]-#,##0" },
    { numberFormat: "#,##0;[Red]-#,##0" },
    { numberFormat: "[Blue]0", color: "#123456" },
    { numberFormat: "0", color: "#123456" },
  ];
  const ctx = paint_column(styles, [-1200, 1200, 7, 8], { type: "number" });
  const color_of = (text: string) => ctx.fillTexts.find((call) => call.text === text)?.fillStyle;
  expect([color_of("-1,200"), color_of("7"), color_of("8")]).toEqual([
    "#ff0000",
    "#0000ff",
    "#123456",
  ]);
  expect(color_of("1,200")).not.toBe("#ff0000");
});

// https://support.microsoft.com/en-us/office/underline-cell-contents-entire-cells-or-rows-on-a-worksheet-417059bf-a786-4654-b7da-a9c7a337d5cb
it("draws Excel's double underline and its accounting underlines across the cell, or under a number only", () => {
  const ctx = paint_column(
    [
      { underline: true },
      { underline: "double" },
      { underline: "singleAccounting" },
      { underline: "doubleAccounting" },
      { underline: "doubleAccounting" },
    ],
    ["ab", "ab", "ab", "ab", 12],
  );
  // Underlines are 1 px rects inside the 100 px cell; gridlines run the whole canvas.
  const lines = (row: number) => {
    const top = HEADER_HEIGHT + row * ROW_HEIGHT;
    return ctx.fillRects
      .filter(
        (rect) =>
          rect.h === 1 && rect.x + rect.w <= 100 && rect.y >= top && rect.y < top + ROW_HEIGHT,
      )
      .map((rect) => ({ x: rect.x, w: rect.w, dy: rect.y - top }));
  };
  // The stub measures "ab" as 14 px; the cell is 100 px wide with 6 px of padding.
  const single = lines(0)[0];
  const accounting = lines(2)[0];
  if (!single || !accounting) throw new Error("a single underline was not drawn");
  expect(single).toEqual({ x: 6, w: 14, dy: expect.any(Number) });
  expect(lines(1)).toEqual([single, { ...single, dy: single.dy + 2 }]);
  expect(accounting).toEqual({ x: 6, w: 88, dy: expect.any(Number) });
  expect(accounting.dy).toBeGreaterThan(single.dy);
  expect(lines(3)).toEqual([accounting, { ...accounting, dy: accounting.dy + 2 }]);
  // Verified in Excel 16.0.20625: under a number, the accounting lines span
  // only its digits, at the right of the cell.
  expect(lines(4)).toEqual([
    { ...accounting, x: 80, w: 14 },
    { ...accounting, x: 80, w: 14, dy: accounting.dy + 2 },
  ]);
});

it("draws a cell's diagonal borders from corner to corner", () => {
  const ctx = paint_column([
    { border: { diagonal: { color: "#ff0000", up: true, down: true } } },
    { border: { diagonal: { color: "#00ff00" } } },
  ]);
  const bottom = HEADER_HEIGHT + ROW_HEIGHT;
  expect(ctx.strokes.filter((stroke) => stroke.style === "#ff0000")).toEqual([
    {
      style: "#ff0000",
      segments: [
        { x0: 0, y0: HEADER_HEIGHT, x1: 100, y1: bottom },
        { x0: 0, y0: bottom, x1: 100, y1: HEADER_HEIGHT },
      ],
    },
  ]);
  // A diagonal line that names no corner draws nothing, as in Excel.
  expect(ctx.strokes.some((stroke) => stroke.style === "#00ff00")).toBe(false);
});

it("fills a cell with Excel's 8-pixel pattern tile in its pattern color over its background", () => {
  const tiles: RecordingCtx[] = [];
  const offscreen = Object.getOwnPropertyDescriptor(globalThis, "OffscreenCanvas");
  Object.defineProperty(globalThis, "OffscreenCanvas", {
    configurable: true,
    value: class {
      getContext() {
        const tile = make_recording_ctx();
        tiles.push(tile);
        return tile;
      }
    },
  });
  try {
    const ctx = make_recording_ctx();
    ctx.createPattern = (tile: unknown) => ({ tile });
    const view: VisibleWindowView = {
      ...make_view(Uint32Array.from([1, 0, 0]), [
        {},
        { patternStyle: "darkVertical", patternColor: "#ff0000", backgroundColor: "#ffff00" },
      ]),
      cols: [0],
    };
    const canvas = ctx as unknown as CanvasRenderingContext2D;
    paintFrame(
      canvas,
      withNumberTexts(view, [], 1, 12),
      make_layout(text_columns([100])),
      make_theme(),
      UNIFORM_VIEWPORT,
      1,
      NO_RENDERERS,
    );
    const [tile] = tiles;
    expect(ctx.fillRects).toContainEqual({
      x: 0,
      y: HEADER_HEIGHT,
      w: 100,
      h: ROW_HEIGHT,
      fillStyle: expect.objectContaining({ tile: expect.anything() }),
    });
    // Vertical Stripe: two pattern-colored columns of every four, on a full yellow tile.
    expect(tile?.fillRects[0]).toEqual({ x: 0, y: 0, w: 8, h: 8, fillStyle: "#ffff00" });
    const stripes = tile?.fillRects.slice(1).filter((rect) => rect.fillStyle === "#ff0000") ?? [];
    expect(stripes).toHaveLength(32);
    expect(new Set(stripes.map((rect) => rect.x))).toEqual(new Set([0, 1, 4, 5]));
  } finally {
    if (offscreen) Object.defineProperty(globalThis, "OffscreenCanvas", offscreen);
    else Reflect.deleteProperty(globalThis, "OffscreenCanvas");
  }
});

it.each([
  {
    name: "runs a linear Fill Effects gradient at its angle across the cell",
    gradient: { degree: 90 },
    // 90° runs from the top edge to the bottom one.
    lines: [[50, HEADER_HEIGHT, 50, HEADER_HEIGHT + ROW_HEIGHT]],
  },
  {
    name: "shades a From center path gradient from the middle out to each edge",
    gradient: { type: "path" as const, left: 0.5, right: 0.5, top: 0.5, bottom: 0.5 },
    lines: [
      [0, HEADER_HEIGHT + 12, 0, HEADER_HEIGHT],
      [0, HEADER_HEIGHT + 12, 0, HEADER_HEIGHT + ROW_HEIGHT],
      [50, 0, 0, 0],
      [50, 0, 100, 0],
    ],
  },
])("$name", ({ gradient, lines }) => {
  const stops = [
    { position: 0, color: "#ffffff" },
    { position: 1, color: "#4472c4" },
  ];
  const ctx = make_recording_ctx();
  const gradients: { line: number[]; stops: [number, string][] }[] = [];
  ctx.createLinearGradient = (...line: number[]) => {
    const created = { line, stops: [] as [number, string][] };
    gradients.push(created);
    return { addColorStop: (offset: number, color: string) => created.stops.push([offset, color]) };
  };
  const view: VisibleWindowView = {
    ...make_view(Uint32Array.from([1, 0, 0]), [{}, { gradientFill: { ...gradient, stops } }]),
    cols: [0],
  };
  const canvas = ctx as unknown as CanvasRenderingContext2D;
  paintFrame(
    canvas,
    withNumberTexts(view, [], 1, 12),
    make_layout(text_columns([100])),
    make_theme(),
    UNIFORM_VIEWPORT,
    1,
    NO_RENDERERS,
  );
  expect(gradients.map((created) => created.line)).toEqual(lines.map((line) => [...line]));
  for (const created of gradients) {
    expect(created.stops).toEqual([
      [0, "#ffffff"],
      [1, "#4472c4"],
    ]);
  }
});

// Excel's Format Cells › Alignment options:
// https://support.microsoft.com/en-us/office/align-or-rotate-text-in-a-cell-8b9d6b3a-1a2f-4ab5-9e61-81e3fd4bbe39
// The painter of these options is excel-text-layout.ts, which a sheet
// without them never loads.
it("paints such text level until its painter loads, then tells the grid to repaint", async () => {
  resetExcelTextLayoutForTest();
  const installed = Promise.withResolvers<void>();
  const stop = onExcelTextLayoutInstalled(installed.resolve);
  const styles: CellStyle[] = [{ textRotation: 90 }, { align: "justify" }, { indent: 1 }];
  const values = ["up", "aaaa bbbb cccc dddd", "plain"];
  const level = paint_column(styles, values);
  expect(level.rotations).toEqual([]);
  expect(level.fillTexts.map((call) => call.text)).toContain("aaaa bbbb cccc dddd");

  await installed.promise;
  stop();
  expect(paint_column(styles, values).rotations).toEqual([-Math.PI / 2]);
});

it("repeats Fill text and spreads Justify and Distributed lines to both edges, as Excel does", () => {
  installExcelTextLayout(EXCEL_TEXT_LAYOUT);
  // A 100 px cell leaves 88 px for text: 12 characters at the stub's 7 px each.
  const ctx = paint_column(
    [{ align: "fill" }, { align: "justify" }, { align: "distributed" }],
    ["ab", "aaaa bbbb cccc dddd", "aaaa bbbb cccc dddd"],
  );
  const row = (index: number) =>
    ctx.fillTexts
      .filter((call) => {
        const top = HEADER_HEIGHT + index * ROW_HEIGHT;
        return call.y > top && call.y < top + ROW_HEIGHT;
      })
      .map((call) => [call.text, call.x]);
  expect(row(0)).toEqual([["abababababab", 6]]);
  // The line that wraps spreads; Justify leaves a paragraph's last line as it is.
  expect(row(1)).toEqual([
    ["aaaa", 6],
    ["bbbb", 66],
    ["cccc dddd", 6],
  ]);
  expect(row(2)).toEqual([
    ["aaaa", 6],
    ["bbbb", 66],
    ["cccc", 6],
    ["dddd", 66],
  ]);
});

it("centers text across the blank cells to its right that share Center Across Selection", () => {
  // Row 1: the title in A, B blank with the same alignment, C blank without it.
  const view = make_view(
    Uint32Array.from([1, 1, 0, 0, 0, 0, 0, 0, 0]),
    [{}, { align: "centerAcrossSelection" }],
    [0, 1, 2],
  );
  (view.values as (string | null)[]).splice(0, 3, "Title", null, null);
  const ctx = render(view, make_layout(text_columns([100, 100, 100])), UNIFORM_VIEWPORT);
  const title = ctx.fillTexts.find((call) => call.text === "Title");
  expect(title?.x).toBe(100);
  expect(title?.clips).toContainEqual({ x: 0, y: HEADER_HEIGHT, w: 200, h: ROW_HEIGHT });
  // No gridline crosses the centered title, as under spilled text.
  const grid_line = make_theme().gridLine;
  const crosses_title = ctx.fillRects.some(
    (rect) =>
      rect.fillStyle === grid_line &&
      rect.w === 1 &&
      rect.x === 99 &&
      rect.y < HEADER_HEIGHT + ROW_HEIGHT &&
      rect.y + rect.h > HEADER_HEIGHT,
  );
  expect(crosses_title).toBe(false);
});

it("centers text across selection only up to a cell that holds empty text", () => {
  // Verified in Excel 16.0.20625: B1 holds "" with the same alignment, so the
  // title centers in A1 alone.
  const view = make_view(
    Uint32Array.from([1, 1, 0, 0, 0, 0, 0, 0, 0]),
    [{}, { align: "centerAcrossSelection" }],
    [0, 1, 2],
  );
  (view.values as string[]).splice(0, 3, "Title", "", "");
  const ctx = render(view, make_layout(text_columns([100, 100, 100])), UNIFORM_VIEWPORT);
  const title = ctx.fillTexts.find((call) => call.text === "Title");
  expect(title?.clips).toContainEqual({ x: 0, y: HEADER_HEIGHT, w: 100, h: ROW_HEIGHT });
});

it("turns text by its angle, stacks Vertical Text and shrinks text to fit, as Excel does", () => {
  installExcelTextLayout(EXCEL_TEXT_LAYOUT);
  const ctx = paint_column(
    [
      { textRotation: 90 },
      { textRotation: "vertical" },
      { shrinkToFit: true },
      { shrinkToFit: true },
    ],
    ["up", "ab", "abcdefghijklmnopqrstuvwxyz", "fits"],
  );
  expect(ctx.rotations).toEqual([-Math.PI / 2]);
  // One letter under the other in a 7 px column at the cell's left padding.
  const letters = ctx.fillTexts.filter((call) => call.text === "a" || call.text === "b");
  expect(letters.map((call) => call.x)).toEqual([9.5, 9.5]);
  expect((letters[1]?.y ?? 0) - (letters[0]?.y ?? 0)).toBeCloseTo(13 * 1.2);
  // 26 letters are 182 px wide in 88 px of room, so 13 px text draws at 13 × 88 / 182 px.
  const font_of = (text: string) => ctx.fillTexts.find((call) => call.text === text)?.font;
  expect(font_of("abcdefghijklmnopqrstuvwxyz")).toStartWith(`${(13 * 88) / 182}px`);
  expect(font_of("fits")).toBe(DEFAULT_THEME.font);
});

function invert(css: string): string {
  const color = parseRgbColor(css);
  if (!color) throw new Error(`unparsed colour ${css}`);
  const byte = (value: number) => (255 - value).toString(16).padStart(2, "0");
  return `#${byte(color.red)}${byte(color.green)}${byte(color.blue)}`;
}
