// The app keeps the objects, the grid shows them as rows, and every change crosses the bridge,
// from either side.
import { Creature, INK } from "../creature.js";
import { between, hump, mix, quiver, smooth } from "../motion.js";
import { band, CARD, MARGIN, words } from "../scenery.js";
import { paint, type Scene } from "../stage.js";

const ROUND = 9;
const ROAD = 142;
const HOMES = [
  { x: 8, name: "your object", fill: "#7f8cff" },
  { x: 352, name: "its row", fill: "#3edc9b" },
] as const;

const scene: Scene = {
  ...CARD,
  margin: MARGIN,
  still: 2.2,
  build(stage) {
    band(stage, paint("#c8f0ff", "#0f1c40"));
    stage.add("path", {
      d: "M-70 116L10 64L80 116L190 52L300 118L360 78L430 116V204H-70Z",
      fill: paint("#a5dcef", "#1a2c5c"),
    });
    band(stage, paint("#3e9fd0", "#0a2547"), 170, 40);
    const waves = stage.add("path", {
      d: Array.from({ length: 12 }, (_, index) => `M${-80 + index * 44} 188q11 -7 22 0`).join(""),
      fill: "none",
      stroke: paint("#86cdee", "#1f4b7c"),
      "stroke-width": 3,
      "stroke-linecap": "round",
    });
    stage.add("path", {
      d: "M-70 142H76V204H-70ZM284 142H430V204H284Z",
      fill: paint("#6d8f4e", "#1b3a35"),
      stroke: INK,
      "stroke-width": 4.5,
    });
    const ropes = stage.add("path", { fill: "none", stroke: INK, "stroke-width": 4 });
    const planks = Array.from({ length: 11 }, () =>
      stage.add("rect", {
        x: -9,
        y: -4,
        width: 17,
        height: 9,
        fill: "#d99058",
        stroke: INK,
        "stroke-width": 3,
      }),
    );
    stage.add("path", {
      d: "M76 146V96M284 146V96",
      stroke: INK,
      "stroke-width": 9,
      "stroke-linecap": "round",
    });
    const homes = HOMES.map(({ x, name, fill }) => {
      const all = stage.add("g", { transform: `translate(${x} ${ROAD})` });
      all.add("rect", {
        x: -56,
        y: -78,
        width: 112,
        height: 78,
        fill: "#ffffff",
        stroke: INK,
        "stroke-width": 5,
      });
      all.add("rect", { x: -53.5, y: -75.5, width: 107, height: 25, fill });
      words(all, 0, -57, name, 16.5, INK);
      words(all, -24, -20, "units", 17, "#55657a");
      return words(all, 28, -19, "", 23, INK);
    });
    const runner = new Creature(stage, 291);

    return (time, pointer) => {
      const t = time % ROUND;
      const is_first = Math.floor(time / ROUND) % 2 === 0;
      const old = is_first ? "128" : "95";
      const mid = is_first ? "140" : "150";
      const last = is_first ? "95" : "128";
      const there = smooth(between(t, 1, 3.2));
      const back = smooth(between(t, 5.4, 7.6));
      const way = there - back;
      const walks = (there > 0 && there < 1) || (back > 0 && back < 1);
      homes[0]?.setText(t > 7.7 ? last : t > 0.7 ? mid : old);
      homes[1]?.setText(t > 5 ? last : t > 3.3 ? mid : old);
      const x = mix(100, 260, way);
      const sag = (at: number): number =>
        Math.sin(((at - 76) / 208) * Math.PI) * 15 +
        Math.max(0, 1 - Math.abs(at - x) / 46) * (walks ? 5 : 0);
      for (const [index, plank] of planks.entries()) {
        const at = 86 + index * 18.8;
        plank.set({
          transform: `translate(${at} ${ROAD + sag(at)}) rotate(${Math.cos(((at - 76) / 208) * Math.PI) * 12})`,
        });
      }
      ropes.set({
        d: `M76 98Q180 ${128 + Math.sin(time * 6) * (walks ? 2 : 0)} 284 98M76 142Q180 172 284 142`,
      });
      const step = walks ? Math.abs(Math.sin(time * 9)) : 0;
      const side = t < 4.3 ? 1 : -1;
      runner.draw(
        {
          x,
          y:
            ROAD +
            sag(x) -
            2 -
            step * 7 -
            hump(between(t, 3.4, 3.8)) * 12 -
            hump(between(t, 7.8, 8.2)) * 12,
          size: 0.8,
          skin: "#ffc93c",
          value: t < 0.7 || t > 8.4 ? "" : t < 5 ? mid : last,
          valueSize: 23,
          turn: walks ? Math.sin(time * 9) * 5 : 0,
          look: [walks ? side : t < 1 ? -1 : t < 5.4 ? 1 : -1, 0],
          squash: quiver(between(t, 3.8, 4.6)) * 0.12,
          curious: !walks,
        },
        time,
        pointer,
      );
      waves.set({ transform: `translate(${Math.sin(time) * 10} 0)` });
    };
  },
};

export default scene;
