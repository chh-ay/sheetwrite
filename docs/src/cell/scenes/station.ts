// A formula that waits for rows says so, and calculates when their train comes in.
import { Creature, INK } from "../creature.js";
import { between, hump, mix, quiver, slowDown, speedUp } from "../motion.js";
import { band, CARD, MARGIN, sign, words } from "../scenery.js";
import { paint, type Scene } from "../stage.js";

const ROUND = 9;
const PLATFORM = 168;
const ROWS = ["500", "450", "300"] as const;
const COLORS = ["#ff8fa8", "#ffc93c", "#8fe36a"] as const;

const scene: Scene = {
  ...CARD,
  margin: MARGIN,
  still: 5.2,
  build(stage) {
    band(stage, paint("#cdeefc", "#111d3c"));
    stage.add("path", {
      d: "M-70 118Q30 74 130 108T320 92T430 112V160H-70Z",
      fill: paint("#9fd9a5", "#1b3a45"),
    });
    const snow = [0, 1, 2].map(() =>
      stage.add("path", {
        d: "M0 0q4 -13 17 -10q10 -13 24 -2q15 -2 14 12Z",
        fill: paint("#ffffff", "#2c3d6b"),
      }),
    );
    band(stage, paint("#5d6f8f", "#0a1122"), 158, 50);
    const train = stage.add("g");
    train.add("path", { d: "M-262 -30H40", stroke: INK, "stroke-width": 7 });
    const wagons = ROWS.map((value, index) => {
      const x = -30 - index * 84;
      const row = new Creature(train, 241 + index);
      train.add("path", {
        d: `M${x - 37} -34H${x + 37}V-8H${x - 37}Z`,
        fill: "#5c8dff",
        stroke: INK,
        "stroke-width": 4.5,
      });
      return { row, value, x };
    });
    train.add("path", {
      d: "M10 -8V-72H52V-44H86Q98 -40 98 -8Z",
      fill: "#ff5a4a",
      stroke: INK,
      "stroke-width": 5,
      "stroke-linejoin": "round",
    });
    train.add("path", {
      d: "M74 -44V-66H68L70 -76H90L92 -66H86V-44M20 -62H42V-44H20Z",
      fill: "#ffe39a",
      stroke: INK,
      "stroke-width": 4,
      "stroke-linejoin": "round",
    });
    const wheels = [-218, -178, -134, -94, -50, -10, 26, 58, 86].map((x) => {
      const wheel = train.add("g", { transform: `translate(${x} -4)` });
      wheel.add("circle", { r: 9, fill: "#39435a", stroke: INK, "stroke-width": 4 });
      const spoke = wheel.add("path", { d: "M-6 0H6", stroke: "#cfd8ea", "stroke-width": 3 });
      return spoke;
    });
    const steam = [0, 1, 2, 3].map(() =>
      stage.add("circle", { fill: paint("#ffffff", "#8fa2cf") }),
    );
    band(stage, paint("#c98b52", "#2b2133"), PLATFORM + 4, 40);
    band(stage, paint("#e8b277", "#40314c"), PLATFORM + 4, 6);
    const cell = new Creature(stage, 249);
    const waiting = words(stage, 340, PLATFORM, "#GETTING_DATA", 17, INK, true);
    sign(stage, { x: 292, y: 26, width: 218, text: "=SUM(B900:B902)" });

    return (time, pointer) => {
      const t = time % ROUND;
      const comes = slowDown(between(t, 1.6, 3.6));
      const goes = speedUp(between(t, 6.9, 8.6));
      const x = mix(-190, 156, comes) + goes * 560;
      const shake = comes > 0 && comes < 1 ? Math.sin(time * 30) * 0.8 : 0;
      train.set({ transform: `translate(${x} ${166 + shake}) scale(0.92)` });
      for (const spoke of wheels) spoke.set({ transform: `rotate(${x * 6})` });
      for (const [index, { row, value, x: at }] of wagons.entries()) {
        const calls = hump(between(t, 3.8 + index * 0.3, 4.3 + index * 0.3));
        row.draw(
          {
            x: at,
            y: -33 - calls * 22,
            size: 0.72,
            skin: COLORS[index] ?? "",
            value,
            look: [1, 0],
            hand: { x: 34, y: -62, reach: calls },
          },
          time,
        );
      }
      for (const [index, puff] of steam.entries()) {
        const way = (time * 0.9 + index / 4) % 1;
        puff.set({
          cx: x + 74 - way * 46,
          cy: 92 - way * 52,
          r: 5 + way * 13,
          opacity: x > -120 && x < 420 ? (1 - way) * 0.9 : 0,
        });
      }
      for (const [index, cloud] of snow.entries())
        cloud.set({
          transform: `translate(${((time * 5 + index * 190) % 560) - 120} ${46 + (index % 2) * 20})`,
        });
      const has_all = t > 4.9 && t < 8.5;
      const joy = quiver(between(t, 4.9, 6));
      waiting.set({ opacity: has_all ? 0 : 1 });
      cell.draw(
        {
          x: 340,
          y: PLATFORM + 10 - hump(between(t, 4.9, 5.3)) * 20,
          size: 1.02,
          width: has_all ? 96 : 146,
          value: has_all ? "1,250" : "",
          skin: has_all ? "#3edc9b" : "#dfe6ef",
          squash: joy * 0.16,
          look: [t < 6.9 ? -1 : 1, 0],
          lid: has_all ? 0 : 0.35,
          hand: {
            x: -60,
            y: -64 + Math.sin(time * 10) * 6,
            reach: between(t, 6.6, 6.9) * (1 - between(t, 8, 8.3)),
          },
          curious: t > 5.6 && t < 6.6,
        },
        time,
        pointer,
      );
    };
  },
};

export default scene;
