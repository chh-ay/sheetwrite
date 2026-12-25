// One push and the whole row falls: a formula follows from the cells it reads.
import { Creature, GREEN, INK } from "../creature.js";
import { between, hump, mix, quiver, smooth, speedUp } from "../motion.js";
import { band, CARD, MARGIN, sign } from "../scenery.js";
import { paint, type Scene } from "../stage.js";

const ROUND = 9;
const COUNT = 7;
const FLOOR = 160;
const FIRST = 62;
const GAP = 29;
const TALL = 62;
const COLORS = [
  "#ff5fa2",
  "#ff7b54",
  "#ffc93c",
  "#8fe36a",
  "#58c4dc",
  "#7f8cff",
  "#b99bff",
] as const;
const PUSH = 1.5;
const LEAN = 62;

const scene: Scene = {
  ...CARD,
  margin: MARGIN,
  still: 2.5,
  build(stage) {
    band(stage, paint("#ffe3ec", "#2a1030"));
    stage.add("circle", { cx: 300, cy: 40, r: 70, fill: paint("#ffc9da", "#3f1a48") });
    band(stage, paint("#8c5bd6", "#150818"), FLOOR, 50);
    band(stage, paint("#a77bea", "#241030"), FLOOR, 7);
    const pusher = new Creature(stage, 151);
    const stones = COLORS.map((fill) => {
      const stone = stage.add("g");
      stone.add("rect", {
        x: -13,
        y: -TALL,
        width: 13,
        height: TALL,
        fill,
        stroke: INK,
        "stroke-width": 3.5,
      });
      stone.add("circle", { cx: -6.5, cy: -TALL + 15, r: 2.6, fill: INK });
      stone.add("circle", { cx: -6.5, cy: -TALL + 30, r: 2.6, fill: INK });
      return stone;
    });
    const last = new Creature(stage, 152);
    const plate = sign(stage, { x: 60, y: 28, width: 150, text: "=SUM(B2:B8)" });

    return (time, pointer) => {
      const t = time % ROUND;
      const up = smooth(between(t, 7, 8.2));
      for (const [index, stone] of stones.entries()) {
        const at = PUSH + index * 0.13;
        const falls = speedUp(between(t, at, at + 0.42));
        const is_last = index === COUNT - 1;
        stone.set({
          transform: `translate(${FIRST + 13 + index * GAP} ${FLOOR}) rotate(${(is_last ? 58 : LEAN) * falls * (1 - smooth(between(up, index * 0.08, index * 0.08 + 0.5)))})`,
        });
      }
      const pushes = hump(between(t, PUSH - 0.35, PUSH + 0.35));
      pusher.draw(
        {
          x: 8 + pushes * 9,
          y: FLOOR + 2,
          size: 0.95,
          value: t > 1 && t < 7 ? "9" : "2",
          turn: pushes * 9,
          look: [1, 0],
          hand: { x: 47, y: -48, reach: smooth(between(t, 0.8, 1.2)) * (1 - between(t, 2, 2.4)) },
          curious: t > 4,
        },
        time,
        pointer,
      );
      const hit = PUSH + COUNT * 0.13 + 0.22;
      const shock = quiver(between(t, hit, hit + 1.2));
      last.draw(
        {
          x: 316 + shock * 5,
          y: FLOOR + 2 - hump(between(t, hit, hit + 0.45)) * 26,
          size: 1.1,
          width: 78,
          skin: GREEN,
          value: t > hit && t < 7.6 ? "35" : "28",
          squash: shock * 0.2,
          open: t < 0.9 || t > 8.4 ? 0 : 1,
          look: [t < hit + 1 ? -1 : 0, 0],
          hand: {
            x: 58,
            y: -62 + Math.sin(time * 9) * 5,
            reach: between(t, hit + 0.6, hit + 0.8) * (1 - between(t, 5.4, 5.7)),
          },
          curious: t > hit + 1.6,
        },
        time,
        pointer,
      );
      plate.all.set({
        transform: `translate(60 ${28 + mix(0, 3, hump(between(t, hit, hit + 0.3)))})`,
      });
    };
  },
};

export default scene;
