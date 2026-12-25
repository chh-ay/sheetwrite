// So fast that its own hand has to hurry after it.
import { Creature, INK } from "../creature.js";
import { between, chance, hump, mix, smooth, speedUp } from "../motion.js";
import { band, CARD, MARGIN } from "../scenery.js";
import { paint, type Scene } from "../stage.js";

const ROUND = 7;
const FLOOR = 164;

const scene: Scene = {
  ...CARD,
  margin: MARGIN,
  still: 3.2,
  build(stage) {
    band(stage, paint("#ff9e5e", "#2b1038"));
    stage.add("circle", { cx: 262, cy: 96, r: 62, fill: paint("#ffd98a", "#ff6f91") });
    const far = [0, 1, 2, 3].map(() =>
      stage.add("path", {
        d: "M0 130L40 74L72 104L104 62L170 130Z",
        fill: paint("#ef7a4b", "#451a55"),
      }),
    );
    band(stage, paint("#a83a5b", "#170822"), 128, 80);
    const poles = Array.from({ length: 7 }, () =>
      stage.add("path", {
        d: "M0 150V96M0 104H16",
        stroke: INK,
        "stroke-width": 5,
        "stroke-linecap": "round",
      }),
    );
    band(stage, paint("#7b2747", "#0d0415"), FLOOR, 50);
    const dashes = Array.from({ length: 8 }, () =>
      stage.add("rect", { y: 182, height: 6, rx: 3, fill: "#ffc93c" }),
    );
    const winds = Array.from({ length: 7 }, () =>
      stage.add("rect", { height: 4, rx: 2, fill: "#ffffff" }),
    );
    const dust = Array.from({ length: 8 }, () =>
      stage.add("circle", { fill: paint("#ffcfa3", "#7a5a94") }),
    );
    const cell = new Creature(stage, 211);

    return (time, pointer) => {
      const t = time % ROUND;
      const speed = smooth(between(t, 0.9, 2.2)) * (1 - smooth(between(t, 5.2, 5.8)));
      // How far the ground has gone by, without a jump where the round ends.
      const before =
        t < 0.9
          ? 0
          : t < 2.2
            ? speedUp(between(t, 0.9, 2.2)) * 420
            : t < 5.2
              ? 420 + (t - 2.2) * 900
              : 3120 + smooth(between(t, 5.2, 5.8)) * 300;
      const round = Math.floor(time / ROUND) * 3420;
      const gone = before + round;
      const loop = (at: number, width: number) => ((at % width) + width) % width;
      for (const [index, one] of far.entries())
        one.set({ transform: `translate(${loop(index * 170 - gone * 0.06, 680) - 240} 0)` });
      for (const [index, pole] of poles.entries())
        pole.set({ transform: `translate(${loop(index * 90 - gone * 0.55, 630) - 120} 0)` });
      for (const [index, dash] of dashes.entries())
        dash.set({ x: loop(index * 76 - gone, 608) - 130, width: 34 + speed * 26 });
      const ready = hump(between(t, 0.3, 1));
      const brake = hump(between(t, 5.1, 6));
      const x = 150 + speed * 46 - ready * 14 + brake * 34;
      const run = speed > 0.05 ? Math.abs(Math.sin(time * 17)) : 0;
      const y = FLOOR + 5 - run * 9 * speed;
      for (const [index, wind] of winds.entries()) {
        const at = loop(-gone * 1.6 + index * 137, 520) - 90;
        wind.set({
          x: at,
          y: 24 + chance(index + 3) * 112,
          width: 26 + speed * 70,
          opacity: speed * 0.7,
        });
      }
      for (const [index, puff] of dust.entries()) {
        const way = (time * 2.2 + index / 8) % 1;
        puff.set({
          cx: x - 40 - way * 110,
          cy: FLOOR + 2 - way * 26 * chance(index),
          r: 3 + way * 10,
          opacity: Math.max(speed, brake) * (1 - way),
        });
      }
      const tired = smooth(between(t, 5.7, 6.1)) * (1 - between(t, 6.6, 7));
      cell.draw(
        {
          x,
          y,
          size: 1.25,
          lean: speed * 17 - ready * 14 - brake * 20,
          squash: ready * 0.22 - speed * 0.05 + tired * Math.sin(time * 16) * 0.05,
          look: [speed > 0.2 ? 1 : 0, 0],
          hand: {
            x: mix(-10, -98, speed) + Math.sin(time * 14) * 9 * speed,
            y: mix(-6, -20, speed) + Math.cos(time * 21) * 13 * speed,
            turn: time * 320 * speed,
            reach: speed,
          },
          curious: t < 0.3 || t > 6.2,
        },
        time,
        pointer,
      );
    };
  },
};

export default scene;
