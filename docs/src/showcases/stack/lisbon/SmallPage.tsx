/** @jsxImportSource react */
import type { Grid, Sheet } from "@sheetwrite/core";
import { useEffect, useRef, useState } from "react";

/** The size of a page's cells beside the sheet's own, on a page of the usual width. */
const SCALE = { usual: 0.42, least: 0.3, most: 0.8 };
const USUAL_WIDTH = 330;
/** Columns become narrower than their text's scale, down to this part of it, so that all have room. */
const NARROWEST = 0.25;
/** A number may be squeezed to this part of its width. With less room it is left out: a cut one is wrong. */
const SQUEEZED = 0.6;
const MARGIN = 8;
const PADDING = 2.5;
/** Pixels of a cell's text without a size of its own. */
const TEXT_SIZE = 13;
const MOST_ROWS = 60;
const MOST_COLUMNS = 40;
const PAPER = { background: "#ffffff", lines: "#e3e7e2", text: "#161816" };

interface Size {
  readonly width: number;
  readonly height: number;
}

/** The start of a sheet, small and on white paper: its fills, and its words as they are. */
export function SmallPage({ grid, sheet, version }: { grid: Grid; sheet: Sheet; version: number }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const [size, setSize] = useState<Size>({ width: 0, height: 0 });
  useEffect(() => {
    const observer = new ResizeObserver(([entry]) => {
      if (entry) setSize({ width: entry.contentRect.width, height: entry.contentRect.height });
    });
    if (canvas.current) observer.observe(canvas.current);
    return () => observer.disconnect();
  }, []);
  useEffect(() => {
    const element = canvas.current;
    const pen = element?.getContext("2d");
    if (!element || !pen || size.width === 0) return;
    element.width = size.width * devicePixelRatio;
    element.height = size.height * devicePixelRatio;
    pen.scale(devicePixelRatio, devicePixelRatio);
    pen.fillStyle = PAPER.background;
    pen.fillRect(0, 0, size.width, size.height);
    draw(pen, size, grid, sheet);
  }, [grid, sheet, size, version]);
  return <canvas aria-hidden="true" ref={canvas} />;
}

/** Where each column or row begins, and where the last one ends. */
function places(lengths: readonly number[]): number[] {
  const starts = [MARGIN];
  let end = MARGIN;
  for (const length of lengths) {
    end += length;
    starts.push(end);
  }
  return starts;
}

/** The first cells that the sheet shows, and their places on a page of this size. */
function layout(size: Size, grid: Grid, sheet: Sheet) {
  const wanted = (SCALE.usual * size.width) / USUAL_WIDTH;
  const scale = Math.min(SCALE.most, Math.max(SCALE.least, wanted));
  const shown = sheet.columns
    .map(({ width, visible }, col) => ({ col, width, visible }))
    .filter(({ visible }) => visible !== false)
    .slice(0, MOST_COLUMNS);
  const cols = shown.map(({ col }) => col);
  const seen = { start: 0, end: Math.min(MOST_ROWS, grid.store.viewRowCount(sheet.id)) };
  // Filters and hidden rows leave gaps between the rows that the sheet shows.
  const { dataRows = [] } = grid.store.getClipboardWindow?.(sheet.id, seen, cols.slice(0, 1)) ?? {};
  const rows = Array.from(dataRows);
  const window = grid.store.getVisibleWindow(sheet.id, seen, cols);

  const has_content = (along: number) =>
    rows.some((_, down) => (window.values[down * cols.length + along] ?? "") !== "");
  const used = shown.slice(0, cols.findLastIndex((_, along) => has_content(along)) + 1);
  const natural = used.reduce((sum, { width }) => sum + width, 0);
  const fitting = (size.width - 2 * MARGIN) / Math.max(1, natural);
  const across = Math.min(scale, Math.max(scale * NARROWEST, fitting));
  const { rowHeight } = grid.getTheme();
  return {
    scale,
    rows,
    cols,
    window,
    lefts: places(shown.map(({ width }) => width * across)),
    tops: places(rows.map((row) => (sheet.rowHeights?.get(row) ?? rowHeight) * scale)),
  };
}

function draw(pen: CanvasRenderingContext2D, size: Size, grid: Grid, sheet: Sheet): void {
  const { scale, rows, cols, window, lefts, tops } = layout(size, grid, sheet);
  const { values, styleIds, styles } = window;
  const start = (starts: readonly number[], at: number) => starts[at] ?? 0;

  for (const [down, row] of rows.entries()) {
    const y = start(tops, down);
    if (y > size.height) break;
    for (const [along, col] of cols.entries()) {
      const x = start(lefts, along);
      if (x > size.width) break;
      const merge = sheet.merges?.find(
        ({ r0, c0, r1, c1 }) => row >= r0 && row <= r1 && col >= c0 && col <= c1,
      );
      if (merge && (merge.r0 !== row || merge.c0 !== col)) continue;
      const last = {
        down: merge ? rows.findLastIndex((other) => other <= merge.r1) : down,
        along: merge ? cols.findLastIndex((other) => other <= merge.c1) : along,
      };
      const width = start(lefts, last.along + 1) - x;
      const height = start(tops, last.down + 1) - y;
      const at = down * cols.length + along;
      const style = styles[styleIds[at] ?? 0];
      if (style?.backgroundColor) {
        pen.fillStyle = style.backgroundColor;
        pen.fillRect(x, y, width, height);
      }
      pen.strokeStyle = PAPER.lines;
      pen.lineWidth = 0.5;
      pen.strokeRect(x, y, width, height);

      const text = grid.getCellText({ sheet: sheet.id, row, col });
      if (text === "") continue;
      const letters = (style?.fontSize ?? TEXT_SIZE) * scale;
      pen.font = `${style?.bold ? 700 : 500} ${letters}px Archivo, sans-serif`;
      pen.fillStyle = style?.color ?? PAPER.text;
      const is_number = typeof values[at] === "number";
      const room = width - PADDING;
      if (is_number && pen.measureText(text).width * SQUEEZED > room) continue;
      const beside = along + 1 < cols.length ? values[at + 1] : "";
      const has_room_beside = !merge && (beside === null || beside === "");
      pen.save();
      pen.beginPath();
      pen.rect(x, y, has_room_beside ? size.width : width, height);
      pen.clip();
      pen.textBaseline = "middle";
      pen.textAlign = is_number ? "right" : "left";
      const line = Math.min(height, tops[1] === undefined ? height : start(tops, down + 1) - y);
      if (is_number) pen.fillText(text, x + room, y + line / 2, room);
      else pen.fillText(text, x + PADDING, y + line / 2);
      pen.restore();
    }
  }
}
