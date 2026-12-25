// A function is a trick: numbers go into the hat, and one comes out.
import { Creature, INK } from "../creature.js";
import { between, chance, hump, onCurve, quiver, slowDown, smooth, spring } from "../motion.js";
import { band, CARD, MARGIN, stars, words } from "../scenery.js";
import { paint, type Scene } from "../stage.js";

const EACH = 5;
const HAT = { x: 236, y: 150 };
const TRICKS = [
  { name: "SUM", put: ["3", "4", "5"], out: "12" },
  { name: "MAX", put: ["8", "2", "6"], out: "8" },
  { name: "CONCAT", put: ["A", "B", "C"], out: "ABC" },
] as const;

const scene: Scene = {
  ...CARD,
  margin: MARGIN,
  still: 3.4,
  build(stage) {
    band(stage, paint("#4a35b8", "#140d38"));
    stars(stage, 26, 33, 130);
    stage.add("ellipse", {
      cx: HAT.x - 60,
      cy: 186,
      rx: 210,
      ry: 40,
      fill: paint("#6d55e0", "#21175a"),
    });
    const back = stage.add("ellipse", {
      cx: HAT.x,
      cy: HAT.y - 54,
      rx: 42,
      ry: 10,
      fill: "#05070f",
      stroke: INK,
      "stroke-width": 4,
    });
    const result = stage.add("g");
    const glow = result.add("circle", { r: 40, cy: -14, fill: "#ffe06b" });
    const big = words(result, 0, 0, "", 38, INK);
    const numbers = [0, 1, 2].map(() => {
      const all = stage.add("g");
      all.add("rect", {
        x: -16,
        y: -16,
        width: 32,
        height: 32,
        fill: "#ffffff",
        stroke: INK,
        "stroke-width": 4,
      });
      return { all, text: words(all, 0, 7, "", 20, INK) };
    });
    const hat = stage.add("g");
    hat.add("path", {
      d: "M-42 -54Q0 -38 42 -54L34 6Q0 18 -34 6Z",
      fill: "#23273d",
      stroke: INK,
      "stroke-width": 4,
    });
    hat.add("path", { d: "M-39 -20Q0 -6 39 -20L37 -6Q0 8 -37 -6Z", fill: "#ff5fa2" });
    hat.add("path", {
      d: "M-42 -54Q-64 -58 -60 -48Q-30 -26 0 -28T60 -48Q64 -58 42 -54Q0 -38 -42 -54Z",
      fill: "#363c5c",
      stroke: INK,
      "stroke-width": 4,
      "stroke-linejoin": "round",
    });
    const name = words(hat, 0, 2, "", 16, "#ffffff", true);
    const cell = new Creature(stage, 201);
    const wand = stage.add("g");
    wand.add("path", {
      d: "M0 0L44 -20",
      stroke: INK,
      "stroke-width": 9,
      "stroke-linecap": "round",
    });
    wand.add("path", {
      d: "M34 -15.500L44 -20",
      stroke: "#ffffff",
      "stroke-width": 5,
      "stroke-linecap": "round",
    });
    const sparks = Array.from({ length: 12 }, () =>
      stage.add("path", { d: "M0 -8L2 -2L8 0L2 2L0 8L-2 2L-8 0L-2 -2Z", fill: "#ffe06b" }),
    );

    return (time, pointer) => {
      const trick = TRICKS[Math.floor(time / EACH) % TRICKS.length] ?? TRICKS[0];
      const t = time % EACH;
      name.setText(trick.name);
      for (const [index, { all, text }] of numbers.entries()) {
        const starts = 0.3 + index * 0.4;
        const way = smooth(between(t, starts, starts + 0.65));
        const at = onCurve(
          [-34 + index * 26, 72 - index * 14],
          [150, -40],
          [HAT.x, HAT.y - 40],
          way,
        );
        text.setText(trick.put[index] ?? "");
        all.set({
          opacity: way < 1 && t < 2 ? between(t, 0, 0.2) : 0,
          transform: `translate(${at.x} ${at.y}) rotate(${way * 300}) scale(${1 - way * 0.3})`,
        });
      }
      const taps = hump(between(t, 1.9, 2.5));
      const wobble = quiver(between(t, 2.25, 3.2)) * 7;
      hat.set({ transform: `translate(${HAT.x} ${HAT.y}) rotate(${wobble})` });
      back.set({ transform: `rotate(${wobble} ${HAT.x} ${HAT.y})` });
      const rises = spring(between(t, 2.5, 3.2)) * (1 - smooth(between(t, 4.5, 4.9)));
      big.setText(trick.out);
      result.set({
        opacity: rises > 0.05 ? 1 : 0,
        transform: `translate(${HAT.x} ${HAT.y - 40 - rises * 44}) scale(${Math.max(0.01, 0.4 + rises * 0.6)})`,
      });
      glow.set({ r: (trick.out.length > 2 ? 52 : 36) + Math.sin(time * 5) * 3 });
      for (const [index, spark] of sparks.entries()) {
        const way = between(t, 2.35, 3.3 + chance(index) * 0.5);
        const angle = Math.PI * (1.05 + (index / 11) * 0.9);
        const far = slowDown(way) * (70 + chance(index + 4) * 60);
        spark.set({
          opacity: way > 0 && way < 1 ? 1 - way : 0,
          transform: `translate(${HAT.x + Math.cos(angle) * far} ${HAT.y - 58 + Math.sin(angle) * far + way * way * 30}) rotate(${way * 200}) scale(${0.7 + chance(index + 8)})`,
        });
      }
      const bow = hump(between(t, 3.6, 4.3));
      const hand = { x: 48 + taps * 24, y: -58 - taps * 26 };
      const size = 1.15;
      const x = 92;
      const y = 180;
      cell.draw(
        {
          x,
          y,
          size,
          turn: bow * 14,
          squash: bow * 0.14,
          look: [t < 3.4 ? 1 : 0, t < 1.8 ? -0.5 : 0],
          hand,
          curious: t > 3.4,
        },
        time,
        pointer,
      );
      wand.set({
        transform: `translate(${x + hand.x * size} ${y + hand.y * size}) rotate(${taps * 46})`,
      });
    };
  },
};

export default scene;
