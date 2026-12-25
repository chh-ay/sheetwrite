// Versions are photos on a line: the plant is taken at each stage, and a tug on an older photo
// brings that stage back.
import { Creature, INK } from "../creature.js";
import { between, hump, mix, quiver, smooth, spring } from "../motion.js";
import { band, CARD, MARGIN, words } from "../scenery.js";
import { paint, type Scene, type Shape } from "../stage.js";

const ROUND = 11;
const SHOTS = [1.2, 3, 4.8] as const;
const PLACES = [-6, 84, 174] as const;
const FLOOR = 170;

/** A plant with 1 to 3 pairs of leaves, and a flower at 3. */
function plant(stage: Shape): (size: number) => void {
  const stem = stage.add("path", {
    fill: "none",
    stroke: "#2fa866",
    "stroke-width": 7,
    "stroke-linecap": "round",
  });
  const leaves = [0, 1, 2].map(() =>
    stage.add("path", {
      d: "M0 0Q-24 -2 -30 -18Q-8 -20 0 0Q8 -20 30 -18Q24 -2 0 0Z",
      fill: "#3edc9b",
      stroke: INK,
      "stroke-width": 3.5,
      "stroke-linejoin": "round",
    }),
  );
  const flower = stage.add("g");
  for (let petal = 0; petal < 6; petal++)
    flower.add("circle", {
      cx: Math.cos((petal * Math.PI) / 3) * 12,
      cy: Math.sin((petal * Math.PI) / 3) * 12,
      r: 9,
      fill: "#ff5fa2",
      stroke: INK,
      "stroke-width": 3,
    });
  flower.add("circle", { r: 8, fill: "#ffc93c", stroke: INK, "stroke-width": 3 });
  return (size) => {
    const high = 14 + size * 24;
    stem.set({ d: `M0 0V${-high}` });
    for (const [index, leaf] of leaves.entries())
      leaf.set({
        transform: `translate(0 ${-10 - index * 23}) scale(${Math.max(0.01, Math.min(1, size - index))})`,
        opacity: size > index + 0.02 ? 1 : 0,
      });
    const blooms = Math.max(0, size - 2);
    flower.set({
      opacity: blooms > 0.05 ? 1 : 0,
      transform: `translate(0 ${-high - 4}) scale(${Math.max(0.01, blooms)})`,
    });
  };
}

const scene: Scene = {
  ...CARD,
  margin: MARGIN,
  still: 6.9,
  build(stage) {
    band(stage, paint("#cfe3ff", "#1b1d42"));
    band(stage, paint("#5b78c9", "#0a0b20"), FLOOR, 40);
    stage.add("path", {
      d: "M-70 14Q90 34 250 8",
      fill: "none",
      stroke: paint(INK, "#aab4e6"),
      "stroke-width": 4,
    });
    const photos = PLACES.map((x, index) => {
      const all = stage.add("g");
      all.add("rect", {
        x: -35,
        y: 0,
        width: 70,
        height: 88,
        fill: "#ffffff",
        stroke: INK,
        "stroke-width": 4,
      });
      all.add("rect", {
        x: -28,
        y: 7,
        width: 56,
        height: 56,
        fill: "#ffe9a8",
        stroke: INK,
        "stroke-width": 3,
      });
      const small = all.add("g", { transform: "translate(0 62) scale(0.46)" });
      plant(small)(index + 1);
      words(all, 0, 82, `v${index + 1}`, 18, INK);
      all.add("rect", {
        x: -5,
        y: -8,
        width: 10,
        height: 17,
        fill: "#ff7b54",
        stroke: INK,
        "stroke-width": 3,
      });
      return { all, x, y: [21, 24, 19][index] ?? 20 };
    });
    const flash = stage.add("circle", { cx: 326, cy: 110, fill: "#ffffff" });
    const pot = stage.add("g", { transform: `translate(326 ${FLOOR - 22})` });
    const grow = plant(pot);
    stage.add("path", {
      d: `M300 ${FLOOR - 26}H352L345 ${FLOOR + 10}H307Z`,
      fill: "#ff7b54",
      stroke: INK,
      "stroke-width": 5,
      "stroke-linejoin": "round",
    });
    const cell = new Creature(stage, 381);
    const camera = stage.add("g");
    camera.add("rect", {
      x: -17,
      y: -12,
      width: 34,
      height: 24,
      fill: "#39435a",
      stroke: INK,
      "stroke-width": 4,
    });
    camera.add("circle", { cx: 5, r: 7, fill: "#58c4dc", stroke: INK, "stroke-width": 3 });

    return (time, pointer) => {
      const t = time % ROUND;
      const size = 1 + smooth(between(t, 1.7, 2.6)) + smooth(between(t, 3.5, 4.4));
      const tugs = between(t, 6.7, 7.3);
      const back = smooth(between(t, 7.2, 7.8));
      const goes = smooth(between(t, 5.6, 6.5));
      const returns = smooth(between(t, 8.8, 9.7));
      const at_line = goes - returns;
      // The older photo brings its stage back; the photos of later stages stay on the line.
      grow(mix(size, 1, back));
      let light = 0;
      for (const [index, { all, x, y }] of photos.entries()) {
        const taken = SHOTS[index] ?? 0;
        light = Math.max(light, hump(between(t, taken, taken + 0.35)));
        const flies = smooth(between(t, taken + 0.2, taken + 0.9));
        const tug = index === 0 ? hump(tugs) * 9 : 0;
        const falls = between(t, 10.2, 10.9);
        all.set({
          opacity: flies > 0.02 && falls < 1 ? 1 - falls : 0,
          transform: `translate(${mix(262, x, flies)} ${mix(100, y, flies) + tug + falls * 60}) rotate(${Math.sin(time * 1.7 + index) * 3 + quiver(between(t, taken + 0.9, taken + 1.9)) * 9}) scale(${mix(0.3, 1, flies)})`,
        });
      }
      flash.set({ r: light * 66, opacity: light * 0.85 });
      const x = mix(238, 40, at_line);
      const walks = at_line > 0 && at_line < 1;
      const y =
        FLOOR +
        14 -
        (walks ? Math.abs(Math.sin(time * 10)) * 8 : 0) -
        spring(between(t, 7.8, 8.4)) * hump(between(t, 7.8, 8.4)) * 14;
      const has_camera = t < 5.5 || t > 9.8;
      cell.draw(
        {
          x,
          y,
          size: 0.98,
          look: [t < 5.4 || back > 0 ? 1 : -0.8, tugs > 0 && back < 0.5 ? -1 : 0],
          hand: has_camera
            ? { x: 42, y: -42 }
            : { x: -40, y: -62 + hump(tugs) * 9, reach: goes * (1 - smooth(between(t, 7.4, 7.8))) },
          open: light > 0.4 ? 0.3 : 1,
          curious: t > 8 && t < 8.8,
        },
        time,
        pointer,
      );
      camera.set({ opacity: has_camera ? 1 : 0, transform: `translate(${x + 41} ${y - 41})` });
    };
  },
};

export default scene;
