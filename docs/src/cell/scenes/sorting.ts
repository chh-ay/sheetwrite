// Sorted for the photo: everybody stands by height, but each place on the floor keeps its
// owner, and after the photo they go back.
import { Creature, GREEN, INK } from "../creature.js";
import { between, hump, mix, smooth } from "../motion.js";
import { band, CARD, MARGIN, words } from "../scenery.js";
import { paint, type Scene } from "../stage.js";

const ROUND = 10;
const TALL = [70, 92, 60, 80] as const;
const VALUES = ["20", "40", "10", "30"] as const;
const SKINS = ["#ff8fa8", "#58c4dc", "#ffc93c", "#b99bff"] as const;
/** The place of each when they stand by height. */
const RANK = [1, 3, 0, 2] as const;
const PLACE = [-16, 52, 120, 188] as const;
const FLOOR = 156;

const scene: Scene = {
  ...CARD,
  margin: MARGIN,
  still: 4.9,
  build(stage) {
    band(stage, paint("#bfe6ff", "#15243f"));
    stage.add("path", { d: "M-52 146V20H224V146Z", fill: paint("#ffffff", "#243a61") });
    stage.add("path", {
      d: "M-60 20H232",
      stroke: INK,
      "stroke-width": 5,
      "stroke-linecap": "round",
    });
    band(stage, paint("#6ea8d8", "#0d182c"), 146, 60);
    for (const [index, x] of PLACE.entries()) {
      stage.add("ellipse", { cx: x, cy: 172, rx: 29, ry: 11, fill: paint("#ffffff", "#2f4a78") });
      words(stage, x, 178, String(index + 1), 17, paint(INK, "#ffffff"));
    }
    const people = TALL.map((_, index) => new Creature(stage, 121 + index));
    stage.add("path", {
      d: "M304 128L280 190M304 128L328 190M304 128V188",
      stroke: paint(INK, "#8fa6d6"),
      "stroke-width": 5,
      "stroke-linecap": "round",
    });
    const camera = stage.add("g");
    camera.add("rect", {
      x: -27,
      y: -20,
      width: 54,
      height: 38,
      fill: "#ff6b5e",
      stroke: INK,
      "stroke-width": 4,
    });
    camera.add("rect", {
      x: -40,
      y: -11,
      width: 14,
      height: 20,
      fill: "#58c4dc",
      stroke: INK,
      "stroke-width": 4,
    });
    camera.add("rect", {
      x: -11,
      y: -30,
      width: 20,
      height: 10,
      fill: "#ffc93c",
      stroke: INK,
      "stroke-width": 3.5,
    });
    const photographer = new Creature(stage, 131);
    const flash = band(stage, "#ffffff");

    return (time, pointer) => {
      const t = time % ROUND;
      for (const [index, person] of people.entries()) {
        const goes = smooth(between(t, 1 + index * 0.18, 1.9 + index * 0.18));
        const returns = smooth(between(t, 7 + index * 0.18, 7.9 + index * 0.18));
        const way = goes - returns;
        const home = PLACE[index] ?? 0;
        const pose = t > 3 && t < 6.5;
        person.draw(
          {
            x: mix(home, PLACE[RANK[index] ?? 0] ?? 0, way),
            y: FLOOR + 6 - hump(way) * (20 + (index % 2) * 26),
            size: 0.82,
            height: TALL[index] ?? 50,
            value: VALUES[index] ?? "",
            valueSize: 21,
            skin: SKINS[index] ?? GREEN,
            look: pose ? [1, 0] : [goes < 1 && t > 0.7 ? 0.7 : 0, 0],
            open: t > 4.45 && t < 4.75 ? 0 : 1,
            squash: hump(between(t, 2.6, 3)) * -0.08,
            curious: t > 5 && t < 6.6,
          },
          time,
          pointer,
        );
      }
      const click = between(t, 4.3, 4.42);
      flash.set({ opacity: click > 0 ? Math.max(0, 1 - between(t, 4.42, 4.8)) * click * 0.9 : 0 });
      camera.set({ transform: `translate(304 ${116 + hump(between(t, 4.3, 4.5)) * 4})` });
      photographer.draw(
        {
          x: 362,
          y: FLOOR + 22,
          size: 1,
          look: [-1, -0.2],
          hand:
            t < 3.4
              ? {
                  x: -20 + Math.sin(time * 6) * 16,
                  y: -74,
                  reach: between(t, 0.6, 0.9) * (1 - between(t, 3, 3.3)),
                }
              : {
                  x: -50,
                  y: -84 + hump(between(t, 4.2, 4.5)) * 6,
                  reach: between(t, 3.4, 3.8) * (1 - between(t, 5, 5.4)),
                },
          curious: t > 5.6,
        },
        time,
        pointer,
      );
    };
  },
};

export default scene;
