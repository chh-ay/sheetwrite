// The sheet hangs on the wall like a blind. The doorman asks each row for a number above 5;
// the others fold flat, and their row numbers fold away with them.
import { Creature, INK } from "../creature.js";
import { between, hump, mix, quiver, smooth, spring } from "../motion.js";
import { band, sign, stars, words } from "../scenery.js";
import { paint, type Scene } from "../stage.js";

const ROUND = 12;
const FLOOR = 170;
const LEFT = -34;
const WIDE = 236;
const NUMBER = 42;
const TOP = 18;
const HIGH = 33;
const ROWS = [
  { value: 3, skin: "#ff8fa8" },
  { value: 12, skin: "#8fe36a" },
  { value: 1, skin: "#ffc93c" },
  { value: 7, skin: "#58c4dc" },
] as const;
const asked = (index: number): number => 1.1 + index * 0.65;

const scene: Scene = {
  still: 5.7,
  build(stage) {
    band(stage, paint("#ffdcae", "#1d1836"));
    stars(stage, 26, 12, 110);
    band(stage, paint("#c9814f", "#100c20"), FLOOR);
    band(stage, paint("#d8315b", "#7d1b3c"), FLOOR, 7);
    const sheet = stage.add("g");
    const rows = ROWS.map(({ value }, index) => {
      const row = sheet.add("g");
      row.add("rect", {
        x: LEFT,
        width: NUMBER,
        height: HIGH,
        fill: "#dfe8e2",
        stroke: INK,
        "stroke-width": 3.5,
      });
      const body = row.add("rect", {
        x: LEFT + NUMBER,
        width: WIDE - NUMBER,
        height: HIGH,
        stroke: INK,
        "stroke-width": 3.5,
      });
      words(row, LEFT + NUMBER / 2, 24, String(index + 2), 19, INK);
      const cell = new Creature(row, 101 + index);
      words(row, LEFT + 134, 25, String(value), 23, INK);
      const mark = row.add("path", {
        d: value > 5 ? "M-8 0L-2 7L9 -7" : "M-7 -7L7 7M7 -7L-7 7",
        fill: "none",
        stroke: value > 5 ? "#12a06b" : "#e5342b",
        "stroke-width": 6,
        "stroke-linecap": "round",
        "stroke-linejoin": "round",
      });
      return { row, body, cell, mark };
    });
    // The first row and the rail it hangs from.
    sheet.add("rect", {
      x: LEFT,
      y: TOP,
      width: WIDE,
      height: HIGH,
      fill: "#2fa866",
      stroke: INK,
      "stroke-width": 3.5,
    });
    sheet.add("rect", {
      x: LEFT,
      y: TOP,
      width: NUMBER,
      height: HIGH,
      fill: "#dfe8e2",
      stroke: INK,
      "stroke-width": 3.5,
    });
    words(sheet, LEFT + NUMBER / 2, TOP + 24, "1", 19, INK);
    words(sheet, LEFT + 112, TOP + 24, "Units", 19, "#ffffff");
    const funnel = sheet.add("path", {
      d: "M-10 -9H10L3 1V10L-3 7V1Z",
      fill: "#ffffff",
      stroke: INK,
      "stroke-width": 3,
      "stroke-linejoin": "round",
    });
    sheet.add("path", {
      d: `M${LEFT - 12} ${TOP - 3}H${LEFT + WIDE + 12}`,
      stroke: INK,
      "stroke-width": 9,
      "stroke-linecap": "round",
    });
    const bar = sheet.add("path", {
      d: `M${LEFT - 4} 0H${LEFT + WIDE + 4}`,
      stroke: INK,
      "stroke-width": 7,
      "stroke-linecap": "round",
    });
    const stick = stage.add("path", { stroke: INK, "stroke-width": 6, "stroke-linecap": "round" });
    const plate = sign(stage, { x: 0, y: 0, width: 76, text: "> 5", size: 22 });
    const doorman = new Creature(stage, 111);
    const glasses = stage.add("path", {
      d: "M-27 -5H27M-23 -5Q-23 11 -12 11T-3 -5M3 -5Q3 11 13 11T23 -5",
      fill: INK,
      stroke: INK,
      "stroke-width": 4,
    });

    return (time, pointer) => {
      const t = time % ROUND;
      const raised = smooth(between(t, 0.4, 0.9)) * (1 - smooth(between(t, 9, 9.5)));
      const now = Math.floor((t - asked(0)) / 0.65);
      const is_asking = t > asked(0) && now < ROWS.length;
      // One of the hidden rows peeks out, until the doorman looks.
      const peek = smooth(between(t, 6.6, 7)) * (1 - smooth(between(t, 7.9, 8)));
      const caught = t > 7.7 && t < 8.7;

      let y = TOP + HIGH;
      for (const [index, { row, body, cell, mark }] of rows.entries()) {
        const { value, skin } = ROWS[index] ?? ROWS[0];
        const stays = value > 5;
        const folds = 3.9 + index * 0.12;
        const flat = stays
          ? 0
          : smooth(between(t, folds, folds + 0.45)) *
            (1 - spring(between(t, 9.5 + index * 0.08, 10.4 + index * 0.08)));
        const open = Math.max(0.09, 1 - flat + (index === 2 ? peek * 0.5 : 0));
        row.set({ transform: `translate(0 ${y}) scale(1 ${open})` });
        y += HIGH * open;
        const is_asked = is_asking && index === now;
        body.set({ fill: is_asked ? "#fff0b8" : "#ffffff" });
        const joy = stays ? hump(between(t, 5, 5.35)) + hump(between(t, 5.4, 5.75)) : 0;
        cell.draw(
          {
            x: LEFT + 78,
            y: HIGH - 3 - joy * 5,
            size: 0.5,
            skin,
            look:
              is_asked || (t > 0.4 && t < 3.8) || (index === 2 && peek > 0.1) ? [1, 0.2] : [0, 0],
            curious: t > 4.8 && t < 8.8 && stays,
          },
          time,
          pointer === null ? null : { x: pointer.x, y: pointer.y - y + HIGH },
        );
        const marked =
          spring(between(t, asked(index) + 0.2, asked(index) + 0.6)) * (1 - between(t, 8.8, 9.2));
        mark.set({
          opacity: marked > 0.05 ? 1 : 0,
          transform: `translate(${LEFT + WIDE - 25} ${HIGH / 2}) scale(${Math.max(0.01, marked)})`,
        });
      }
      const sway = quiver(between(t, 4.2, 5.4)) * 1.5 + quiver(between(t, 9.6, 10.8)) * 1.5;
      bar.set({ transform: `translate(0 ${y + 2})` });
      sheet.set({ transform: `rotate(${sway} 84 ${TOP})` });
      funnel.set({
        transform: `translate(${LEFT + WIDE - 25} ${TOP + HIGH / 2}) scale(${1 + hump(between(t, 0.8, 1.2)) * 0.35})`,
        fill: raised > 0.5 ? "#ffc93c" : "#ffffff",
      });

      const nods = is_asking ? hump(((t - asked(0)) / 0.65) % 1) : 0;
      const x = 312;
      const foot = FLOOR + 14 + nods * 4;
      const hand = { x: 372, y: mix(150, 98, raised) - nods * 5 };
      stick.set({ d: `M${hand.x} ${hand.y + 12}V${hand.y - 34}` });
      plate.all.set({
        transform: `translate(${hand.x} ${hand.y - 46}) rotate(${Math.sin(time * 2) * 2 * raised})`,
      });
      doorman.draw(
        {
          x,
          y: foot,
          size: 1.25,
          squash: nods * 0.06,
          turn: caught ? -5 : 0,
          look: [is_asking || caught ? -1 : 0, 0],
          hand: { x: (hand.x - x) / 1.25, y: (hand.y - foot) / 1.25 },
        },
        time,
      );
      const slips = caught
        ? 11 * smooth(between(t, 7.7, 7.9)) * (1 - smooth(between(t, 8.4, 8.7)))
        : 0;
      glasses.set({
        transform: `translate(${x - (is_asking || caught ? 7 : 0)} ${foot - 37 + slips}) rotate(${caught ? -5 : 0}) scale(1.12)`,
      });
    };
  },
};

export default scene;
