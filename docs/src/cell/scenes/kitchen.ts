// A restaurant. The app orders, the core carries, the engine cooks and keeps the store, and
// only the plates that somebody looks at come to the table.
import { Creature, INK } from "../creature.js";
import { between, hump, mix, smooth } from "../motion.js";
import { band, CARD, MARGIN, words } from "../scenery.js";
import { paint, type Scene } from "../stage.js";

const ROUND = 9;
const FLOOR = 162;

const scene: Scene = {
  ...CARD,
  margin: MARGIN,
  still: 5.9,
  build(stage) {
    band(stage, paint("#ffe7bd", "#2a1b2e"));
    for (let tile = 0; tile < 10; tile++)
      stage.add("rect", {
        x: -70 + tile * 100,
        y: 0,
        width: 50,
        height: FLOOR,
        fill: paint("#ffdfa8", "#312037"),
      });
    band(stage, paint("#c65b3c", "#160d1a"), FLOOR, 50);
    stage.add("rect", {
      x: 232,
      y: 28,
      width: 200,
      height: 92,
      fill: paint("#5d6b86", "#141a2c"),
      stroke: INK,
      "stroke-width": 5,
    });
    for (let shelf = 0; shelf < 5; shelf++)
      stage.add("rect", {
        x: 330 + shelf * 18,
        y: 50 - (shelf % 2) * 6,
        width: 12,
        height: 20 + (shelf % 2) * 6,
        fill: ["#ff5fa2", "#ffc93c", "#58c4dc", "#8fe36a", "#b99bff"][shelf] ?? "",
      });
    stage.add("path", { d: "M322 71H430", stroke: "#c98b52", "stroke-width": 5 });
    const cook = new Creature(stage, 171);
    const hat = stage.add("path", {
      d: "M-20 0V-14Q-34 -18 -28 -32Q-20 -42 -9 -36Q0 -48 11 -36Q24 -42 29 -30Q32 -17 20 -14V0Z",
      fill: "#ffffff",
      stroke: INK,
      "stroke-width": 4,
    });
    const flames = [0, 1, 2].map(() =>
      stage.add("path", { d: "M0 0Q-9 -9 0 -23Q9 -9 0 0Z", fill: "#ff7b2e" }),
    );
    const pan = stage.add("path", {
      d: "M-24 -5H24L18 7H-18ZM24 -4H44",
      fill: "#39435a",
      stroke: INK,
      "stroke-width": 4,
      "stroke-linejoin": "round",
    });
    const food = stage.add("rect", {
      x: -9,
      y: -9,
      width: 18,
      height: 13,
      fill: "#ffc93c",
      stroke: INK,
      "stroke-width": 3,
    });
    stage.add("rect", {
      x: 222,
      y: 118,
      width: 216,
      height: 46,
      fill: paint("#8e4a2b", "#3b2130"),
      stroke: INK,
      "stroke-width": 5,
    });
    words(stage, 330, 148, "engine", 18, "#ffffff");
    const guest = new Creature(stage, 172);
    stage.add("path", {
      d: "M8 128H88M48 130V166M28 166H68",
      stroke: paint(INK, "#9a7aa8"),
      "stroke-width": 7,
      "stroke-linecap": "round",
    });
    words(stage, 14, 192, "your app", 18, "#ffffff");
    const waiter = new Creature(stage, 173);
    const bow = stage.add("path", {
      d: "M0 0L-11 -7V7ZM0 0L11 -7V7Z",
      fill: "#e23b5a",
      stroke: INK,
      "stroke-width": 2.5,
    });
    const note = stage.add("g");
    note.add("rect", {
      x: -13,
      y: -17,
      width: 26,
      height: 30,
      fill: "#ffffff",
      stroke: INK,
      "stroke-width": 3,
    });
    note.add("path", { d: "M-7 -9H7M-7 -2H7M-7 5H2", stroke: "#7d8a9f", "stroke-width": 2.5 });
    const plate = stage.add("g");
    plate.add("path", {
      d: "M-26 0H26L16 8H-16Z",
      fill: "#ffffff",
      stroke: INK,
      "stroke-width": 3.5,
    });
    for (const [index, fill] of ["#8fe36a", "#ffc93c", "#58c4dc"].entries())
      plate.add("rect", {
        x: -20 + index * 14,
        y: -14,
        width: 13,
        height: 13,
        fill,
        stroke: INK,
        "stroke-width": 3,
      });

    return (time, pointer) => {
      const t = time % ROUND;
      const goes = smooth(between(t, 1.1, 2.4));
      const back = smooth(between(t, 4.6, 5.9));
      const way = goes - back;
      const walks = (t > 1.1 && t < 2.4) || (t > 4.6 && t < 5.9);
      const step = walks ? Math.abs(Math.sin(time * 11)) : 0;
      const x = mix(134, 186, way);
      const y = FLOOR + 14 - step * 7;
      const has_note = t > 0.8 && t < 2.6;
      const has_plate = t > 4.4 && t < 6.4;
      const cooks = t > 2.6 && t < 4.4;
      const toss = cooks ? hump(((t - 2.6) / 0.9) % 1) : 0;
      waiter.draw(
        {
          x,
          y,
          size: 0.95,
          turn: walks ? Math.sin(time * 11) * 5 : 0,
          look: [t < 1 || back > 0 ? -1 : 1, 0],
          hand: { x: back > 0 && t < 7 ? -42 : 42, y: -52, reach: has_note || has_plate ? 1 : 0 },
          curious: t > 7,
        },
        time,
        pointer,
      );
      bow.set({ transform: `translate(${x} ${y - 9})` });
      note.set({
        opacity: has_note ? 1 : 0,
        transform: `translate(${x + 42} ${y - 66}) rotate(${Math.sin(time * 5) * 6})`,
      });
      const served = smooth(between(t, 6, 6.5));
      plate.set({
        opacity: t > 4.4 && t < 8.6 ? 1 : 0,
        transform: `translate(${mix(x + (back > 0 ? -42 : 42), 48, served)} ${mix(y - 62, 117, served)})`,
      });
      guest.draw(
        {
          x: -26,
          y: FLOOR + 6,
          size: 0.95,
          skin: "#7fb2ff",
          look: [1, t > 6 ? 0.4 : 0],
          squash: t > 6.6 && t < 8.4 ? Math.sin(time * 12) * 0.06 : 0,
          hand: {
            x: 40,
            y: -66 + Math.sin(time * 10) * 5,
            reach: between(t, 0.1, 0.3) * (1 - between(t, 0.9, 1.1)),
          },
        },
        time,
      );
      cook.draw(
        {
          x: 278,
          y: 126,
          size: 0.86,
          skin: "#ff9d4d",
          look: [cooks ? 0.9 : -0.8, cooks ? -toss : 0],
          hand: { x: 40, y: -13, reach: cooks ? 1 : 0 },
        },
        time,
      );
      hat.set({ transform: `translate(278 82) rotate(${toss * 5})` });
      pan.set({ transform: `translate(${344 - toss * 3} ${108 - toss * 5})` });
      food.set({
        transform: `translate(344 ${100 - toss * 34}) rotate(${toss * 180})`,
        opacity: cooks ? 1 : 0,
      });
      for (const [index, flame] of flames.entries())
        flame.set({
          opacity: cooks ? 1 : 0,
          transform: `translate(${330 + index * 14} 120) scale(1 ${0.5 + Math.abs(Math.sin(time * 9 + index * 2)) * 0.35})`,
        });
    };
  },
};

export default scene;
