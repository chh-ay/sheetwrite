// Small pictures of conditional formats, as Excel draws them in the Data
// Bars, Color Scales and Icon Sets galleries and in the Format column and
// Preview of its rule dialogs: bars, the bands of a scale, a set's icons, or
// sample text in a rule's style. grid.css's `.sheetwrite-rule-picture` sizes
// them; their colours are the rule's own, so they are set inline.

import type {
  CellStyle,
  ConditionalFormatPredicate,
  ConditionalIconSetName,
} from "./types/cell.js";

/** Excel's icon sets and their names, in its gallery order: Directional, Shapes, Indicators, Ratings. */
export const ICON_SET_NAMES: readonly (readonly [ConditionalIconSetName, string])[] = [
  ["3Arrows", "3 Arrows (Colored)"],
  ["3ArrowsGray", "3 Arrows (Gray)"],
  ["3Triangles", "3 Triangles"],
  ["4ArrowsGray", "4 Arrows (Gray)"],
  ["4Arrows", "4 Arrows (Colored)"],
  ["5ArrowsGray", "5 Arrows (Gray)"],
  ["5Arrows", "5 Arrows (Colored)"],
  ["3TrafficLights1", "3 Traffic Lights (Unrimmed)"],
  ["3TrafficLights2", "3 Traffic Lights (Rimmed)"],
  ["3Signs", "3 Signs"],
  ["4TrafficLights", "4 Traffic Lights"],
  ["4RedToBlack", "Red To Black"],
  ["3Symbols", "3 Symbols (Circled)"],
  ["3Symbols2", "3 Symbols (Uncircled)"],
  ["3Flags", "3 Flags"],
  ["3Stars", "3 Stars"],
  ["4Rating", "4 Ratings"],
  ["5Quarters", "5 Quarters"],
  ["5Rating", "5 Ratings"],
  ["5Boxes", "5 Boxes"],
];

/** The number of icons in `set`: its first digit. */
export function iconCount(set: ConditionalIconSetName): number {
  return Number(set[0]);
}

/** The size of one icon in a picture, in CSS pixels, as a cell of the default height draws it. */
const ICON_PX = 16;

function picture(kind: string, tag: "span" | "canvas" = "span"): HTMLElement {
  const element = document.createElement(tag);
  element.className = "sheetwrite-rule-picture";
  element.dataset.kind = kind;
  element.setAttribute("aria-hidden", "true");
  return element;
}

function bars(color: string, gradient: boolean, border: string | undefined): HTMLElement {
  const box = picture("dataBar");
  for (const length of [100, 70, 40]) {
    const bar = document.createElement("span");
    bar.style.width = `${length}%`;
    bar.style.background = gradient ? `linear-gradient(to right, ${color}, #FFFFFF)` : color;
    if (border !== undefined) bar.style.border = `1px solid ${border}`;
    box.append(bar);
  }
  return box;
}

/** Bands from the highest numbers' colour down, as Excel's scale pictures run. */
function bands(colors: readonly string[]): HTMLElement {
  const box = picture("colorScale");
  for (const color of colors) {
    const band = document.createElement("span");
    band.style.background = color;
    box.append(band);
  }
  return box;
}

/** The set's icons, highest first, drawn once the cell drawing code has loaded. */
function icons(set: ConditionalIconSetName, reverse: boolean): HTMLElement {
  const count = iconCount(set);
  const canvas = picture("iconSet", "canvas") as HTMLCanvasElement;
  const scale = window.devicePixelRatio || 1;
  canvas.width = Math.round(count * ICON_PX * scale);
  canvas.height = Math.round((ICON_PX + 2) * scale);
  void import("./conditional-draw.js").then((draw) => {
    const ctx = canvas.getContext("2d");
    if (ctx === null) return;
    ctx.scale(scale, scale);
    for (let slot = 0; slot < count; slot += 1) {
      const index = reverse ? slot : count - 1 - slot;
      draw.conditionalDrawing.paintConditionalIcon(
        ctx,
        { set, index },
        [slot * ICON_PX - 2, 0, ICON_PX + 2],
        1,
      );
    }
  });
  return canvas;
}

/** Sample text in `style`, as the Format column and Preview show it. */
function sample(style: CellStyle): HTMLElement {
  const box = picture("style");
  box.textContent = "AaBbCcYyZz";
  if (style.color !== undefined) box.style.color = style.color;
  if (style.backgroundColor !== undefined) box.style.background = style.backgroundColor;
  if (style.bold) box.style.fontWeight = "bold";
  if (style.italic) box.style.fontStyle = "italic";
  const lines = [style.underline ? "underline" : "", style.strikethrough ? "line-through" : ""];
  const decoration = lines.filter((line) => line !== "").join(" ");
  if (decoration !== "") box.style.textDecoration = decoration;
  const border = style.border?.all ?? style.border?.top;
  if (border !== undefined) box.style.border = `1px solid ${border.color ?? "currentColor"}`;
  return box;
}

/** A picture of what a rule draws: its bar, scale or icons, else its style on sample text. */
export function rulePicture(when: ConditionalFormatPredicate, style: CellStyle): HTMLElement {
  switch (when.kind) {
    case "dataBar":
      return bars(when.color, when.gradient !== false, when.borderColor);
    case "colorScale":
      return bands(when.points.map((point) => point.color).reverse());
    case "iconSet":
      return icons(when.icons, when.reverse === true);
    default:
      return sample(style);
  }
}
