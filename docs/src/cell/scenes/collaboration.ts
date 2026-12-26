// Two islands and a lighthouse. Each edit is a paper plane that passes the light. In the
// storm the planes wait on the beach; afterwards they fly off in the order they were folded.
import { Creature, INK } from "../creature.js";
import { between, chance, hump, mix, onCurve, smooth } from "../motion.js";
import { inFineUnits, pointerInFineUnits } from "../scenery.js";
import { paint, type Scene, type Shape } from "../stage.js";

const ROUND = 17;
const FLIGHT = 1.7;
const SEA = 206;
const LEFT = { x: 118, y: 212 };
const RIGHT = { x: 602, y: 212 };
const ORANGE = "#ff9f43";
const STORM = { comes: 5.4, goes: 11 };

/** Each plane: who folds it and when, the number on it, and when it takes off. */
const PLANES = [
  { from: "left", folded: 0.9, value: 2, leaves: 0.9 },
  { from: "right", folded: 3.1, value: 3, leaves: 3.1 },
  { from: "left", folded: 6.7, value: 4, leaves: 11.5 },
  { from: "left", folded: 7.7, value: 5, leaves: 11.95 },
  { from: "left", folded: 8.7, value: 6, leaves: 12.4 },
] as const;

function island(stage: Shape, x: number): void {
  stage.add("ellipse", { cx: x, cy: 226, rx: 122, ry: 13, fill: paint("#7fdcd2", "#17506b") });
  stage.add("path", {
    d: `M${x - 108} 226Q${x - 70} 206 ${x} 208T${x + 108} 226Z`,
    fill: paint("#ffe0a3", "#8f7c6e"),
  });
}

function board(stage: Shape, x: number): { number: Shape; card: Shape } {
  stage.add("rect", { x: x - 3, y: 150, width: 6, height: 64, fill: INK });
  const card = stage.add("g");
  card.add("rect", {
    x: -30,
    y: -24,
    width: 60,
    height: 48,
    fill: "#ffffff",
    stroke: INK,
    "stroke-width": 5,
  });
  const number = card.add("text", {
    class: "cell-value",
    y: 12,
    "font-size": 34,
    "text-anchor": "middle",
    fill: INK,
  });
  return { number, card };
}

/** What a board shows, and how long ago it changed. */
function shown_on(side: "left" | "right", t: number): { value: number; since: number } {
  let value = 1;
  let since = t;
  for (const plane of PLANES) {
    const at = plane.from === side ? plane.folded : plane.leaves + FLIGHT;
    if (t < at) continue;
    value = plane.value;
    since = t - at;
  }
  return { value, since };
}

