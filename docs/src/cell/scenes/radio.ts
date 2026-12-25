// The canvas is a picture, so somebody has to say what is in it: the cell walks over the
// sheet, and its twin on the radio reads each cell aloud.
import { Creature, INK } from "../creature.js";
import { between, hump, mix, smooth } from "../motion.js";
import { band, CARD, MARGIN, stars, words } from "../scenery.js";
import { paint, type Scene } from "../stage.js";

const STEP = 2;
const TILES = [
  { text: "North", says: "A2, North" },
  { text: "128", says: "B2, 128" },
  { text: "$42", says: "C2, $42" },
] as const;
const ORDER = [0, 1, 2, 1] as const;
const LEFT = -44;
const WIDE = 86;
const TOP = 118;

const scene: Scene = {
  ...CARD,
  margin: MARGIN,
  still: 3.1,
  build(stage) {
    band(stage, paint("#ffc1d6", "#1a1440"));
    stars(stage, 26, 61, 100);
    band(stage, paint("#d9447a", "#0c0a22"), 158, 50);
    const tiles = TILES.map(({ text }, index) => {
      const tile = stage.add("rect", {
        x: LEFT + index * WIDE,
        y: TOP,
        width: WIDE,
        height: 46,
        stroke: INK,
        "stroke-width": 4,
      });
      words(stage, LEFT + (index + 0.5) * WIDE, TOP + 31, text, 21, INK);
      return tile;
    });
    const cell = new Creature(stage, 231);
    const waves = [0, 1, 2].map(() =>
      stage.add("path", {
        fill: "none",
        stroke: "#ffffff",
        "stroke-width": 5,
        "stroke-linecap": "round",
      }),
    );
    const bubble = stage.add("g");
    bubble.add("path", {
      d: "M-74 -20H74V20H52L62 36L32 20H-74Z",
      fill: "#ffffff",
      stroke: INK,
      "stroke-width": 4,
      "stroke-linejoin": "round",
    });
    const says = words(bubble, 0, 7, "", 19, INK);
    const radio = stage.add("g");
    radio.add("path", {
      d: "M30 -62L48 -104",
      stroke: paint(INK, "#c9b8ff"),
      "stroke-width": 5,
      "stroke-linecap": "round",
    });
    radio.add("rect", {
      x: -62,
      y: -64,
      width: 124,
      height: 68,
      rx: 8,
      fill: "#ffc93c",
      stroke: INK,
      "stroke-width": 5,
    });
    radio.add("circle", {
      cx: 33,
      cy: -30,
      r: 21,
      fill: "#4b3b7c",
      stroke: INK,
      "stroke-width": 4,
    });
    const cone = radio.add("circle", { cx: 33, cy: -30, fill: "#8d78cf" });
    radio.add("rect", {
      x: -52,
      y: -54,
      width: 56,
      height: 48,
      fill: "#1c2a4d",
      stroke: INK,
      "stroke-width": 4,
    });
    const twin = new Creature(radio, 232);

    return (time, pointer) => {
      const now = Math.floor(time / STEP) % ORDER.length;
      const t = time % STEP;
      const to = ORDER[now] ?? 0;
      const from = ORDER[(now + ORDER.length - 1) % ORDER.length] ?? 0;
      const way = smooth(between(t, 0, 0.45));
      for (const [index, tile] of tiles.entries())
        tile.set({ fill: index === (t > 0.35 ? to : from) ? "#8ff0c6" : "#ffffff" });
      cell.draw(
        {
          x: LEFT + (mix(from, to, way) + 0.5) * WIDE,
          y: TOP - hump(way) * 34,
          size: 0.95,
          look: [0, 0.9],
          squash: hump(between(t, 0.42, 0.7)) * 0.18,
          curious: t > 1.1,
        },
        time,
        pointer,
      );
      const speaks = between(t, 0.6, 0.72) * (1 - between(t, 1.8, 1.98));
      const voice = t > 0.65 && t < 1.6 ? Math.abs(Math.sin(time * 13)) : 0;
      says.setText(TILES[to]?.says ?? "");
      bubble.set({
        opacity: speaks,
        transform: `translate(${288} ${40 - (1 - speaks) * -8}) scale(${0.85 + speaks * 0.15})`,
      });
      radio.set({ transform: `translate(322 172) rotate(${(voice - 0.3) * 2})` });
      cone.set({ r: 9 + voice * 6 });
      twin.draw(
        {
          x: -24,
          y: -8,
          size: 0.52,
          skin: "#58c4dc",
          look: [voice > 0 ? 1 : 0, voice > 0 ? 0 : 0.5],
          squash: voice * 0.14,
        },
        time,
      );
      for (const [index, wave] of waves.entries()) {
        const out = (time * 1.6 + index / 3) % 1;
        const r = 12 + out * 34;
        wave.set({
          opacity: voice > 0 ? 1 - out : 0,
          d: `M${250 - out * 30} ${142 - r * 0.7}Q${238 - out * 34 - r * 0.3} 142 ${250 - out * 30} ${142 + r * 0.7}`,
        });
      }
    };
  },
};

export default scene;
