// Paste Special, Add: the copied numbers jump into the cells and are added; a blank leaves its
// cell as it is.
import { Creature, INK } from "../creature.js";
import { between, hump, mix, quiver, speedUp } from "../motion.js";
import { band, CARD, MARGIN, sign, words } from "../scenery.js";
import { paint, type Scene } from "../stage.js";

const ROUND = 8.5;
const FLOOR = 164;
const PAIRS = [
  { x: 54, add: "5", sum: "25", skin: "#ff8fa8" },
  { x: 180, add: "10", sum: "30", skin: "#ffc93c" },
  { x: 306, add: "", sum: "20", skin: "#dbe2f2" },
] as const;

const scene: Scene = {
  ...CARD,
  margin: MARGIN,
  still: 0.9,
  build(stage) {
    band(stage, paint("#bdf0df", "#0d2b30"));
    for (const { x } of PAIRS)
      stage.add("rect", {
        x: x - 46,
        y: 0,
        width: 92,
        height: FLOOR,
        fill: paint("#cff7ea", "#12383e"),
      });
    band(stage, paint("#1f8a72", "#04161a"), FLOOR, 40);
    const bases = PAIRS.map((_, index) => new Creature(stage, 321 + index));
    const pluses = PAIRS.map(({ x }) => words(stage, x, 0, "+", 34, paint("#0b6b55", "#7fe6c8")));
    const board = stage.add("path", { d: "M-70 52H430", stroke: INK, "stroke-width": 9 });
    const plank = stage.add("path", { d: "M-70 52H430", stroke: "#d99058", "stroke-width": 4 });
    const jumpers = PAIRS.map((_, index) => new Creature(stage, 325 + index));
    sign(stage, { x: 180, y: 188, width: 152, text: "Operation: Add", size: 17, isCode: false });

    return (time, pointer) => {
      const t = time % ROUND;
      const shake = quiver(between(t, 1.2, 1.8)) * 2;
      for (const one of [board, plank]) one.set({ transform: `translate(0 ${shake})` });
      for (const [index, { x, add, sum, skin }] of PAIRS.entries()) {
        const starts = 1.4 + index * 0.9;
        const falls = speedUp(between(t, starts, starts + 0.55));
        const lands = starts + 0.55;
        const is_blank = add === "";
        const sinks = is_blank ? 0 : between(t, lands, lands + 0.25);
        const hit = quiver(between(t, lands, lands + 0.9));
        const has_sum = t > lands + 0.1 && t < ROUND - 0.4;
        bases[index]?.draw(
          {
            x,
            y:
              FLOOR +
              4 -
              (has_sum && !is_blank ? hump(between(t, lands + 0.3, lands + 0.7)) * 16 : 0),
            size:
              1.05 +
              (is_blank
                ? 0
                : between(t, lands, lands + 0.2) *
                  0.08 *
                  (1 - between(t, ROUND - 0.5, ROUND - 0.2))),
            value: has_sum ? sum : "20",
            squash: hit * (is_blank ? 0.07 : 0.26),
            look: [0, falls < 1 && t < lands ? -1 : 0],
            curious: t > 5,
          },
          time,
          pointer,
        );
        // The blank bounces off and rolls away.
        const rolls = is_blank ? between(t, lands, lands + 1) : 0;
        const returns = between(t, ROUND - 0.7, ROUND - 0.1);
        const is_back = t > ROUND - 0.7;
        jumpers[index]?.draw(
          {
            x: x + (is_back ? 0 : rolls * 116),
            y: is_back
              ? mix(-20, 49, returns)
              : mix(49, 98, falls) +
                sinks * 30 -
                hump(rolls) * 44 +
                rolls * 70 +
                (t < starts ? shake : 0),
            size: 0.72 * (is_back ? 1 : 1 - sinks),
            turn: rolls * 260,
            skin,
            value: add,
            look: [0, t > starts - 0.5 && t < lands ? 1 : 0],
            squash: hump(between(t, starts - 0.35, starts)) * 0.25,
            opacity: sinks >= 1 && !is_back ? 0 : 1,
            open: is_blank && t < starts - 0.5 ? 0 : 1,
          },
          time,
        );
        const up = between(t, lands, lands + 0.9);
        pluses[index]?.set({
          x: x + 44,
          y: 96 - up * 26,
          opacity: is_blank || up === 0 ? 0 : 1 - up,
        });
      }
    };
  },
};

export default scene;
