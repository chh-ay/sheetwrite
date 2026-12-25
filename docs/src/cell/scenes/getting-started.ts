// The hand comes first. It draws a cell out of nothing, and somebody is in it.
import { Creature, GREEN, INK, WHITE } from "../creature.js";
import { between, chance, hump, mix, slowDown, smooth, speedUp, spring } from "../motion.js";
import { paint, type Scene } from "../stage.js";

const GROUND = 166;
const SIZE = 1.5;
const LEFT = 180 - 54;
const TOP = GROUND - 75;

const scene: Scene = {
  width: 360,
  height: 204,
  still: 4.35,
  build(stage) {
    stage.add("rect", { width: 360, height: 204, fill: paint("#ffc93c", "#25235f") });
    for (let star = 0; star < 26; star++) {
      stage.add("circle", {
        cx: chance(star) * 360,
        cy: chance(star + 50) * 130,
        r: 0.7 + chance(star + 90),
        fill: paint("transparent", "#cfd2ff"),
      });
    }
    const sun = stage.add("circle", { cx: 286, r: 40, fill: paint("#fff0b8", "#f4f0ff") });
    const crater = stage.add("circle", { cx: 302, r: 34, fill: paint("transparent", "#25235f") });
    stage.add("path", {
      d: "M0 158Q70 132 150 154T360 146V204H0Z",
      fill: paint("#f9b52a", "#332f7c"),
    });
    stage.add("rect", { y: GROUND, width: 360, height: 40, fill: paint("#f09a1a", "#1a1850") });
    const shadow = stage.add("ellipse", { cy: 170, ry: 5, fill: paint("#c4720a", "#0f0d38") });
    const rays = Array.from({ length: 10 }, () =>
      stage.add("line", {
        stroke: paint(INK, GREEN),
        "stroke-width": 6,
        "stroke-linecap": "round",
      }),
    );
    const box = stage.add("rect", {
      x: LEFT,
      y: TOP,
      fill: "none",
      stroke: paint(INK, WHITE),
      "stroke-width": 4,
      "stroke-dasharray": "10 8",
    });
    const lone_hand = stage.add("rect", {
      x: -11,
      y: -11,
      width: 22,
      height: 22,
      fill: INK,
      stroke: GREEN,
      "stroke-width": 4.5,
    });
    const cell = new Creature(stage, 1);

    return (time, pointer) => {
      const t = time % 10;
      // The hand falls down, bounces, and drags the box open.
      const fall = speedUp(between(t, 0.3, 0.75));
      const bounce = hump(between(t, 0.75, 1.05)) * 16;
      const drag = smooth(between(t, 1.35, 2.15));
      const leave = speedUp(between(t, 9.2, 9.8));
      const is_born = t > 2.3 && t < 8.85;
      const shrink = smooth(between(t, 8.85, 9.2));
      const opened = t < 5 ? drag : 1 - shrink;
      const hand_x = mix(LEFT, LEFT + 108, opened);
      const hand_y = mix(TOP, TOP + 75, opened) - bounce;
      lone_hand.set({
        opacity: is_born ? 0 : 1,
        transform: `translate(${hand_x} ${mix(-30, hand_y, fall) - leave * 200}) rotate(${(1 - fall) * 90 + leave * 180})`,
      });
      box.set({
        opacity: !is_born && opened > 0.02 ? 1 : 0,
        width: 108 * opened,
        height: 75 * opened,
        "stroke-dashoffset": -time * 30,
      });

      const flash = between(t, 2.3, 2.85);
      for (const [index, ray] of rays.entries()) {
        const angle = Math.PI + ((index + 0.5) / rays.length) * Math.PI;
        const near = 74 + slowDown(flash) * 32;
        const far = near + 24 * hump(flash);
        ray.set({
          opacity: flash > 0 && flash < 1 ? 1 : 0,
          x1: 180 + Math.cos(angle) * near * 1.2,
          y1: 140 + Math.sin(angle) * near,
          x2: 180 + Math.cos(angle) * far * 1.2,
          y2: 140 + Math.sin(angle) * far,
        });
      }

      let high = 0;
      let squash = t < 3 ? (1 - spring(between(t, 2.3, 3))) * -0.35 : 0;
      for (const start of [6.1, 6.75]) {
        high += hump(between(t, start, start + 0.55)) * 40;
        squash += hump(between(t, start - 0.18, start + 0.04)) * 0.22;
        squash += hump(between(t, start + 0.53, start + 0.75)) * 0.2;
      }
      const looks_around = smooth(between(t, 3.05, 3.2)) * (t < 3.6 ? -1 : t < 4.15 ? 1 : 0);
      const wave = smooth(between(t, 4.1, 4.35)) * (1 - smooth(between(t, 5.5, 5.75)));
      cell.draw(
        {
          x: 180,
          y: GROUND - high,
          size: SIZE,
          opacity: is_born ? 1 : 0,
          squash,
          open: smooth(between(t, 2.75, 2.95)) * (1 - smooth(between(t, 8.1, 8.3))),
          look: [looks_around, high > 4 ? -0.7 : 0.1],
          turn: high * 0.1,
          hand: {
            x: 58 + Math.sin(time * 11) * 7,
            y: -58 + Math.abs(Math.cos(time * 11)) * -4,
            turn: Math.sin(time * 11) * 22,
            reach: wave,
          },
          curious: t > 4.2 && t < 6,
        },
        time,
        pointer,
      );
      shadow.set({ cx: 184, rx: is_born ? 66 - high * 0.5 : 0 });
      const rise = Math.sin(time * 0.25) * 6;
      sun.set({ cy: 62 + rise });
      crater.set({ cy: 54 + rise });
    };
  },
};

export default scene;
