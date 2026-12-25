// A relationship is a key. Many orders carry a key, each house has one lock, and an order
// whose key fits no house stays outside.
import { Creature, INK } from "../creature.js";
import { between, hump, mix, onCurve, quiver, smooth } from "../motion.js";
import { band, CARD, MARGIN, stars, words } from "../scenery.js";
import { paint, type Scene } from "../stage.js";

const ROUND = 11;
const FLOOR = 160;
const HOUSES: readonly { x: number; name: string; key: string }[] = [
  { x: 212, name: "North", key: "#ff5fa2" },
  { x: 330, name: "South", key: "#ffc93c" },
];
const OUTSIDE = 271;
const ORDERS = [
  { value: "50", house: 0 },
  { value: "20", house: 1 },
  { value: "30", house: 0 },
  { value: "10", house: -1 },
] as const;

const scene: Scene = {
  ...CARD,
  margin: MARGIN,
  still: 5.2,
  build(stage) {
    band(stage, paint("#fff0d6", "#141a3a"));
    stars(stage, 24, 81, 90);
    stage.add("circle", { cx: 20, cy: 44, r: 24, fill: paint("#ffcf70", "#f4efff") });
    band(stage, paint("#7fb069", "#0c1a24"), FLOOR, 50);
    const doors = HOUSES.map(({ x, name, key }) => {
      const house = stage.add("g", { transform: `translate(${x} ${FLOOR})` });
      house.add("path", {
        d: "M-50 0V-76L0 -112L50 -76V0Z",
        fill: paint("#ffffff", "#5a679f"),
        stroke: INK,
        "stroke-width": 5,
        "stroke-linejoin": "round",
      });
      const total = words(house, 0, -74, "", 25, paint(INK, "#ffffff"));
      house.add("rect", { x: -28, y: -58, width: 56, height: 58, fill: "#2a2040" });
      const door = house.add("rect", {
        x: -28,
        y: -58,
        height: 58,
        fill: key,
        stroke: INK,
        "stroke-width": 4,
      });
      const lock = house.add("circle", { cx: 16, cy: -28, r: 5, fill: INK });
      words(stage, x, FLOOR + 27, name, 19, "#ffffff");
      return { total, door, lock };
    });
    const orders = ORDERS.map(({ house }, index) => {
      const cell = new Creature(stage, 391 + index);
      const key = stage.add("g");
      const fill = HOUSES[house]?.key ?? "#58c4dc";
      key.add("path", {
        d: "M6 0H25M19 0V7M25 0V8",
        stroke: INK,
        "stroke-width": 8,
        "stroke-linecap": "round",
      });
      key.add("circle", { r: 9, fill, stroke: INK, "stroke-width": 4 });
      key.add("path", {
        d: "M8 0H25M19 0V7M25 0V8",
        stroke: fill,
        "stroke-width": 3.5,
        "stroke-linecap": "round",
      });
      return { cell, key };
    });

    return (time, pointer) => {
      const t = time % ROUND;
      const ends = smooth(between(t, 10.2, 10.9));
      const open = [0, 0];
      const total = [0, 0];
      for (const [index, { cell, key }] of orders.entries()) {
        const { value, house } = ORDERS[index] ?? ORDERS[0];
        const starts = 0.8 + index * 1.7;
        const waits = 108 - index * 46;
        const goal = HOUSES[house]?.x ?? OUTSIDE;
        const way = smooth(between(t, starts, starts + 1.1));
        const enters = house < 0 ? 0 : between(t, starts + 1.15, starts + 1.5);
        const at = onCurve(
          [waits, FLOOR + 5],
          [(waits + goal) / 2, FLOOR - 26],
          [goal, FLOOR + 5],
          way,
        );
        const refused = house < 0 ? quiver(between(t, starts + 1.2, starts + 2)) * 8 : 0;
        if (house >= 0) {
          open[house] = Math.max(open[house] ?? 0, hump(between(t, starts + 0.8, starts + 1.7)));
          if (t > starts + 1.4 && t < 10.5) total[house] = (total[house] ?? 0) + Number(value);
        }
        const walks = way > 0 && way < 1;
        const x = at.x + refused + (house < 0 ? -ends * 240 : 0);
        const y = at.y - (walks ? Math.abs(Math.sin(time * 11)) * 6 : 0);
        const is_back = house >= 0 && ends > 0;
        cell.draw(
          {
            x: is_back ? mix(waits - 200, waits, ends) : x,
            y: is_back ? FLOOR + 5 : y,
            size: 0.62 * (is_back ? 1 : 1 - enters * 0.4),
            skin: "#58c4dc",
            value,
            valueSize: 27,
            opacity: !is_back && enters >= 1 ? 0 : 1,
            look: [1, 0],
            lid: house < 0 && way === 1 ? 0.4 : 0,
            curious: way === 0 || house < 0,
          },
          time,
          pointer,
        );
        key.set({
          opacity: !is_back && enters > 0 ? 0 : 1,
          transform: `translate(${(is_back ? mix(waits - 200, waits, ends) : x) - 4} ${(is_back ? FLOOR + 5 : y) - 55}) rotate(${Math.sin(time * 4 + index) * 9}) scale(0.9)`,
        });
      }
      for (const [index, { total: text, door, lock }] of doors.entries()) {
        door.set({ width: 56 * (1 - smooth(Math.min(1, (open[index] ?? 0) * 1.5)) * 0.86) });
        lock.set({ opacity: (open[index] ?? 0) > 0.1 ? 0 : 1 });
        text.setText(String(total[index] ?? 0));
      }
    };
  },
};

export default scene;
