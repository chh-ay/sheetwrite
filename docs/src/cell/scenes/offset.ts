// OFFSET is a treasure map: from the first cell so many down, so many to the right, and dig.
import { Creature, INK } from "../creature.js";
import { between, chance, clamp, hump, mix, smooth, speedUp, spring } from "../motion.js";
import { band, CARD, MARGIN, sign, words } from "../scenery.js";
import { paint, type Scene } from "../stage.js";

const ROUND = 11;
const STEP = { x: 78, y: 50 };
const FIRST = { x: -14, y: 84 };
const DOWN = 2;
const RIGHT = 3;
const GOAL = { x: FIRST.x + RIGHT * STEP.x, y: FIRST.y + DOWN * STEP.y };
const WALK = 0.62;
const STOPS = Array.from({ length: DOWN + RIGHT + 1 }, (_, step) => ({
  x: FIRST.x + Math.max(0, step - DOWN) * STEP.x,
  y: FIRST.y + Math.min(step, DOWN) * STEP.y,
}));
const ARRIVES = 1 + (DOWN + RIGHT) * WALK;

const scene: Scene = {
  ...CARD,
  margin: MARGIN,
  still: 7.4,
  build(stage) {
    band(stage, paint("#2b8f7b", "#0a2b33"));
    stage.add("path", {
      d: "M-52 8L20 13L120 6L250 12L340 7L412 12L406 70L413 140L407 197L300 193L190 199L80 193L-54 198L-49 120Z",
      fill: paint("#f6dfae", "#c9ad78"),
      stroke: paint("#b98d4b", "#6e5530"),
      "stroke-width": 4,
      "stroke-linejoin": "round",
    });
    for (let row = 0; row < 3; row++) {
      for (let column = 0; column < 5; column++) {
        stage.add("rect", {
          x: FIRST.x + column * STEP.x - 32,
          y: FIRST.y + row * STEP.y - 38,
          width: 64,
          height: 40,
          fill: "none",
          stroke: paint("#cda566", "#8a6b3f"),
          "stroke-width": 2.5,
          "stroke-dasharray": "6 6",
        });
      }
    }
    // An island, a palm and a sea monster, as every such map has.
    stage.add("path", {
      d: "M352 132q-12 -8 -20 0q8 -18 20 -12q-4 -14 -16 -14q16 -8 22 8q8 -12 18 -4q-12 2 -12 12q14 2 12 14q-8 -8 -16 -6q-2 14 2 26h-8q-4 -14 -2 -24Z",
      fill: paint("#7a9b4e", "#4d6437"),
    });
    const trail = Array.from({ length: (DOWN + RIGHT) * 4 }, () =>
      stage.add("rect", { width: 7, height: 4, rx: 2, fill: "#c0392b" }),
    );
    words(stage, FIRST.x, FIRST.y - 12, "A1", 17, paint("#8a5a34", "#4b3520"));
    const cross = stage.add("path", {
      d: "M-13 -13L13 13M13 -13L-13 13",
      stroke: "#c0392b",
      "stroke-width": 7,
      "stroke-linecap": "round",
    });
    const hole = stage.add("ellipse", { rx: 0, ry: 10, fill: "#5a3a1f" });
    const chest = stage.add("g");
    const lid = chest.add("path", {
      d: "M-26 -20Q-26 -38 0 -38T26 -20Z",
      fill: "#b5651d",
      stroke: INK,
      "stroke-width": 4,
    });
    const prize = words(chest, 0, -24, "42", 25, INK);
    chest.add("rect", {
      x: -26,
      y: -20,
      width: 52,
      height: 24,
      fill: "#8e4a12",
      stroke: INK,
      "stroke-width": 4,
    });
    chest.add("rect", {
      x: -5,
      y: -23,
      width: 10,
      height: 11,
      fill: "#ffc93c",
      stroke: INK,
      "stroke-width": 2.5,
    });
    const dirt = Array.from({ length: 10 }, () => stage.add("circle", { fill: "#8a5a2b" }));
    const cell = new Creature(stage, 71);
    sign(stage, { x: 248, y: 27, width: 178, text: "=OFFSET(A1,2,3)" });

    return (time, pointer) => {
      const t = time % ROUND;
      const fade = smooth(between(t, ROUND - 0.6, ROUND - 0.05));
      const walked = clamp((t - 1) / WALK, 0, DOWN + RIGHT);
      const stop = Math.min(DOWN + RIGHT - 1, Math.floor(walked));
      const share = walked - stop;
      const from = STOPS[stop] ?? FIRST;
      const to = STOPS[stop + 1] ?? GOAL;
      const jump = smooth(clamp(share));
      const is_walking = t > 1 && t < ARRIVES;
      const digs = t > ARRIVES + 0.25 && t < ARRIVES + 1.75;
      const aside = smooth(between(t, ARRIVES, ARRIVES + 0.25));

      for (const [index, mark] of trail.entries()) {
        const at = (index + 0.5) / 4;
        const step = Math.floor(at);
        const a = STOPS[step] ?? FIRST;
        const b = STOPS[step + 1] ?? GOAL;
        const is_down = step < DOWN;
        mark.set({
          opacity: at > 0.3 && at < walked - 0.15 ? 1 - fade : 0,
          transform: `translate(${mix(a.x, b.x, at - step)} ${mix(a.y, b.y, at - step) - 17}) rotate(${is_down ? 90 : 0}) translate(-3 -2)`,
        });
      }
      const x = mix(from.x, to.x, jump) - aside * 54;
      const y = mix(from.y, to.y, jump);
      const scoop = digs ? Math.sin((t - ARRIVES) * 12) : 0;
      const found = spring(between(t, ARRIVES + 1.8, ARRIVES + 2.5));
      const opened = spring(between(t, ARRIVES + 2.4, ARRIVES + 3));
      const joy =
        t > ARRIVES + 2.9 && t < ARRIVES + 4.3 ? Math.abs(Math.sin((t - ARRIVES) * 6)) : 0;

      cross.set({
        transform: `translate(${GOAL.x} ${GOAL.y - 18}) scale(${1 + Math.sin(time * 4) * 0.05})`,
        opacity: t < ARRIVES + 0.5 || fade > 0.5 ? 1 : 0,
      });
      hole.set({
        cx: GOAL.x,
        cy: GOAL.y - 4,
        rx: 34 * smooth(between(t, ARRIVES + 0.3, ARRIVES + 1.5)) * (1 - fade),
      });
      chest.set({
        opacity: found > 0.02 ? 1 - fade : 0,
        transform: `translate(${GOAL.x} ${GOAL.y - 4 - found * 6}) scale(${Math.max(0.01, found)})`,
      });
      lid.set({ transform: `translate(${opened * 4} ${opened * -34}) rotate(${opened * 9})` });
      prize.set({ y: -6 - opened * 24, opacity: opened > 0.1 ? 1 : 0 });
      for (const [index, clod] of dirt.entries()) {
        const beat = (t - ARRIVES) * 1.9 + index / dirt.length;
        const way = beat % 1;
        clod.set({
          opacity: digs ? 1 : 0,
          cx: GOAL.x + (chance(index) - 0.2) * 74 * way,
          cy: GOAL.y - 10 - hump(way) * (22 + chance(index + 5) * 26),
          r: 2.5 + chance(index + 9) * 3,
        });
      }
      cell.draw(
        {
          x,
          y: y - (is_walking ? hump(share) * 17 : 0) - joy * 14,
          size: 0.76,
          opacity: 1 - speedUp(fade),
          squash: is_walking ? -hump(share) * 0.12 : digs ? scoop * 0.08 : 0,
          turn: is_walking ? hump(share) * 6 : 0,
          look: t < 1 ? [0.9, 0.5] : aside > 0 ? [1, 0.5] : [stop < DOWN ? 0.1 : 0.9, 0.7],
          hand: {
            x: joy > 0 ? -50 : 62 + scoop * 8,
            y: -6 - Math.max(0, scoop) * 24 - joy * 40,
            turn: scoop * 40,
            reach: digs || joy > 0 ? 1 : 0,
          },
          curious: t > ARRIVES + 4.3 || t < 0.8,
        },
        time,
        pointer,
      );
    };
  },
};

export default scene;
