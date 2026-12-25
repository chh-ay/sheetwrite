// The app goes together like a house: ribbon, formula bar, sheet and tabs come down from the
// crane one by one, and then the lights go on.
import { Creature, INK } from "../creature.js";
import { between, hump, mix, quiver, smooth, speedUp } from "../motion.js";
import { band, CARD, MARGIN, words } from "../scenery.js";
import { paint, type Scene, type Shape } from "../stage.js";

const ROUND = 11;
const LEFT = 40;
const WIDE = 228;
const line = { stroke: INK, "stroke-width": 4 };

interface Part {
  readonly y: number;
  readonly high: number;
  readonly name: string;
  readonly draw: (part: Shape) => void;
}

const PARTS: readonly Part[] = [
  {
    y: 164,
    high: 24,
    name: "tabs",
    draw: (part) => {
      part.add("rect", { width: WIDE, height: 24, fill: "#dfe8e2", ...line });
      part.add("rect", { x: 10, width: 58, height: 24, fill: "#3edc9b", ...line });
      part.add("rect", { x: 68, width: 58, height: 24, fill: "#ffffff", ...line });
    },
  },
  {
    y: 88,
    high: 76,
    name: "grid",
    draw: (part) => {
      part.add("rect", { width: WIDE, height: 76, fill: "#ffffff", ...line });
      part.add("path", {
        d: "M0 19H228M0 38H228M0 57H228M34 0V76M82 0V76M130 0V76M178 0V76",
        stroke: "#a9bab0",
        "stroke-width": 3,
      });
      part.add("rect", { width: 34, height: 76, fill: "#dfe8e2", ...line });
    },
  },
  {
    y: 64,
    high: 24,
    name: "formula bar",
    draw: (part) => {
      part.add("rect", { width: WIDE, height: 24, fill: "#ffffff", ...line });
      part.add("path", { d: "M50 0V24", ...line });
      words(part, 25, 18, "B3", 16, INK);
      words(part, 118, 18, "=SUM(A1:A9)", 16, INK, true);
    },
  },
  {
    y: 28,
    high: 36,
    name: "ribbon",
    draw: (part) => {
      part.add("rect", { width: WIDE, height: 36, fill: "#2fa866", ...line });
      for (const [index, fill] of [
        "#ffffff",
        "#ffc93c",
        "#ff8fa8",
        "#58c4dc",
        "#ffffff",
        "#b99bff",
      ].entries())
        part.add("rect", {
          x: 12 + index * 36,
          y: 9,
          width: 22,
          height: 18,
          fill,
          stroke: INK,
          "stroke-width": 3,
        });
    },
  },
];

const scene: Scene = {
  ...CARD,
  margin: MARGIN,
  still: 8.4,
  build(stage) {
    band(stage, paint("#ffcf70", "#1a1d3d"));
    stage.add("path", {
      d: "M-70 188V130H-40V104H-10V146H18V188ZM300 188V120H330V84H366V136H400V104H430V188Z",
      fill: paint("#ffbe48", "#262b55"),
    });
    band(stage, paint("#c9692f", "#0a0b1c"), 186, 20);
    const parts = PARTS.map(({ draw }) => {
      const part = stage.add("g");
      draw(part);
      return part;
    });
    const rope = stage.add("path", { stroke: INK, "stroke-width": 4, fill: "none" });
    const names = PARTS.map(({ name }) => words(stage, 0, 0, name, 18, paint(INK, "#ffffff")));
    const cell = new Creature(stage, 351);
    const helmet = stage.add("path", {
      d: "M-30 0Q-32 -26 0 -26T30 0ZM-38 0H40",
      fill: "#ff7b2e",
      stroke: INK,
      "stroke-width": 5,
      "stroke-linejoin": "round",
      "stroke-linecap": "round",
    });

    return (time, pointer) => {
      const t = time % ROUND;
      const leaves = speedUp(between(t, 10.1, 10.9));
      let rope_way = "";
      for (const [index, part] of parts.entries()) {
        const { y, high } = PARTS[index] ?? { y: 0, high: 0 };
        const starts = 0.3 + index * 1.5;
        const falls = smooth(between(t, starts, starts + 1));
        const swings = Math.sin(time * 5) * 5 * (1 - falls);
        const at =
          mix(-high - 40, y, falls) +
          quiver(between(t, starts + 1, starts + 1.6)) * 3 +
          leaves * 210;
        part.set({ transform: `translate(${LEFT + swings} ${at})`, opacity: t < starts ? 0 : 1 });
        const lets_go = between(t, starts + 1, starts + 1.3);
        if (t > starts && lets_go < 1)
          rope_way = `M${LEFT + WIDE / 2 + swings} ${mix(at, -60, lets_go)}V-60M${LEFT + 30 + swings} ${mix(at, -40, lets_go)}L${LEFT + WIDE / 2 + swings} ${mix(at - 28, -60, lets_go)}L${LEFT + WIDE - 30 + swings} ${mix(at, -40, lets_go)}`;
        const shown =
          between(t, starts + 0.9, starts + 1.1) * (1 - between(t, starts + 1.9, starts + 2.1));
        names[index]?.set({ x: 334, y: 62, opacity: shown });
      }
      rope.set({ d: rope_way });
      const works = t < 6.2;
      const goes = smooth(between(t, 6.6, 7.5)) * (1 - smooth(between(t, 9.6, 10.1)));
      // At the end it sits down in its own cell, B3.
      const x = mix(334, LEFT + 106, goes);
      const y = mix(192, 88 + 57, goes) - hump(goes) * (goes < 1 ? 40 : 0);
      const size = mix(1, 0.6, goes);
      const waves = works ? Math.sin(time * 5) : 0;
      cell.draw(
        {
          x,
          y,
          size,
          look: [works ? -0.8 : 0, works ? -0.7 : 0],
          hand: { x: -42, y: -52 - waves * 12, reach: works ? 1 : 0 },
          squash: quiver(between(t, 7.5, 8.3)) * 0.2,
          curious: t > 7.6,
        },
        time,
        pointer,
      );
      helmet.set({ transform: `translate(${x} ${y - 50 * size + 2}) scale(${size})` });
    };
  },
};

export default scene;
