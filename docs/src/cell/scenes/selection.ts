// A dance floor. The cell jumps, and the floor lights up as a cell, a range, two ranges, a
// column and a row.
import { Creature, INK } from "../creature.js";
import { between, hump, mix, smooth } from "../motion.js";
import { band, CARD, MARGIN, sign, words } from "../scenery.js";
import { paint, type Scene } from "../stage.js";

const BEAT = 2;
const TILE = { width: 58, height: 32 };
const LEFT = 36;
const TOP = 66;
const LETTERS = ["A", "B", "C", "D", "E"] as const;
const DANCES = [
  { name: "B2", on: [1, 1], lit: (x: number, y: number) => x === 1 && y === 1 },
  {
    name: "B2:D3",
    on: [1, 1],
    lit: (x: number, y: number) => x > 0 && x < 4 && (y === 1 || y === 2),
  },
  {
    name: "A1:B2, E3:E4",
    on: [4, 2],
    lit: (x: number, y: number) => (x < 2 && y < 2) || (x === 4 && y > 1),
  },
  { name: "C:C", on: [2, 0], lit: (x: number) => x === 2 },
  { name: "3:3", on: [0, 2], lit: (_: number, y: number) => y === 2 },
] as const;

const scene: Scene = {
  ...CARD,
  margin: MARGIN,
  still: BEAT + 1.2,
  build(stage) {
    band(stage, paint("#5b2a86", "#170a2b"));
    const rays = [0, 1, 2, 3].map((index) =>
      stage.add("path", {
        d: "M0 0L-26 230H26Z",
        fill: ["#ff5fa233", "#ffd84d33", "#58c4dc33", "#3edc9b33"][index] ?? "",
      }),
    );
    const ball = stage.add("g");
    ball.add("circle", { r: 17, fill: "#e8e4ff", stroke: INK, "stroke-width": 3.5 });
    ball.add("path", {
      d: "M-16 -5H16M-16 6H16M-6 -16V16M6 -16V16",
      stroke: "#9d93d9",
      "stroke-width": 2,
    });
    const glints = [0, 1].map(() =>
      ball.add("rect", { y: -4, width: 9, height: 9, fill: "#ffffff" }),
    );
    for (const [index, letter] of LETTERS.entries())
      words(stage, LEFT + (index + 0.5) * TILE.width, TOP - 7, letter, 15, "#e5d4ff");
    const tiles = [0, 1, 2, 3].flatMap((y) => {
      words(stage, LEFT - 14, TOP + (y + 0.68) * TILE.height, String(y + 1), 15, "#e5d4ff");
      return LETTERS.map((_, x) => ({
        x,
        y,
        tile: stage.add("rect", {
          x: LEFT + x * TILE.width + 1.5,
          y: TOP + y * TILE.height + 1.5,
          width: TILE.width - 3,
          height: TILE.height - 3,
        }),
      }));
    });
    const plate = sign(stage, { x: 84, y: 24, width: 144 });
    const cell = new Creature(stage, 91);

    return (time, pointer) => {
      const beat = Math.floor(time / BEAT) % DANCES.length;
      const t = time % BEAT;
      const dance = DANCES[beat] ?? DANCES[0];
      const before = DANCES[(beat + DANCES.length - 1) % DANCES.length] ?? DANCES[0];
      const way = smooth(between(t, 0, 0.5));
      const has_landed = t > 0.42;
      const shown = has_landed ? dance : before;
      const middle = (on: readonly [number, number]) => ({
        x: LEFT + (on[0] + 0.5) * TILE.width,
        y: TOP + (on[1] + 0.8) * TILE.height,
      });
      const from = middle(before.on);
      const to = middle(dance.on);
      for (const { x, y, tile } of tiles) {
        const wave = Math.abs(x - dance.on[0]) + Math.abs(y - dance.on[1]);
        const is_lit = shown.lit(x, y) && (!has_landed || t > 0.42 + wave * 0.06);
        tile.set({
          fill: is_lit
            ? Math.floor(time * 4 + x + y) % 2 === 0
              ? "#ffe06b"
              : "#ffc93c"
            : (x + y) % 2 === 0
              ? paint("#7d49b0", "#2f1a52")
              : paint("#723fa4", "#291547"),
        });
      }
      plate.text.setText(shown.name);
      const swing = Math.sin((time * Math.PI * 2) / (BEAT / 2));
      cell.draw(
        {
          x: mix(from.x, to.x, way),
          y: mix(from.y, to.y, way) - hump(way) * 34 - (has_landed ? Math.abs(swing) * 5 : 0),
          size: 0.64,
          turn: has_landed ? swing * 7 : (to.x - from.x) * 0.08 * hump(way),
          squash: hump(between(t, 0.45, 0.7)) * 0.2,
          hand: {
            x: 46 * (swing > 0 ? 1 : -1),
            y: -56,
            turn: swing * 30,
            reach: has_landed ? between(t, 0.7, 0.9) * (1 - between(t, 1.7, 1.95)) : 0,
          },
          look: [0, has_landed ? 0 : 0.8],
          curious: t > 0.8,
        },
        time,
        pointer,
      );
      ball.set({ transform: "translate(268 22)" });
      for (const [index, glint] of glints.entries())
        glint.set({ x: -15 + ((time * 14 + index * 14) % 24), y: index * 10 - 13 });
      for (const [index, ray] of rays.entries())
        ray.set({
          transform: `translate(268 22) rotate(${Math.sin(time * 0.8 + index * 1.7) * 60})`,
        });
    };
  },
};

export default scene;
