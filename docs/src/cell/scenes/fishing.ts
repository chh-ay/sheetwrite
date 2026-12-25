// A formula in view reads rows far away: the cell throws its line past everything in between
// and pulls out just the rows it needs.
import { Creature, INK } from "../creature.js";
import { between, hump, mix, quiver, smooth, spring } from "../motion.js";
import { band, CARD, MARGIN, sign, words } from "../scenery.js";
import { paint, type Scene } from "../stage.js";

const ROUND = 10;
const SEA = 128;
const FISH = [
  { row: "9001", value: "40", fill: "#ff8fa8" },
  { row: "9002", value: "25", fill: "#ffc93c" },
  { row: "9003", value: "35", fill: "#b99bff" },
] as const;

const scene: Scene = {
  ...CARD,
  margin: MARGIN,
  still: 3.9,
  build(stage) {
    band(stage, paint("#ffe2b8", "#1b1c46"));
    stage.add("circle", { cx: 300, cy: 104, r: 44, fill: paint("#ff9e7a", "#f6efff") });
    band(stage, paint("#2fb0b8", "#0a2f49"), SEA, 80);
    const waves = [0, 1, 2].map(() =>
      stage.add("path", {
        d: Array.from({ length: 13 }, (_, index) => `M${-90 + index * 44} 0q11 -7 22 0`).join(""),
        fill: "none",
        stroke: paint("#7fdadd", "#1f5f7e"),
        "stroke-width": 3,
        "stroke-linecap": "round",
      }),
    );
    const fish = FISH.map(({ row, fill }) => {
      const all = stage.add("g");
      all.add("path", {
        d: "M-24 0Q-8 -18 14 -10L28 -18V14L14 8Q-8 16 -24 0Z",
        fill,
        stroke: INK,
        "stroke-width": 4,
        "stroke-linejoin": "round",
      });
      all.add("circle", { cx: -11, cy: -3, r: 3, fill: INK });
      return { all, label: words(stage, 0, 0, row, 16, "#ffffff") };
    });
    stage.add("path", {
      d: "M-70 128H64V140H-70ZM-46 140V204M34 140V204",
      fill: "#b5651d",
      stroke: INK,
      "stroke-width": 5,
    });
    const line = stage.add("path", {
      fill: "none",
      stroke: paint(INK, "#ffffff"),
      "stroke-width": 2.5,
    });
    const rod = stage.add("path", {
      fill: "none",
      stroke: "#8e4a12",
      "stroke-width": 5,
      "stroke-linecap": "round",
    });
    const float = stage.add("circle", { r: 7, fill: "#ff3b30", stroke: INK, "stroke-width": 3.5 });
    const cell = new Creature(stage, 281);
    sign(stage, { x: 60, y: 26, width: 218, text: "=SUM(B9001:B9003)" });

    return (time, pointer) => {
      const t = time % ROUND;
      const casts = smooth(between(t, 0.7, 1.5));
      const swings = hump(between(t, 0.3, 0.9));
      const reels = smooth(between(t, 3.3, 5));
      const home = smooth(between(t, 8.8, 9.8));
      const out = casts - reels;
      const tip = {
        x: 66 - swings * 74,
        y: 66 - swings * 14 + (t > 2.6 && t < 5 ? 12 + Math.sin(time * 14) * 3 : 0),
      };
      const goal = {
        x: mix(80, 318, out),
        y:
          mix(100, SEA + 6, out) -
          hump(casts) * (casts < 1 ? 74 : 0) +
          (out > 0.99 ? Math.sin(time * 3) * 2 : 0) +
          quiver(between(t, 2.5, 3.3)) * 8,
      };
      const x = 14;
      cell.draw(
        {
          x,
          y: SEA + 1,
          size: 1,
          value: t > 5.6 && t < 9.4 ? "100" : "…",
          turn: -swings * 9 + (t > 3 && t < 5 ? -7 : 0),
          squash: quiver(between(t, 5.6, 6.6)) * 0.16,
          look: [t < 5.4 ? 1 : 0, t > 1.5 && t < 5 ? 0.3 : 0],
          hand: { x: 40, y: -36 - swings * 12 },
          curious: t > 6 || (t > 1.6 && t < 2.5),
        },
        time,
        pointer,
      );
      const grip = { x: x + 40, y: SEA - 35 - swings * 12 };
      rod.set({
        d: `M${grip.x - 10} ${grip.y + 8}Q${(grip.x + tip.x) / 2 + 12} ${(grip.y + tip.y) / 2 - 8} ${tip.x + 14} ${tip.y - 14}`,
      });
      line.set({
        d: `M${tip.x + 14} ${tip.y - 14}Q${(tip.x + goal.x) / 2} ${mix(goal.y + 10, tip.y, t > 2.6 && t < 5 ? 0.5 : 0.1)} ${goal.x} ${goal.y}`,
      });
      float.set({ cx: goal.x, cy: goal.y });
      for (const [index, { all, label }] of fish.entries()) {
        const caught = t > 2.7 && t < 5;
        const eaten = between(t, 5 + index * 0.18, 5.4 + index * 0.18);
        const swim = Math.sin(time * 1.3 + index * 2) * 5;
        const place = { x: 250 + index * 66 + swim, y: 160 };
        const pulled = {
          x: goal.x + 24 + index * 36,
          y: goal.y + 14 + Math.sin(time * 16 + index * 2) * 6,
        };
        const grab = caught || t >= 5 ? smooth(between(t, 2.7, 3.2)) : 0;
        const at_x = mix(mix(place.x, pulled.x, grab), x, eaten);
        const at_y = mix(mix(place.y, pulled.y, grab), 96, eaten) - hump(eaten) * 30;
        const born = t > 8.6 ? spring(home) : 0;
        const is_gone = eaten >= 1;
        const shown_x = is_gone ? place.x + (1 - born) * 80 : at_x;
        const shown_y = is_gone ? place.y : at_y;
        const shown = is_gone ? Math.min(1, born) : 1 - eaten * 0.5;
        all.set({
          opacity: shown > 0.05 ? 1 : 0,
          transform: `translate(${shown_x} ${shown_y}) rotate(${grab > 0 && !is_gone ? Math.sin(time * 16 + index) * 14 : 0}) scale(${Math.max(0.05, shown)})`,
        });
        label.set({
          x: shown_x + 2,
          y: shown_y + 31,
          opacity: grab > 0.1 && !is_gone ? 0 : shown > 0.6 ? 1 : 0,
        });
      }
      for (const [index, wave] of waves.entries())
        wave.set({
          transform: `translate(${Math.sin(time * 0.9 + index * 1.4) * 10 + index * 14} ${SEA + 9 + index * 27})`,
        });
    };
  },
};

export default scene;
