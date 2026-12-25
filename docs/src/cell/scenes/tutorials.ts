// It pulls up each step with its own hand, climbs it, and enjoys the view.
import { Creature, GREEN, INK } from "../creature.js";
import { between, chance, hump, mix, smooth, spring } from "../motion.js";
import { paint, type Scene } from "../stage.js";

const WIDTH = 72;
const STEPS = [
  { height: 16, fill: paint("#7a1f2b", "#0b2a3c") },
  { height: 44, fill: paint("#93273a", "#0f374c") },
  { height: 72, fill: paint("#ad3245", "#13455d") },
  { height: 100, fill: paint("#c73f4c", "#18546e") },
  { height: 126, fill: paint("#e04f50", "#1e6480") },
] as const;
/** When it begins to pull up each step after the first. */
const start_of = (step: number): number => 0.6 + (step - 1) * 1.05;
const center = (step: number): number => step * WIDTH + WIDTH / 2;
const height_of = (step: number): number => STEPS[step]?.height ?? 0;
const LAST = STEPS.length - 1;
const HOME = 9.4;

const scene: Scene = {
  width: 360,
  height: 204,
  still: 6.2,
  build(stage) {
    stage.add("rect", { width: 360, height: 204, fill: paint("#ff7a59", "#071a2b") });
    for (let star = 0; star < 30; star++) {
      stage.add("circle", {
        cx: chance(star + 13) * 360,
        cy: chance(star + 63) * 170,
        r: 0.7 + chance(star + 21),
        fill: paint("transparent", "#bfe6ff"),
      });
    }
    const glow = stage.add("circle", { cx: 236, r: 82, fill: paint("#ff9a7a", "#0d2c44") });
    const sun = stage.add("circle", { cx: 236, r: 52, fill: paint("#ffd0b0", "#e9f6ff") });
    stage.add("path", {
      d: "M0 204V150L52 104L96 146L150 92L214 150L262 118L360 176V204Z",
      fill: paint("#f4603f", "#0a2236"),
    });
    const steps = STEPS.map(({ fill }) => stage.add("rect", { width: WIDTH + 1, fill }));
    const flag = stage.add("g");
    flag.add("rect", { x: -2, y: -44, width: 4, height: 44, fill: INK });
    const cloth = flag.add("path", { fill: GREEN, stroke: INK, "stroke-width": 3 });
    const cell = new Creature(stage, 3);

    return (time, pointer) => {
      const t = time % 10.4;
      const sink = smooth(between(t, 8.5, 9.3));
      for (const [index, step] of steps.entries()) {
        const start = start_of(index);
        const up = index === 0 ? 1 : spring(between(t, start + 0.12, start + 0.7)) * (1 - sink);
        const height = Math.max(0, mix(index === 0 ? height_of(0) : 0, height_of(index), up));
        step.set({ x: index * WIDTH - 0.5, y: 204 - height, height: height + 1 });
      }

      let x = center(0);
      let ground = height_of(0);
      let high = 0;
      let squash = 0;
      let turn = 0;
      let look: [number, number] = [0.9, 0.2];
      let hand = { x: 0, y: 0, reach: 0 };
      for (let step = 1; step <= LAST; step++) {
        const start = start_of(step);
        if (t < start) break;
        const pull = between(t, start, start + 0.45);
        const jump = between(t, start + 0.5, start + 0.95);
        // The hand goes over the next place and lifts the step out of the ground.
        const lifted = height_of(step) * smooth(pull);
        hand = {
          x: 80,
          y: (height_of(step - 1) - lifted) / 0.78 - 10,
          reach: hump(between(t, start - 0.15, start + 0.72)) > 0.35 ? 1 : hump(pull),
        };
        squash = hump(between(t, start + 0.36, start + 0.54)) * 0.24 - hump(jump) * 0.12;
        squash += hump(between(t, start + 0.92, start + 1.1)) * 0.22;
        x = mix(center(step - 1), center(step), smooth(jump));
        ground = mix(height_of(step - 1), height_of(step), smooth(jump));
        high = hump(jump) * 26;
        turn = hump(jump) * 9;
        look = jump > 0 ? [0.8, -0.3] : [1, mix(0.8, -0.6, pull)];
        if (jump >= 1) hand = { x: 0, y: 0, reach: 0 };
      }
      const is_up = t > start_of(LAST) + 1.05;
      if (is_up) {
        const joy = between(t, 6.6, 7.15);
        look = t < 5.6 ? [-1, 0.7] : [0, 0];
        high = hump(joy) * 24;
        turn = joy < 1 ? joy * 360 : 0;
        squash = hump(between(t, 7.12, 7.35)) * 0.24;
      }
      const planted = is_up ? spring(between(t, 5.25, 5.8)) * (1 - sink) : 0;
      const back = between(t, 8.5, HOME);
      if (back > 0) {
        x = mix(center(LAST), center(0), smooth(back));
        ground = mix(height_of(LAST), height_of(0), smooth(back));
        high = hump(back) * 48;
        turn = -360 * smooth(back);
        squash = hump(between(t, HOME - 0.02, HOME + 0.2)) * 0.24;
        look = [-1, 0];
      }

      const wind = Math.sin(time * 6) * 4;
      flag.set({
        opacity: planted > 0.02 ? 1 : 0,
        transform: `translate(${4 * WIDTH - 12} ${204 - height_of(LAST - 1) * (1 - sink)}) scale(${planted * 1.4})`,
      });
      cloth.set({
        d: `M2 -43Q-12 ${-47 + wind} -30 ${-41 - wind}L-27 ${-29 + wind * 0.5}Q-12 ${-32 - wind} 2 -27Z`,
      });
      const climbed = smooth(between(t, 0.6, 5)) * (1 - sink);
      sun.set({ cy: 118 - climbed * 52 });
      glow.set({ cy: 118 - climbed * 52 });
      cell.draw(
        {
          x: x + (is_up && back === 0 ? 1 : 0),
          y: 204 - ground - high,
          size: 0.78,
          squash,
          turn,
          look,
          hand,
          curious: is_up && high < 1 && t > 5.6 && t < 8.4,
        },
        time,
        pointer,
      );
    };
  },
};

export default scene;
