// Rules dress a cell one after another. What the first has put on stays on; the second adds
// only what is still free.
import { Creature, INK } from "../creature.js";
import { between, hump, mix, quiver, smooth, speedUp } from "../motion.js";
import { band, CARD, MARGIN, words } from "../scenery.js";
import { paint, type Scene, type Shape } from "../stage.js";

const ROUND = 10;
const FLOOR = 158;
const line = {
  stroke: INK,
  "stroke-width": 4,
  "stroke-linejoin": "round",
  "stroke-linecap": "round",
};

function top_hat(stage: Shape, fill: string): Shape {
  const hat = stage.add("g");
  hat.add("path", { d: "M-24 0V-38H24V0Z", fill, ...line });
  hat.add("path", { d: "M-24 -10H24", stroke: "#ffffff", "stroke-width": 7 });
  hat.add("path", { d: "M-40 0H40", ...line, "stroke-width": 9 });
  return hat;
}

const scene: Scene = {
  ...CARD,
  margin: MARGIN,
  still: 6.9,
  build(stage) {
    band(stage, paint("#e9dcff", "#221540"));
    for (let fold = 0; fold < 12; fold++)
      stage.add("path", {
        d: `M${-50 + fold * 42} 0V${FLOOR}`,
        stroke: paint("#ddcbfd", "#2b1b50"),
        "stroke-width": 9,
      });
    band(stage, paint("#7b4fc9", "#0f0822"), FLOOR, 50);
    stage.add("ellipse", {
      cx: 180,
      cy: FLOOR + 14,
      rx: 92,
      ry: 17,
      fill: paint("#c9a8ff", "#3a2570"),
      stroke: INK,
      "stroke-width": 4,
    });
    const cell = new Creature(stage, 301);
    const scarf = stage.add("g");
    scarf.add("path", {
      d: "M-54 -13Q0 3 54 -13V4Q0 20 -54 4ZM22 6L34 34L50 28L40 3Z",
      fill: "#58c4dc",
      ...line,
    });
    scarf.add("path", { d: "M-32 -6V11M-10 -3V13M12 -3V13", stroke: "#ffffff", "stroke-width": 6 });
    const red = top_hat(stage, "#ff5a4a");
    const blue = top_hat(stage, "#58c4dc");
    const first = new Creature(stage, 302);
    const second = new Creature(stage, 303);
    words(stage, -4, FLOOR + 34, "rule 1", 19, "#ffffff");
    words(stage, 364, FLOOR + 34, "rule 2", 19, "#ffffff");

    return (time, pointer) => {
      const t = time % ROUND;
      const y = FLOOR + 14;
      const size = 1.4;
      const off = speedUp(between(t, 9, 9.8));
      const gives = smooth(between(t, 0.8, 1.7));
      const tries = smooth(between(t, 2.7, 3.5));
      const bounce = between(t, 3.5, 4.5);
      const wraps = smooth(between(t, 5, 5.9));
      const squash =
        (quiver(between(t, 1.7, 2.5)) +
          quiver(between(t, 3.5, 4.3)) +
          quiver(between(t, 5.9, 6.6))) *
        0.13;
      const head = y - 50 * size * (1 - squash);
      const joy = t > 6.5 && t < 8.6 ? Math.sin(time * 5) : 0;
      red.set({
        transform: `translate(${mix(30, 180, gives) - off * 60} ${mix(92, head, gives) - hump(gives) * 34 - off * 130}) rotate(${(1 - gives) * -40 + joy * 5 - off * 90})`,
      });
      blue.set({
        opacity: t < 4.5 || t > 9.4 ? 1 : 0,
        transform: `translate(${mix(330, 190, tries) + bounce * 130} ${mix(92, head - 44, tries) - hump(tries) * 20 - hump(bounce) * 34 + bounce * 150}) rotate(${(1 - tries) * 30 + bounce * 300})`,
      });
      scarf.set({
        opacity: wraps > 0 ? 1 - off : 0,
        transform: `translate(${mix(330, 180, wraps)} ${mix(96, y - 14, wraps) - hump(wraps) * 30}) rotate(${(1 - wraps) * 40})`,
      });
      cell.draw(
        {
          x: 180,
          y,
          size,
          squash,
          turn: joy * 4,
          look: [t < 2.4 ? -0.8 : t < 6 ? 0.9 : 0, t < 4 ? -0.5 : 0.2],
          curious: t > 6.4 && t < 8.8,
        },
        time,
        pointer,
      );
      first.draw(
        {
          x: -4,
          y: FLOOR + 6,
          size: 0.98,
          skin: "#ff8f82",
          look: [1, -0.2],
          hand: {
            x: 38,
            y: -52,
            reach: 1 - smooth(between(t, 1.2, 2)) + smooth(between(t, 9.2, 9.8)),
          },
        },
        time,
      );
      second.draw(
        {
          x: 364,
          y: FLOOR + 6,
          size: 0.98,
          skin: "#8edbec",
          look: [-1, -0.2],
          lid: bounce > 0.2 && t < 5 ? 0.5 : 0,
          hand: {
            x: -38,
            y: -52,
            reach: t < 5.6 ? 1 : 1 - between(t, 5.6, 6) + between(t, 9.2, 9.8),
          },
          squash: hump(between(t, 6, 6.5)) * -0.1,
        },
        time,
      );
    };
  },
};

export default scene;
