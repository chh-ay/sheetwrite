// Rows load in pages, like houses in the light of a lantern: those around the cell are lit,
// those far behind go dark again.
import { Creature, INK } from "../creature.js";
import { between, clamp, mix, smooth } from "../motion.js";
import { band, CARD, MARGIN, stars, words } from "../scenery.js";
import { paint, type Scene } from "../stage.js";

const ROUND = 14;
const PAGES = 9;
const WIDE = 112;
const FLOOR = 160;
const REACH = 150;

const scene: Scene = {
  ...CARD,
  margin: MARGIN,
  still: 3.6,
  build(stage) {
    band(stage, paint("#33407f", "#0b1030"));
    stars(stage, 34, 71, 90);
    const light = stage.add("ellipse", {
      cx: 180,
      cy: 112,
      rx: 178,
      ry: 118,
      fill: paint("#5565b5", "#1d2a66"),
    });
    const street = stage.add("g");
    const houses = Array.from({ length: PAGES }, (_, page) => {
      const x = page * WIDE;
      const high = 58 + (page % 3) * 13;
      const house = street.add("g", { transform: `translate(${x} ${FLOOR})` });
      const wall = house.add("path", {
        d: `M-44 0V${-high}L0 ${-high - 26}L44 ${-high}V0Z`,
        stroke: INK,
        "stroke-width": 4.5,
        "stroke-linejoin": "round",
      });
      const windows = [0, 1, 2, 3].map((index) =>
        house.add("rect", {
          x: -31 + (index % 2) * 34,
          y: -high + 6 + Math.floor(index / 2) * 26,
          width: 27,
          height: 19,
          stroke: INK,
          "stroke-width": 3,
        }),
      );
      const dwellers = [new Creature(house, 251 + page * 2), new Creature(house, 252 + page * 2)];
      return { x, high, wall, windows, dwellers };
    });
    band(stage, paint("#1f2857", "#060918"), FLOOR, 50);
    // The numbers stand on the ground, which lies over the street.
    const signs = stage.add("g");
    for (let page = 0; page < PAGES; page++)
      words(
        signs,
        page * WIDE,
        FLOOR + 31,
        `${page * 100 + 1}–${(page + 1) * 100}`,
        16,
        paint("#c9d2ff", "#8ea0e8"),
      );
    const cell = new Creature(stage, 270);
    const lamp = stage.add("g");
    lamp.add("path", { d: "M0 -16V-8", stroke: INK, "stroke-width": 4 });
    lamp.add("path", {
      d: "M-9 -8H9L12 14H-12Z",
      fill: "#ffe06b",
      stroke: INK,
      "stroke-width": 4,
      "stroke-linejoin": "round",
    });

    return (time, pointer) => {
      const t = time % ROUND;
      const there = smooth(between(t, 0.6, 6));
      const back = smooth(between(t, 7.6, 13));
      const along = (there - back) * WIDE * (PAGES - 3) + WIDE;
      const walks = (t > 0.6 && t < 6) || (t > 7.6 && t < 13);
      const side = t < 6.8 ? 1 : -1;
      const step = walks ? Math.abs(Math.sin(time * 8)) : 0;
      street.set({ transform: `translate(${180 - along} 0)` });
      signs.set({ transform: `translate(${180 - along} 0)` });
      for (const [page, { x, wall, windows, dwellers, high }] of houses.entries()) {
        const far = Math.abs(x - along);
        const lit = clamp((REACH - far) / 36);
        const colors = ["#ff7b54", "#58c4dc", "#ff8fa8"];
        wall.set({ fill: lit > 0.5 ? (colors[page % 3] ?? "") : paint("#27316a", "#10173c") });
        for (const [index, one] of windows.entries())
          one.set({ fill: lit > 0.2 + index * 0.18 ? "#ffe9a8" : paint("#18204d", "#080c24") });
        for (const [index, dweller] of dwellers.entries())
          dweller.draw(
            {
              x: index === 0 ? -17.5 : 16.5,
              y: -high + 24 + index * 26,
              size: 0.27,
              skin: ["#8fe36a", "#ffc93c", "#b99bff"][(page + index) % 3] ?? "",
              opacity: lit > 0.5 ? 1 : 0,
              look: [Math.sign(along - x), 0.4],
            },
            time,
          );
      }
      const y = FLOOR + 7 - step * 6;
      cell.draw(
        {
          x: 180,
          y,
          size: 0.9,
          turn: walks ? Math.sin(time * 8) * 4 : 0,
          look: [walks ? side : 0, 0],
          hand: { x: 48 * side, y: -44 - step * 3 },
          curious: !walks,
        },
        time,
        pointer,
      );
      lamp.set({
        transform: `translate(${180 + 43 * side} ${y - 22 - step * 3}) rotate(${Math.sin(time * 5) * 9})`,
      });
      light.set({ rx: 172 + Math.sin(time * 6) * 3, ry: 116 + mix(-2, 2, step) });
    };
  },
};

export default scene;
