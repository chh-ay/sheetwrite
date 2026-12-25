// On the sea floor a cell takes a deep breath and blows three more cells beside it. Then a
// crab sits down in one of the places, and the whole thing bursts.
import { Creature, GREEN, INK } from "../creature.js";
import { between, chance, clamp, hump, mix, quiver, slowDown, smooth, spring } from "../motion.js";
import { inFineUnits, pointerInFineUnits } from "../scenery.js";
import { paint, type Scene } from "../stage.js";

const ROUND = 17;
const HOME = { x: 116, y: 232 };
const PLACES = [290, 440, 590] as const;
const SIZE = 1.3;
const RED = "#ff6b5e";
const FRIEND = "#a6ecff";
/** When it blows: once with room for all, once with the crab in the way. */
const GOOD = 1.9;
const BAD = 9.6;
const BURST = BAD + 1.05;

const scene: Scene = {
  still: 5,
  build(card) {
    const stage = inFineUnits(card);
    stage.add("rect", { width: 720, height: 300, fill: paint("#19a9bf", "#08264a") });
    stage.add("rect", { width: 720, height: 96, fill: paint("#3cc6d2", "#0d3560") });
    const rays = [70, 250, 430, 600].map((x, index) =>
      stage.add("path", {
        d: `M${x} 0H${x + 52}L${x - 30} 300H${x - 150}Z`,
        fill: paint("#ffffff1f", "#8fd0ff14"),
        "data-index": index,
      }),
    );
    stage.add("path", {
      d: "M0 214Q90 176 190 206T400 196T590 204T720 184V300H0Z",
      fill: paint("#128aa3", "#0a2f55"),
    });
    const weeds = [34, 208, 366, 516, 694].map((x, index) => ({
      x,
      shape: stage.add("path", {
        fill: "none",
        stroke: index % 2 === 0 ? paint("#0f7f74", "#0d5560") : paint("#ff8fa3", "#7a3a66"),
        "stroke-width": 9,
        "stroke-linecap": "round",
      }),
    }));
    stage.add("path", {
      d: "M0 236Q120 222 260 234T520 232T720 226V300H0Z",
      fill: paint("#ffe0a0", "#5b6a86"),
    });
    const holes = PLACES.map((x) =>
      stage.add("rect", {
        x: x - 47,
        y: HOME.y - 86,
        width: 94,
        height: 86,
        fill: "none",
        stroke: paint("#ffffff", "#8fd0ff"),
        "stroke-width": 3,
        "stroke-dasharray": "9 8",
      }),
    );
    const air = Array.from({ length: 12 }, () =>
      stage.add("circle", {
        fill: "none",
        stroke: paint("#ffffff", "#8fd0ff"),
        "stroke-width": 2.5,
      }),
    );
    const friends = PLACES.map((_, index) => new Creature(stage, 31 + index));
    const bubbles = PLACES.map(() => {
      const bubble = stage.add("g");
      bubble.add("circle", { r: 30, fill: "#ffffff40", stroke: "#ffffff", "stroke-width": 4 });
      bubble.add("path", {
        d: "M-17 -10A20 20 0 0 1 -4 -20",
        fill: "none",
        stroke: "#ffffff",
        "stroke-width": 5,
        "stroke-linecap": "round",
      });
      return bubble;
    });
    const drops = Array.from({ length: 14 }, () => stage.add("circle", { fill: "#ffffff" }));

    const crab = stage.add("g");
    const legs = crab.add("path", {
      fill: "none",
      stroke: "#d9482f",
      "stroke-width": 7,
      "stroke-linecap": "round",
    });
    const claws = [-1, 1].map((side) => {
      const claw = crab.add("g", { transform: `scale(${side} 1)` }).add("g");
      claw.add("path", {
        d: "M0 0Q16 -16 10 -36A15 15 0 0 1 26 -34L20 -26L32 -26A16 16 0 0 1 14 2Z",
        fill: "#ff6b3d",
        stroke: INK,
        "stroke-width": 4,
        "stroke-linejoin": "round",
      });
      return claw;
    });
    crab.add("path", {
      d: "M-13 -38V-58M13 -38V-58",
      stroke: INK,
      "stroke-width": 5,
    });
    crab.add("ellipse", {
      cy: -24,
      rx: 38,
      ry: 23,
      fill: "#ff6b3d",
      stroke: INK,
      "stroke-width": 5,
    });
    const crab_eyes = [-13, 13].map((x) => {
      crab.add("circle", { cx: x, cy: -62, r: 9, fill: "#ffffff", stroke: INK, "stroke-width": 3 });
      return { x, pupil: crab.add("circle", { r: 4, fill: INK }) };
    });
    crab.add("path", {
      d: "M-10 -17Q0 -10 10 -17",
      fill: "none",
      stroke: INK,
      "stroke-width": 4,
      "stroke-linecap": "round",
    });

    const plate = stage.add("g", { transform: "translate(34 24)" });
    plate.add("rect", {
      width: 262,
      height: 44,
      fill: "#ffffff",
      stroke: INK,
      "stroke-width": 5,
    });
    plate.add(
      "text",
      { class: "cell-code", x: 16, y: 30, "font-size": 25, fill: INK },
      "=SEQUENCE(1,4)",
    );
    const cell = new Creature(stage, 30);

    return (time, card_pointer) => {
      const pointer = pointerInFineUnits(card_pointer);
      const t = time % ROUND;
      for (const [index, ray] of rays.entries())
        ray.set({ transform: `translate(${Math.sin(time * 0.35 + index) * 16} 0)` });
      for (const [index, { x, shape }] of weeds.entries()) {
        const sway = Math.sin(time * 1.2 + index * 1.3) * 12;
        const tall = 58 + chance(index) * 34;
        shape.set({
          d: `M${x} 244Q${x + 14 - sway * 0.3} ${244 - tall * 0.5} ${x + sway * 0.4} ${244 - tall * 0.7}T${x + sway} ${244 - tall}`,
        });
      }
      for (const [index, bubble] of air.entries()) {
        const way = (time * (0.09 + chance(index) * 0.08) + chance(index + 30)) % 1;
        bubble.set({
          cx: chance(index + 60) * 720 + Math.sin(way * 14 + index) * 7,
          cy: 260 - way * 280,
          r: 2.5 + chance(index + 12) * 5,
          opacity: 0.65,
        });
      }

      const crab_in = smooth(between(t, 5.9, 7.9));
      const crab_out = smooth(between(t, 13.2, 15.6));
      const crab_x = mix(mix(790, PLACES[1], crab_in), 800, crab_out);
      const is_walking = (crab_in > 0 && crab_in < 1) || (crab_out > 0 && crab_out < 1);
      const step = is_walking ? Math.sin(time * 18) * 5 : 0;
      const shrug = hump(between(t, 11.6, 12.7));
      const hit = quiver(between(t, BURST, BURST + 1));
      crab.set({
        opacity: crab_in > 0 && crab_out < 1 ? 1 : 0,
        transform: `translate(${crab_x} ${HOME.y + 4 - Math.abs(step) * 0.7}) rotate(${hit * 8 + step * 0.5})`,
      });
      legs.set({
        d: `M-28 -16L${-46 + step} 2M-20 -10L${-32 - step} 6M28 -16L${46 + step} 2M20 -10L${32 - step} 6`,
      });
      for (const [index, claw] of claws.entries()) {
        claw.set({
          transform: `translate(34 ${-26 - shrug * 14}) rotate(${shrug * 26 + Math.sin(time * 4 + index) * 6})`,
        });
      }
      const crab_look = is_walking ? (crab_out > 0 ? 1 : -1) : t < BURST + 1.6 ? -1 : 0;
      for (const { x, pupil } of crab_eyes)
        pupil.set({ cx: x + crab_look * 4, cy: -62 + (shrug > 0.3 ? -3 : 0) });

      const leave = between(t, 5.1, 5.7);
      for (const [index, bubble] of bubbles.entries()) {
        const place = PLACES[index] ?? 0;
        const is_first = t < 8;
        const start = (is_first ? GOOD : BAD) + index * 0.22;
        const way = between(t, start, start + 0.95);
        const arrives = is_first ? 1 : [1, 0.86, 0.62][index];
        const is_there = way > 0 && way < (arrives ?? 1) && (is_first || t < BURST);
        const x = mix(HOME.x + 56, place, slowDown(way));
        const size = mix(0.25, 1.1, smooth(way)) * (1 + Math.sin(time * 13 + index) * 0.05);
        bubble.set({
          opacity: is_there ? 1 : 0,
          transform: `translate(${x} ${mix(HOME.y - 26, HOME.y - 44, smooth(way)) + Math.sin(way * 9 + index) * 9}) scale(${size} ${2 - size > 1.2 ? size : size * 0.96})`,
        });

        const landed = GOOD + index * 0.22 + 0.95;
        const grown = spring(between(t, landed, landed + 0.7)) * (1 - smooth(leave));
        const joy = hump(between(t, 3.9 + index * 0.16, 4.4 + index * 0.16));
        friends[index]?.draw(
          {
            x: place,
            y: HOME.y - joy * 26 - leave * 40,
            size: SIZE * Math.max(0.01, grown),
            skin: FRIEND,
            value: String(index + 2),
            opacity: grown > 0.02 ? 1 : 0,
            squash: hump(between(t, 4.38 + index * 0.16, 4.6 + index * 0.16)) * 0.2,
            look: [-0.8, -0.1],
            hand: {
              x: 44,
              y: -72 + Math.sin(time * 11 + index) * 5,
              turn: Math.sin(time * 11 + index) * 20,
              reach: smooth(between(t, 4.1, 4.3)) * (1 - smooth(between(t, 4.9, 5.1))),
            },
            curious: t > 4.6,
          },
          time,
          pointer,
        );
      }

      const burst = between(t, BURST, BURST + 0.8);
      for (const [index, drop] of drops.entries()) {
        const angle = (index / drops.length) * Math.PI * 2;
        const far = slowDown(burst) * (46 + chance(index) * 44);
        drop.set({
          opacity: burst > 0 && burst < 1 ? 1 - burst : 0,
          cx: PLACES[1] - 40 + Math.cos(angle) * far,
          cy: HOME.y - 50 + Math.sin(angle) * far,
          r: 6 * (1 - burst * 0.6),
        });
      }
      const is_angry = t > BURST + 0.1 && t < 13.4;
      const needs_room = (t > GOOD - 1 && t < GOOD + 1.6) || (t > BAD - 1 && t < BURST);
      for (const [index, hole] of holes.entries()) {
        hole.set({
          opacity: needs_room ? 0.75 : is_angry && index === 1 ? 1 : 0,
          stroke: is_angry ? RED : paint("#ffffff", "#8fd0ff"),
        });
      }

      const breath = Math.max(
        smooth(between(t, GOOD - 1.1, GOOD - 0.1)) * (1 - spring(between(t, GOOD, GOOD + 0.7))),
        smooth(between(t, BAD - 1.1, BAD - 0.1)) * (1 - spring(between(t, BAD, BAD + 0.7))),
      );
      const blow = Math.max(
        hump(between(t, GOOD - 0.02, GOOD + 0.6)),
        hump(between(t, BAD - 0.02, BAD + 0.6)),
      );
      const anger = is_angry ? spring(between(t, BURST + 0.1, BURST + 0.6)) : 0;
      const shake = is_angry ? quiver(between(t, BURST + 0.1, BURST + 1.6)) * 12 : 0;
      cell.draw(
        {
          x: HOME.x + shake - blow * 6 + anger * 20,
          y: HOME.y,
          size: SIZE,
          width: 72 + breath * 24 + anger * 31,
          height: 66 + breath * 16,
          skin: is_angry ? RED : GREEN,
          value: is_angry ? "#SPILL!" : "1",
          valueSize: is_angry ? 20 : 25,
          squash: -breath * 0.06 + blow * 0.12,
          look: is_angry
            ? [1, 0]
            : breath > 0.05
              ? [0, -0.9]
              : crab_in > 0 && t < BAD - 1.2
                ? [1, 0.2]
                : [0.9, 0],
          lid: is_angry ? 0.5 : clamp(breath * 0.4),
          open: blow > 0.35 ? 0 : 1,
          hand: { x: 74, y: -40, turn: 0, reach: is_angry ? smooth(between(t, 11, 11.3)) : 0 },
          curious: t < 0.7 || (t > 4.6 && t < 5.8),
        },
        time,
        pointer,
      );
    };
  },
};

export default scene;
