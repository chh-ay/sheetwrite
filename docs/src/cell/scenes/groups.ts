// Cells of three colors fall on a heap each, the heaps are columns, and a column is a sum.
import { Creature } from "../creature.js";
import { between, hump, mix, quiver, smooth, speedUp } from "../motion.js";
import { band, CARD, MARGIN, sign, words } from "../scenery.js";
import { paint, type Scene } from "../stage.js";

const ROUND = 11;
const GROUPS = [
  { name: "East", skin: "#ff7b54", x: 68 },
  { name: "North", skin: "#58c4dc", x: 180 },
  { name: "South", skin: "#ffc93c", x: 292 },
] as const;
/** The group of each cell, in the order of the list. */
const LIST = [1, 0, 2, 1, 1, 0, 1] as const;
const EACH = 10;
const FLOOR = 170;
const HIGH = 27;

const scene: Scene = {
  ...CARD,
  margin: MARGIN,
  still: 7.4,
  build(stage) {
    band(stage, paint("#dff6e6", "#0f2a24"));
    for (const y of [62, 89, 116, 143])
      stage.add("path", {
        d: `M-70 ${y}H430`,
        stroke: paint("#bfe8cd", "#1b4238"),
        "stroke-width": 2.5,
      });
    band(stage, paint("#2e8b67", "#071713"), FLOOR, 40);
    for (const { name, x } of GROUPS) words(stage, x, FLOOR + 23, name, 19, "#ffffff");
    const sums = GROUPS.map(({ x }) =>
      sign(stage, { x, y: 0, width: 58, size: 19, isCode: false }),
    );
    const cells = LIST.map((_, index) => new Creature(stage, 141 + index));

    return (time, pointer) => {
      const t = time % ROUND;
      const leaves = speedUp(between(t, 9.8, 10.8));
      const heaps = [0, 0, 0];
      for (const [index, cell] of cells.entries()) {
        const group = LIST[index] ?? 0;
        const { x: goal, skin } = GROUPS[group] ?? GROUPS[0];
        const level = heaps[group] ?? 0;
        const starts = 0.3 + index * 0.62;
        const falls = speedUp(between(t, starts, starts + 0.6));
        const slides = smooth(between(t, starts, starts + 0.5));
        const landed = starts + 0.6;
        if (t > landed) heaps[group] = level + 1;
        const bounce = quiver(between(t, landed, landed + 0.8));
        const joy = t > 6 && t < 9 ? hump(((t * 1.6 + group * 0.33) % 1) * 2) * 5 : 0;
        cell.draw(
          {
            x: mix(180, goal, slides) + leaves * (group - 1) * 40,
            y: mix(-6, FLOOR - 2 - level * HIGH, falls) - joy * (level + 1) * 0.5 + leaves * 140,
            size: 0.62,
            width: 118,
            height: 42,
            outline: 6,
            skin,
            turn: (1 - falls) * (group - 1) * 40,
            squash: bounce * 0.3,
            look: falls < 1 ? [0, 1] : [0, 0],
            opacity: t > starts ? 1 : 0,
            curious: t > 6,
          },
          time,
          pointer,
        );
      }
      for (const [group, { all, text }] of sums.entries()) {
        const count = heaps[group] ?? 0;
        const pops = between(t, 5.2 + group * 0.25, 5.6 + group * 0.25);
        all.set({
          opacity: pops * (1 - leaves),
          transform: `translate(${GROUPS[group]?.x ?? 0} ${FLOOR - 25 - count * HIGH - hump(pops) * 10})`,
        });
        text.setText(String(count * EACH));
      }
    };
  },
};

export default scene;
