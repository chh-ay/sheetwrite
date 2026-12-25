// Whatever the day asks for, there is a hat: a chart, a filter, a brush, a lock.
import { Creature, INK } from "../creature.js";
import { between, hump, quiver, slowDown, speedUp } from "../motion.js";
import { band, CARD, MARGIN } from "../scenery.js";
import { paint, type Scene, type Shape } from "../stage.js";

const EACH = 2.4;
const FLOOR = 168;

const line = {
  stroke: INK,
  "stroke-width": 4,
  "stroke-linejoin": "round",
  "stroke-linecap": "round",
};
/** Each hat stands on 0 0. */
const HATS: readonly ((hat: Shape) => void)[] = [
  (hat) => {
    for (const [index, high] of [18, 34, 26, 44].entries())
      hat.add("rect", {
        x: -36 + index * 18,
        y: -high - 6,
        width: 18,
        height: high,
        fill: ["#ff5fa2", "#ffc93c", "#58c4dc", "#ff7b54"][index] ?? "",
        ...line,
      });
    hat.add("rect", { x: -48, y: -7, width: 96, height: 9, fill: "#ffffff", ...line });
  },
  (hat) => {
    hat.add("path", { d: "M-9 2V-20L-40 -52H40L9 -20V2Z", fill: "#ffc93c", ...line });
    hat.add("ellipse", { cy: -52, rx: 40, ry: 8, fill: "#ffe39a", ...line });
  },
  (hat) => {
    hat.add("path", {
      d: "M-42 0Q-54 -30 -8 -34Q46 -36 44 -8Q42 2 20 0Z",
      fill: "#ff5a4a",
      ...line,
    });
    hat.add("path", { d: "M2 -34L8 -46", ...line, "stroke-width": 7 });
    hat.add("path", { d: "M30 -26L58 -58", ...line, stroke: "#b5651d", "stroke-width": 7 });
    hat.add("path", { d: "M54 -54Q56 -70 70 -72Q70 -56 58 -50Z", fill: "#58c4dc", ...line });
  },
  (hat) => {
    hat.add("path", {
      d: "M-20 -30V-44Q-20 -62 0 -62T20 -44V-30",
      fill: "none",
      ...line,
      "stroke-width": 9,
    });
    hat.add("rect", { x: -34, y: -34, width: 68, height: 35, fill: "#8fa3ff", ...line });
    hat.add("path", { d: "M0 -22V-12", ...line, "stroke-width": 8 });
  },
];

const scene: Scene = {
  ...CARD,
  margin: MARGIN,
  still: 1.4,
  build(stage) {
    band(stage, paint("#8be0c8", "#0c2f33"));
    for (let ray = 0; ray < 12; ray++)
      stage.add("path", {
        d: "M0 0L-34 -330H34Z",
        fill: paint("#a4ead7", "#113c41"),
        transform: `translate(180 130) rotate(${ray * 30})`,
      });
    band(stage, paint("#22826f", "#05181b"), FLOOR, 40);
    const shadow = stage.add("ellipse", {
      cx: 180,
      cy: FLOOR + 4,
      ry: 7,
      fill: paint("#17614f", "#020c0e"),
    });
    const cell = new Creature(stage, 161);
    const hats = HATS.map((draw) => {
      const hat = stage.add("g");
      draw(hat);
      return hat;
    });

    return (time, pointer) => {
      const now = Math.floor(time / EACH) % HATS.length;
      const t = time % EACH;
      const lands = 0.5;
      const squash = quiver(between(t, lands, lands + 1)) * 0.22;
      const throws = between(t, 1.95, EACH);
      const size = 1.45;
      const top = FLOOR + 4 - 50 * size * (1 - squash);
      for (const [index, hat] of hats.entries()) {
        if (index !== now) {
          hat.set({ opacity: 0 });
          continue;
        }
        const falls = speedUp(between(t, 0, lands));
        const gone = slowDown(throws);
        const side = index % 2 === 0 ? 1 : -1;
        hat.set({
          opacity: 1,
          transform: `translate(${180 + gone * 270 * side} ${top - (1 - falls) * 150 - hump(throws) * 60 + throws * 40}) rotate(${gone * 220 * side + squash * 14})`,
        });
      }
      const side = now % 2 === 0 ? 1 : -1;
      cell.draw(
        {
          x: 180,
          y: FLOOR + 4,
          size,
          squash,
          look: [throws > 0 ? side : 0, t < lands || throws > 0 ? -1 : 0],
          hand: {
            x: 40 * side + throws * 20 * side,
            y: -50 - hump(throws) * 14,
            reach: hump(between(t, 1.7, EACH)),
          },
          curious: t > 0.8 && t < 1.8,
        },
        time,
        pointer,
      );
      shadow.set({ rx: 62 * (1 + squash) });
    };
  },
};

export default scene;
