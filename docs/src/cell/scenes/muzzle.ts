// A text that looks like a formula could bite in another program. On its way into the CSV file
// it gets an apostrophe, and then it is only a text.
import { Creature, INK } from "../creature.js";
import { between, hump, mix, quiver, smooth, speedUp } from "../motion.js";
import { band, CARD, MARGIN, words } from "../scenery.js";
import { paint, type Scene } from "../stage.js";

const EACH = 5;
const FLOOR = 162;
const GUESTS = [
  { text: "=1+1", safe: "'=1+1", isWild: true },
  { text: "Hello", safe: "Hello", isWild: false },
] as const;

const scene: Scene = {
  ...CARD,
  margin: MARGIN,
  still: 2.5,
  build(stage) {
    band(stage, paint("#d9e8a8", "#17251f"));
    stage.add("path", {
      d: "M-70 128Q20 84 130 122T300 110T430 126V170H-70Z",
      fill: paint("#b6cf74", "#23392c"),
    });
    band(stage, paint("#7a8f3f", "#0a130e"), FLOOR, 50);
    stage.add("path", {
      d: "M286 166V32H388L416 60V166Z",
      fill: "#ffffff",
      stroke: INK,
      "stroke-width": 5,
      "stroke-linejoin": "round",
    });
    stage.add("path", {
      d: "M388 32V60H416Z",
      fill: "#cfd8ea",
      stroke: INK,
      "stroke-width": 5,
      "stroke-linejoin": "round",
    });
    words(stage, 338, 62, ".csv", 24, INK);
    stage.add("rect", {
      x: 304,
      y: 82,
      width: 94,
      height: 84,
      fill: "#39435a",
      stroke: INK,
      "stroke-width": 5,
    });
    const guard = new Creature(stage, 342);
    const guest = new Creature(stage, 341);
    const teeth = stage.add("path", {
      d: "M-24 0L-18 9L-12 0L-6 9L0 0L6 9L12 0L18 9L24 0Z",
      fill: "#ffffff",
      stroke: INK,
      "stroke-width": 2.5,
      "stroke-linejoin": "round",
    });
    const horns = stage.add("path", {
      d: "M-34 2Q-38 -14 -26 -20Q-26 -8 -18 2ZM34 2Q38 -14 26 -20Q26 -8 18 2Z",
      fill: "#ffc93c",
      stroke: INK,
      "stroke-width": 4,
      "stroke-linejoin": "round",
    });
    const door = stage.add("rect", {
      x: 304,
      y: 82,
      width: 94,
      fill: "#58c4dc",
      stroke: INK,
      "stroke-width": 5,
    });
    const mark = stage.add("path", {
      d: "M-8 -16H8L4 10H-4Z",
      fill: "#ff5fa2",
      stroke: INK,
      "stroke-width": 4,
      "stroke-linejoin": "round",
    });

    return (time, pointer) => {
      const {
        text,
        safe,
        isWild: is_wild,
      } = GUESTS[Math.floor(time / EACH) % GUESTS.length] ?? GUESTS[0];
      const t = time % EACH;
      const comes = smooth(between(t, 0, 1.2));
      const enters = smooth(between(t, 3, 4.1));
      const lands = 1.95;
      const drops = speedUp(between(t, 1.55, lands));
      const tame = !is_wild || t > lands;
      const walks = t < 1.2 || (t > 3 && t < 4.1);
      const x = mix(-120, 128, comes) + enters * 222;
      const y = FLOOR + 6 - (walks ? Math.abs(Math.sin(time * 10)) * 7 : 0);
      const growl = !tame && t > 1 ? Math.sin(time * 38) * 2 : 0;
      const open = smooth(between(t, 2.6, 3)) * (1 - smooth(between(t, 4.2, 4.6)));
      guest.draw(
        {
          x: x + growl,
          y,
          size: 1.08,
          width: 88,
          skin: tame ? "#8fe36a" : "#ff6b5e",
          value: tame ? safe : text,
          valueSize: 24,
          squash: quiver(between(t, lands, lands + 0.9)) * (is_wild ? 0.24 : 0),
          look: [1, 0],
          lid: tame ? 0 : 0.45,
          turn: walks ? Math.sin(time * 10) * 4 : 0,
          opacity: t > 4.35 ? 0 : 1,
          curious: t > 2.1 && t < 2.9,
        },
        time,
        pointer,
      );
      teeth.set({ opacity: tame ? 0 : 1, transform: `translate(${x + growl} ${y - 38})` });
      horns.set({
        opacity: tame ? 0 : 1,
        transform: `translate(${x + growl} ${y - 72}) scale(1.05)`,
      });
      door.set({ height: 84 * (1 - open) });
      const nods = !is_wild ? hump(between(t, 1.6, 2)) : 0;
      const throws = is_wild ? hump(between(t, 1.3, 1.9)) : 0;
      guard.draw(
        {
          x: 236,
          y: FLOOR + 26 + nods * 5,
          size: 0.92,
          look: [t < 3.4 ? -1 : 1, 0],
          hand: {
            x: -42,
            y: -46 - throws * 20,
            reach: is_wild ? between(t, 0.5, 0.9) * (1 - between(t, 2.1, 2.5)) : 0,
          },
          curious: t > 4.2,
        },
        time,
        pointer,
      );
      mark.set({
        opacity: is_wild && t > 0.6 && t < lands + 0.02 ? 1 : 0,
        transform: `translate(${mix(197, x - 34, drops)} ${mix(136, y - 46, drops) - hump(drops) * 46}) scale(${0.95}) rotate(${drops * 360})`,
      });
    };
  },
};

export default scene;
