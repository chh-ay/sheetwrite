// What many scenes stand in front of. A scene with `MARGIN` draws past the 360 units of a
// card on both sides, and a page shows those parts too.
import { INK } from "./creature.js";
import { chance } from "./motion.js";
import { paint, type Shape } from "./stage.js";

export const CARD = { width: 360, height: 204 } as const;
export const MARGIN = 65;

const FROM = -MARGIN - 5;
const ACROSS = CARD.width + 2 * -FROM;

/** A band over the whole width, by default the whole picture. */
export function band(stage: Shape, fill: string, y = 0, height = CARD.height - y): Shape {
  return stage.add("rect", { x: FROM, y, width: ACROSS, height, fill });
}

/** Stars that only the night shows. */
export function stars(stage: Shape, count: number, seed: number, low = 130): void {
  for (let star = 0; star < count; star++) {
    stage.add("circle", {
      cx: FROM + chance(star + seed) * ACROSS,
      cy: chance(star + seed + 50) * low,
      r: 0.7 + chance(star + seed + 90),
      fill: paint("transparent", "#dfe4ff"),
    });
  }
}

export interface Sign {
  readonly all: Shape;
  readonly text: Shape;
}

/** A white plate with a text, such as a formula; `x` and `y` are its middle. */
export function sign(
  stage: Shape,
  {
    x,
    y,
    width,
    text = "",
    size = 17,
    isCode = true,
  }: {
    x: number;
    y: number;
    width: number;
    text?: string;
    size?: number;
    isCode?: boolean;
  },
): Sign {
  const all = stage.add("g", { transform: `translate(${x} ${y})` });
  all.add("rect", {
    x: -width / 2,
    y: -15,
    width,
    height: 30,
    fill: "#ffffff",
    stroke: INK,
    "stroke-width": 3.5,
  });
  return { all, text: words(all, 0, size * 0.35, text, size, INK, isCode) };
}

/** A centered text. */
export function words(
  stage: Shape,
  x: number,
  y: number,
  text: string,
  size: number,
  fill: string,
  isCode = false,
): Shape {
  return stage.add(
    "text",
    {
      class: isCode ? "cell-code" : "cell-value",
      x,
      y,
      "font-size": size,
      "text-anchor": "middle",
      fill,
    },
    text,
  );
}
