// The hand pulls a folded chain of paper dolls apart, and the series goes on by itself.
import { Creature, GREEN, INK } from "../creature.js";
import { between, hump, mix, quiver, smooth, speedUp, spring } from "../motion.js";
import { band, CARD, MARGIN } from "../scenery.js";
import { paint, type Scene } from "../stage.js";

const ROUND = 9.5;
const TABLE = 150;
const START = -8;
const APART = 84;
const NUMBERS = ["10", "20", "30", "40", "50"] as const;
const PAPER = "#fff6d9";

const scene: Scene = {
  ...CARD,
  margin: MARGIN,
  still: 4.4,
  build(stage) {
    band(stage, paint("#ffb3c7", "#3a1740"));
    for (let row = 0; row < 5; row++) {
      for (let column = 0; column < 14; column++) {
        stage.add("circle", {
          cx: -58 + column * 38 + (row % 2) * 19,
          cy: 14 + row * 32,
          r: 5,
          fill: paint("#ffc4d4", "#451d4c"),
        });
      }
    }
    band(stage, paint("#e2557f", "#230c28"), TABLE, 60);
    band(stage, paint("#c93f6b", "#2f1236"), TABLE, 7);
    const arms = stage.add("path", {
      fill: "none",
      stroke: INK,
      "stroke-width": 5,
      "stroke-linecap": "round",
    });
    // From the last to the first, so the folded chain lies behind the cell.
    const dolls = NUMBERS.map((_, index) => index)
      .reverse()
      .map((index) => {
        const holder = stage.add("g");
        return { index, holder, doll: new Creature(holder, 51 + index) };
      });
    const hand = stage.add("rect", {
      x: -10,
      y: -10,
      width: 20,
      height: 20,
      fill: INK,
      stroke: GREEN,
      "stroke-width": 4,
    });

    return (time, pointer) => {
      const t = time % ROUND;
      const pulled = smooth(between(t, 0.9, 2.6));
      const folded = speedUp(between(t, 8, 8.6));
      const open = pulled * (1 - folded);
      // The first two are there from the start: they say how the series goes.
      const place_of = (index: number): number =>
        START + Math.min(index, 1) * APART + Math.max(0, index - 1) * mix(7, APART, open);

      let line = "";
      for (const { index, holder, doll } of dolls) {
        const is_paper = index > 1;
        const share = is_paper ? mix(0.1, 1, open) : 1;
        const fold = is_paper ? (1 - open) * (index % 2 === 0 ? 16 : -16) : 0;
        const wakes = 2.8 + (index - 2) * 0.32;
        const alive = is_paper ? between(t, wakes, wakes + 0.4) * (t < 8 ? 1 : 0) : 1;
        const hop = is_paper
          ? hump(between(t, wakes, wakes + 0.4))
          : hump(between(t, 5.2 + index * 0.15, 5.6 + index * 0.15));
        const dance = t > 5.8 && t < 7.6 ? Math.abs(Math.sin(time * 6 + index * 0.9)) * 9 : 0;
        const x = place_of(index);
        const y = TABLE + 4 - hop * 20 - dance;
        holder.set({ transform: `translate(${x} ${y}) skewY(${fold}) scale(${share} 1)` });
        doll.draw(
          {
            x: 0,
            y: 0,
            size: 0.98,
            skin: alive > 0.4 || !is_paper ? GREEN : PAPER,
            value: alive > 0.4 || !is_paper ? (NUMBERS[index] ?? "") : "",
            open: is_paper ? alive : 1,
            squash: is_paper ? quiver(alive) * 0.2 : 0,
            look: t < 2.8 && !is_paper ? [pulled > 0 ? 1 : 0.4, 0] : [0, 0],
            curious: t > 4 && t < 7.8,
          },
          time,
          pointer,
        );
        if (index > 0)
          line = `M${place_of(index - 1) + 34 * (index > 2 ? open : 1)} ${TABLE - 26 - dance}L${x - 34 * share} ${TABLE - 26 - dance}${line}`;
      }
      arms.set({ d: line });

      const last = place_of(NUMBERS.length - 1);
      const leaves = smooth(between(t, 2.7, 3.1));
      const returns = spring(between(t, 8.7, 9.3));
      hand.set({
        opacity: leaves < 1 || t > 8.7 ? 1 : 0,
        transform: `translate(${last + mix(12, 36, open)} ${TABLE + 2 - leaves * 6}) rotate(${Math.sin(time * 20) * 6 * hump(pulled)}) scale(${t > 8.7 ? returns : 1 - leaves})`,
      });
    };
  },
};

export default scene;
