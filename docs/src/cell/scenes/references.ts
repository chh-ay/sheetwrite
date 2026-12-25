// Boats on ropes. With A1 each copy is tied to the buoy beside it; with $D$1 all copies
// hang on the one buoy that has an anchor.
import { Creature, INK } from "../creature.js";
import { between, hump, mix, quiver, slowDown, smooth } from "../motion.js";
import { band, CARD, MARGIN, sign, words } from "../scenery.js";
import { paint, type Scene, type Shape } from "../stage.js";

const ROUND = 10;
const ROWS = [78, 128, 178] as const;
const SIDES = [
  { buoy: -30, boat: 72, isFixed: false },
  { buoy: 212, boat: 346, isFixed: true },
] as const;

function buoy(stage: Shape, x: number, y: number, name: string, is_fixed: boolean): Shape {
  const all = stage.add("g", { transform: `translate(${x} ${y})` });
  all.add("ellipse", { cy: 13, rx: 26, ry: 6, fill: paint("#8fe0ea", "#1d5f7d") });
  all.add("path", {
    d: "M-22 10Q-24 -16 0 -20Q24 -16 22 10Z",
    fill: is_fixed ? "#ffc93c" : "#ff6b5e",
    stroke: INK,
    "stroke-width": 3.5,
  });
  words(all, 0, 5, name, 16.5, INK);
  return all;
}

const scene: Scene = {
  ...CARD,
  margin: MARGIN,
  still: 6.4,
  build(stage) {
    band(stage, paint("#48c1d0", "#0c3550"));
    const waves = [0, 1, 2, 3, 4].map((row) =>
      stage.add("path", {
        d: Array.from(
          { length: 11 },
          (_, index) => `M${-70 + index * 50} ${60 + row * 34}q11 -7 22 0`,
        ).join(""),
        fill: "none",
        stroke: paint("#74d6e0", "#174863"),
        "stroke-width": 3,
        "stroke-linecap": "round",
      }),
    );
    stage.add("path", {
      d: "M150 30V204",
      stroke: paint("#ffffff", "#2b6c8c"),
      "stroke-width": 3,
      "stroke-dasharray": "2 10",
      "stroke-linecap": "round",
    });
    sign(stage, { x: -4, y: 24, width: 104, text: "=A1*2" });
    sign(stage, { x: 236, y: 24, width: 124, text: "=$D$1*2" });
    const ropes = SIDES.flatMap(() =>
      ROWS.map(() =>
        stage.add("path", {
          fill: "none",
          stroke: paint("#fff3d0", "#e9d7a0"),
          "stroke-width": 4,
          "stroke-linecap": "round",
        }),
      ),
    );
    const buoys = [
      ...ROWS.map((y, row) => buoy(stage, SIDES[0].buoy, y, `A${row + 1}`, false)),
      buoy(stage, SIDES[1].buoy, ROWS[1], "D1", true),
    ];
    stage.add("path", {
      d: "M212 150V190M199 176Q201 192 212 192T225 176M205 158H219",
      fill: "none",
      stroke: paint(INK, "#cfe6ff"),
      "stroke-width": 4,
      "stroke-linecap": "round",
    });
    const boats = SIDES.flatMap((_, side) =>
      ROWS.map((__, row) => {
        const all = stage.add("g");
        const crew = new Creature(all, side * 3 + row + 61);
        all.add("path", {
          d: "M-32 -6H32L23 11H-23Z",
          fill: paint("#ffffff", "#dfe9f5"),
          stroke: INK,
          "stroke-width": 3.5,
          "stroke-linejoin": "round",
        });
        return { all, crew, side, row };
      }),
    );

    return (time, pointer) => {
      const t = time % ROUND;
      const gone = smooth(between(t, ROUND - 0.7, ROUND - 0.1));
      for (const [index, wave] of waves.entries())
        wave.set({ transform: `translate(${Math.sin(time * 0.9 + index) * 9} 0)` });
      for (const [index, one] of buoys.entries()) {
        const place =
          index < 3 ? { x: SIDES[0].buoy, y: ROWS[index] ?? 0 } : { x: SIDES[1].buoy, y: ROWS[1] };
        const tug = quiver(between(t, 1.3 + (index % 3) * 1.1, 2.4 + (index % 3) * 1.1));
        one.set({
          transform: `translate(${place.x + tug * 3} ${place.y + Math.sin(time * 1.8 + index) * 1.5}) rotate(${Math.sin(time * 1.5 + index) * 4})`,
        });
      }

      for (const [index, { all, crew, side, row }] of boats.entries()) {
        const { buoy: buoy_x, boat, isFixed: is_fixed } = SIDES[side] ?? SIDES[0];
        // Each copy leaves the boat above and sails to its own row.
        const sails = slowDown(between(t, 0.4 + row * 1.1, 1.3 + row * 1.1));
        const from = ROWS[Math.max(0, row - 1)] ?? 0;
        const y = mix(row === 0 ? ROWS[0] : from, ROWS[row] ?? 0, sails);
        const is_there = row === 0 || t > 0.4 + row * 1.1;
        const roll = Math.sin(time * 1.7 + index) * 3;
        const x = boat + (row === 0 ? 0 : hump(sails) * 26) + gone * 220;
        all.set({
          opacity: is_there ? 1 : 0,
          transform: `translate(${x} ${y + Math.sin(time * 1.9 + index) * 1.6}) rotate(${roll})`,
        });
        const target_y = is_fixed ? ROWS[1] : (ROWS[row] ?? 0);
        const throws = between(t, 1.2 + row * 1.1, 1.6 + row * 1.1);
        const held = smooth(throws) * (1 - smooth(between(t, ROUND - 1.1, ROUND - 0.8)));
        const end_x = mix(x - 32, buoy_x + 20, held);
        const end_y = mix(y - 4, target_y - 2, held);
        const slack = 9 + (1 - held) * 20 + Math.sin(time * 2 + index) * 2;
        ropes[index]?.set({
          opacity: is_there && held > 0.02 ? 1 : 0,
          d: `M${x - 30} ${y - 4}Q${(x + end_x) / 2} ${(y + end_y) / 2 + slack} ${end_x} ${end_y}`,
        });
        crew.draw(
          {
            x: 0,
            y: -5,
            size: 0.48,
            look: [-1, is_fixed ? (1 - row) * 0.7 : 0],
            hand: { x: -44, y: -20 + hump(throws) * -14, reach: held > 0.05 ? 1 : 0 },
            squash: quiver(sails) * 0.1,
            curious: t > 5 && t < 8.5,
          },
          time,
          pointer === null ? null : { x: pointer.x - x, y: pointer.y - y },
        );
      }
    };
  },
};

export default scene;