const scene: Scene = {
  still: 10.2,
  build(card) {
    const stage = inFineUnits(card);
    stage.add("rect", { width: 720, height: 300, fill: paint("#ffd9b8", "#0b1533") });
    stage.add("rect", { width: 720, height: 90, fill: paint("#ffcaa6", "#091029") });
    for (let star = 0; star < 46; star++) {
      stage.add("circle", {
        cx: chance(star + 3) * 720,
        cy: chance(star + 83) * 180,
        r: 0.9 + chance(star + 44) * 1.2,
        fill: paint("transparent", "#cfe0ff"),
      });
    }
    stage.add("circle", { cx: 500, cy: 74, r: 34, fill: paint("#fff3d6", "#fdf6e0") });
    stage.add("rect", { y: SEA, width: 720, height: 100, fill: paint("#35b7b0", "#0f3350") });
    const beam = stage.add("path", { fill: paint("#ffffff80", "#fff0b04d") });
    const waves = [0, 1, 2].map((row) =>
      stage.add("path", {
        d: Array.from(
          { length: 14 },
          (_, index) => `M${index * 60} ${244 + row * 20}q15 -9 30 0`,
        ).join(""),
        fill: "none",
        stroke: paint("#8fe3da", "#24597a"),
        "stroke-width": 3,
        "stroke-linecap": "round",
      }),
    );
    // The lighthouse, which stands for the server.
    stage.add("path", {
      d: "M318 226Q336 200 360 204T404 226Z",
      fill: paint("#5c6b7a", "#1d2a44"),
    });
    stage.add("path", { d: "M344 206L350 128H372L378 206Z", fill: "#ffffff" });
    stage.add("path", {
      d: "M345.500 188L347.200 166H374.800L376.500 188ZM348.700 146L349.800 132H372.200L373.300 146Z",
      fill: "#ff5a4a",
    });
    const lamp = stage.add("rect", {
      x: 349,
      y: 108,
      width: 24,
      height: 20,
      stroke: INK,
      "stroke-width": 4,
    });
    stage.add("path", { d: "M343 108L361 92L379 108Z", fill: INK });

    island(stage, LEFT.x);
    island(stage, RIGHT.x);
    const palm = stage.add("g");
    palm.add("path", {
      d: "M46 216Q58 170 44 130",
      fill: "none",
      stroke: paint("#8a5a34", "#4d3a3a"),
      "stroke-width": 8,
      "stroke-linecap": "round",
    });
    const leaves = palm.add("path", { fill: paint("#1f9d6b", "#17624f") });
    const left_board = board(stage, 192);
    const right_board = board(stage, 528);
    const left = new Creature(stage, 11);
    const right = new Creature(stage, 12);
    const planes = PLANES.map((plane) => {
      const shape = stage.add("g");
      shape.add("path", {
        d: "M22 0L-22 -15L-12 0L-22 15Z",
        fill: "#ffffff",
        stroke: INK,
        "stroke-width": 3.5,
        "stroke-linejoin": "round",
      });
      shape.add("path", { d: "M22 0H-12", stroke: INK, "stroke-width": 2.5 });
      return { plane, shape };
    });
    const rain = Array.from({ length: 26 }, () =>
      stage.add("line", {
        stroke: paint("#4f7fa8", "#6fa4d6"),
        "stroke-width": 3,
        "stroke-linecap": "round",
      }),
    );
    const flash = stage.add("path", {
      d: "M352 128L332 170H350L338 206L378 158H358L372 128Z",
      fill: "#ffe14d",
      stroke: INK,
      "stroke-width": 3,
    });
    const cloud = stage.add("g");
    cloud.add("path", {
      d: "M-120 34H112A34 34 0 0 0 108 -34A52 52 0 0 0 22 -62A46 46 0 0 0 -62 -44A40 40 0 0 0 -120 34Z",
      fill: paint("#5a6478", "#39415f"),
    });
    cloud.add("path", {
      d: "M-120 34H112A34 34 0 0 0 138 14Q20 30 -148 10A40 40 0 0 0 -120 34Z",
      fill: paint("#454e60", "#2a3049"),
    });

    return (time, card_pointer) => {
      const pointer = pointerInFineUnits(card_pointer);
      const t = time % ROUND;
      const reset = smooth(between(t, ROUND - 0.6, ROUND));
      const storm =
        smooth(between(t, STORM.comes, STORM.comes + 1)) *
        (1 - smooth(between(t, STORM.goes - 0.6, STORM.goes + 0.6)));
      const is_dark = storm > 0.6;

      cloud.set({
        transform: `translate(${mix(t < 8 ? 900 : -200, 361, storm) + Math.sin(time * 2) * 4} 78)`,
      });
      for (const [index, drop] of rain.entries()) {
        const way = (time * 1.9 + index * 0.37) % 1;
        const x = 252 + ((index * 0.618) % 1) * 222 - way * 16;
        drop.set({
          opacity: storm > 0.95 ? 0.9 : 0,
          x1: x,
          y1: 112 + way * 108,
          x2: x - 3,
          y2: 124 + way * 108,
        });
      }
      const strikes = t > 7.1 && t < 7.35 ? 1 : t > 9.5 && t < 9.7 ? 1 : 0;
      flash.set({ opacity: strikes });
      lamp.set({ fill: is_dark ? "#2a3049" : "#ffe14d" });
      const sweep = Math.sin(time * 0.9) * 46;
      beam.set({
        d: `M361 118L${361 + 420} ${66 + sweep}V${150 + sweep}ZM361 118L${361 - 420} ${66 - sweep}V${150 - sweep}Z`,
        opacity: 1 - storm,
      });
      for (const [index, wave] of waves.entries()) {
        wave.set({
          transform: `translate(${Math.sin(time * 0.8 + index * 2) * 16 - 40} ${Math.sin(time * 1.6 + index) * (2 + storm * 4)})`,
        });
      }
      const wind = Math.sin(time * (1.4 + storm * 4)) * (3 + storm * 7);
      leaves.set({
        d: `M44 132Q${78 + wind} ${104} ${98 + wind} ${132 + wind * 0.5}Q${72 + wind * 0.5} 122 44 132Q${20 + wind} 98 ${-6 + wind} ${126 + wind * 0.4}Q${22} 118 44 132Q${66 + wind} 88 ${40 + wind * 1.4} 78Q${38 + wind * 0.4} 104 44 132Z`,
      });

      let waiting = 0;
      let throwing = -1;
      let watched: { x: number; y: number } | null = null;
      for (const [index, { plane, shape }] of planes.entries()) {
        const is_left = plane.from === "left";
        const from = is_left ? LEFT : RIGHT;
        const to = is_left ? RIGHT : LEFT;
        const sign = is_left ? 1 : -1;
        if (t < plane.folded || t > plane.leaves + FLIGHT) {
          shape.set({ opacity: 0 });
          continue;
        }

        const flight = between(t, plane.leaves, plane.leaves + FLIGHT);
        const place = index - 2;
        const beach = { x: 30 + place * 4, y: 210 - place * 17 };
        const has_waited = plane.leaves > plane.folded;
        if (flight > 0) {
          const start: [number, number] = has_waited
            ? [beach.x + 26, beach.y - 10]
            : [from.x + sign * 50, from.y - 70];
          const at = onCurve(start, [361, -36], [to.x - sign * 20, to.y - 58], smooth(flight));
          shape.set({
            opacity: 1,
            transform: `translate(${at.x} ${at.y}) rotate(${at.turn + Math.sin(time * 9) * 4})`,
          });
          watched ??= at;
          if (flight < 0.12) throwing = index;
        } else {
          const drop = between(t, plane.folded, plane.folded + 0.6);
          const at = onCurve(
            [from.x + 50, from.y - 70],
            [92, 60],
            [beach.x + 26, beach.y - 10],
            smooth(drop),
          );
          shape.set({
            opacity: 1,
            transform: `translate(${at.x} ${at.y}) rotate(${mix(at.turn, 0, smooth(drop))})`,
          });
          waiting += 1;
        }
      }

      for (const [side, { number, card }] of [
        ["left", left_board],
        ["right", right_board],
      ] as const) {
        const { value, since } = shown_on(side, t);
        const turn_back = reset > 0.5;
        number.setText(String(turn_back ? 1 : value));
        const pop = 1 + hump(between(since, 0, 0.4)) * 0.28;
        card.set({
          transform: `translate(${side === "left" ? 192 : 528} 142) scale(${pop * Math.abs(1 - reset * 2)} ${pop})`,
        });
      }

      const folds = PLANES.filter((plane) => plane.from === "left");
      let throw_left = 0;
      for (const plane of folds)
        throw_left += hump(between(t, plane.folded - 0.25, plane.folded + 0.25));
      const throw_right = hump(between(t, 2.85, 3.35));
      const all_there = between(t, 14.3, 16.2);
      const joy = all_there > 0 && all_there < 1 ? Math.abs(Math.sin(all_there * Math.PI * 3)) : 0;
      const land = (since: number): number => hump(between(since, 0.02, 0.3)) * 0.2;
      const aim = (from: { x: number; y: number }, x: number, y: number): [number, number] => {
        const far = Math.max(1, Math.hypot(x - from.x, y - from.y));
        return [(x - from.x) / far, (y - from.y) / far];
      };
      const target = watched;
      left.draw(
        {
          x: LEFT.x,
          y: LEFT.y - joy * 22,
          size: 1.02,
          squash: throw_left * 0.2 + land(shown_on("left", t).since) * 0.6,
          look:
            target !== null
              ? aim({ x: LEFT.x, y: 180 }, target.x, target.y)
              : is_dark
                ? [waiting > 0 && Math.sin(time * 1.1) > 0.3 ? -0.9 : 0.8, waiting > 0 ? 0 : -0.6]
                : [0.7, 0],
          lid: is_dark && throw_left === 0 ? 0.35 : 0,
          hand: { x: 46, y: -62, turn: throwing * 10, reach: Math.max(throw_left, joy) },
          curious: target === null && !is_dark,
        },
        time,
        pointer,
      );
      right.draw(
        {
          x: RIGHT.x,
          y: RIGHT.y - joy * 22,
          size: 1.02,
          skin: ORANGE,
          squash: throw_right * 0.2 + land(shown_on("right", t).since),
          look:
            target !== null
              ? aim({ x: RIGHT.x, y: 180 }, target.x, target.y)
              : is_dark
                ? [Math.sin(time * 0.9) > 0 ? -0.9 : 0.6, -0.5]
                : [-0.7, 0],
          lid: is_dark ? 0.6 : 0,
          hand: {
            x: t < 5 ? -48 : 48,
            y: is_dark ? -4 - Math.max(0, Math.sin(time * 9)) * 9 : -62,
            reach: Math.max(throw_right, joy, storm > 0.9 ? 1 : 0),
          },
          curious: target === null && !is_dark,
        },
        time,
        pointer,
      );
    };
  },
};

export default scene;
