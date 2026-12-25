// What many scenes stand in front of.
import { INK } from "./creature.js";
import { chance } from "./motion.js";
import { MIDDLE, MARGIN, paint, type Pointer, type Shape } from "./stage.js";

const FROM = -MARGIN - 5;
const ACROSS = MIDDLE.width + 2 * -FROM;

/** A band over the whole width, by default the whole picture. */
export function band(stage: Shape, fill: string, y = 0, height = MIDDLE.height - y): Shape {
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

/** The same picture in units of 720 by 300, for a scene with much in it. */
export const inFineUnits = (stage: Shape): Shape =>
  stage.add("g", { transform: `translate(${-MARGIN} 0) scale(${MIDDLE.height / 300})` });

/** The reader's pointer in those units. */
export const pointerInFineUnits = (pointer: Pointer): Pointer =>
  pointer === null
    ? null
    : {
        x: ((pointer.x + MARGIN) * 300) / MIDDLE.height,
        y: (pointer.y * 300) / MIDDLE.height,
      };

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
