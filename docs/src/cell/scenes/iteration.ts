// A cell that needs its own result runs in a wheel. Each round changes the number less, and
// when it hardly changes, the wheel stops.
import { Creature, INK } from "../creature.js";
import { between, hump, quiver, slowDown, smooth } from "../motion.js";
import { band, CARD, MARGIN, words } from "../scenery.js";
import { paint, type Scene } from "../stage.js";

const ROUND = 11;
const WHEEL = { x: 132, y: 100, radius: 82 };
/** Each pass halves the way to 8. */
const PASSES = ["0", "4", "6", "7", "7.5", "7.75", "…", "8"] as const;
const PRINTS = PASSES.map((_, pass) => 0.7 + pass * 0.72 + pass * pass * 0.022);
const STOPS = 6.9;

const scene: Scene = {
  ...CARD,
  margin: MARGIN,
  still: 7.8,
  build(stage) {
    band(stage, paint("#c9b6ff", "#1f1545"));
    stage.add("path", {
      d: "M-70 150Q40 120 180 146T430 132V204H-70Z",
      fill: paint("#b49bfa", "#2a1d5b"),
    });
    band(stage, paint("#7a5be0", "#130b30"), 184, 24);
    stage.add("path", {
      d: `M${WHEEL.x - 46} 190L${WHEEL.x} ${WHEEL.y}L${WHEEL.x + 46} 190`,
      fill: "none",
      stroke: INK,
      "stroke-width": 9,
      "stroke-linejoin": "round",
    });
    const wheel = stage.add("g");
    wheel.add("circle", {
      r: WHEEL.radius,
      fill: paint("#ffffff66", "#ffffff14"),
      stroke: "#ff8a3d",
      "stroke-width": 10,
    });
    for (let spoke = 0; spoke < 12; spoke++) {
      wheel.add("path", {
        d: `M0 ${-WHEEL.radius + 5}V${-WHEEL.radius + 15}`,
        stroke: "#ff8a3d",
        "stroke-width": 6,
        "stroke-linecap": "round",
        transform: `rotate(${spoke * 30})`,
      });
    }
    // The printer beside it writes down each pass.
    const slip = stage.add("g");
    const sheet = slip.add("rect", {
      x: 268,
      y: 100,
      width: 96,
      fill: "#ffffff",
      stroke: INK,
      "stroke-width": 3.5,
    });
    const lines = PASSES.map((_, pass) => words(slip, 316, 126 + pass * 25, "", 19, INK));
    stage.add("path", {
      d: "M252 184V112H380V184Z",
      fill: paint("#ffc93c", "#d99a1c"),
      stroke: INK,
      "stroke-width": 5,
      "stroke-linejoin": "round",
    });
    stage.add("path", {
      d: "M262 120H370",
      stroke: INK,
      "stroke-width": 6,
      "stroke-linecap": "round",
    });
    const light = stage.add("circle", { cx: 358, cy: 144, r: 7, stroke: INK, "stroke-width": 3 });
    words(stage, 306, 165, "=A1/2+4", 17, INK, true);
    const cell = new Creature(stage, 81);
    const sweat = [0, 1, 2].map(() =>
      stage.add("path", { d: "M0 0q5 8 0 12q-5 -4 0 -12Z", fill: "#7fd4ff" }),
    );

    return (time, pointer) => {
      const t = time % ROUND;
      // How far the wheel has turned: fast at first, slower with each pass, then not at all.
      const run = Math.min(t, STOPS);
      const turned = slowDown(run / STOPS) * 1700;
      const speed = t < STOPS ? (1 - run / STOPS) ** 1.6 : 0;
      const swing = t >= STOPS ? quiver(between(t, STOPS, STOPS + 2.4)) * 7 : 0;
      wheel.set({ transform: `translate(${WHEEL.x} ${WHEEL.y}) rotate(${-turned - swing})` });

      let printed = 0;
      for (const [pass, at] of PRINTS.entries()) {
        const share = smooth(between(t, at, at + 0.25));
        printed += share;
        lines[pass]?.setText(share > 0 ? (PASSES[pass] ?? "") : "");
      }
      const torn = smooth(between(t, 10.1, 10.7));
      const paper = Math.min(4.2, printed) * 24;
      const shift = paper + Math.max(0, printed - 4.2) * 25;
      sheet.set({ height: 68 + shift });
      // The oldest lines leave the paper at the top.
      slip.set({
        transform: `translate(${torn * 130} ${-shift - torn * 60}) rotate(${torn * 12} 316 100)`,
      });
      light.set({
        fill: t < STOPS ? (Math.sin(time * 16) > 0 ? "#ff5a4a" : "#7a2018") : "#3edc9b",
      });

      const steps = turned / 38;
      const bob = t < STOPS ? Math.abs(Math.sin(steps)) * 10 * Math.min(1, speed + 0.25) : 0;
      const tired = smooth(between(t, 4.4, STOPS));
      const pants = t > STOPS ? Math.sin(time * 9) * 0.05 * (1 - between(t, 9, 10)) : 0;
      const lean = speed * 12;
      cell.draw(
        {
          x: WHEEL.x + swing,
          y: WHEEL.y + 66 - bob,
          size: 1.02,
          turn: lean + swing,
          squash: pants + (t < STOPS ? Math.cos(steps * 2) * 0.06 : 0),
          look: t < STOPS ? [1, 0] : [t < 8.6 ? 1 : 0, 0],
          lid: tired * 0.5 * (1 - smooth(between(t, 8, 8.4))),
          hand: {
            x: 40 + Math.cos(steps) * 14,
            y: -12 + Math.sin(steps) * 12,
            turn: steps * 40,
            reach: t < STOPS ? 1 : 0,
          },
          curious: t > 8.4,
        },
        time,
        pointer,
      );
      for (const [index, drop] of sweat.entries()) {
        const way = (time * 1.4 + index / 3) % 1;
        drop.set({
          opacity: t > 2 && t < 9 ? 1 - way : 0,
          transform: `translate(${WHEEL.x - 38 - way * 30} ${WHEEL.y + 6 - hump(way) * 22 + index * 9})`,
        });
      }
    };
  },
};

export default scene;
