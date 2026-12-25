// Every change goes through one gate into the workbook. Edits of the reader get two stamps:
// they can be undone, and they are sent to the others. What the others sent gets neither.
import { Creature, INK } from "../creature.js";
import { between, hump, mix, quiver, smooth } from "../motion.js";
import { band, CARD, MARGIN, words } from "../scenery.js";
import { paint, type Scene } from "../stage.js";

const EACH = 5;
const FLOOR = 156;
const GUESTS = [
  { name: "your edit", skin: "#3edc9b", isOwn: true },
  { name: "from the others", skin: "#ff9d4d", isOwn: false },
] as const;

const scene: Scene = {
  ...CARD,
  margin: MARGIN,
  still: 2.7,
  build(stage) {
    band(stage, paint("#ffe0ef", "#20132e"));
    stage.add("circle", { cx: 60, cy: 52, r: 30, fill: paint("#ffb3d2", "#f3e6ff") });
    stage.add("path", {
      d: "M262 160V60H276V44H292V60H310V44H326V60H344V44H360V60H378V44H394V60H430V160Z",
      fill: paint("#9a86d8", "#3a2d63"),
      stroke: INK,
      "stroke-width": 5,
      "stroke-linejoin": "round",
    });
    stage.add("path", {
      d: "M310 160V116Q346 72 382 116V160Z",
      fill: "#2a1d4d",
      stroke: INK,
      "stroke-width": 5,
    });
    words(stage, 346, 82, "workbook", 17, "#ffffff");
    band(stage, paint("#7a4a9c", "#0e0716"), FLOOR, 50);
    const guests = GUESTS.map((_, index) => new Creature(stage, 361 + index));
    const stamps = ["undo", "send"].map((name, index) => {
      const press = stage.add("g");
      press.add("rect", {
        x: -5,
        y: -86,
        width: 10,
        height: 66,
        fill: "#cfd8ea",
        stroke: INK,
        "stroke-width": 3.5,
      });
      press.add("rect", {
        x: -28,
        y: -24,
        width: 56,
        height: 26,
        fill: index === 0 ? "#ffc93c" : "#58c4dc",
        stroke: INK,
        "stroke-width": 4,
      });
      words(press, 0, -5, name, 17, INK);
      return press;
    });
    const marks = ["#ffc93c", "#58c4dc"].map((fill, index) => {
      const mark = stage.add("g");
      mark.add("circle", { r: 13, fill, stroke: INK, "stroke-width": 3.5 });
      mark.add(
        "path",
        index === 0
          ? {
              d: "M6 5Q7 -5 -4 -4M0 -9L-6 -4L0 1",
              fill: "none",
              stroke: INK,
              "stroke-width": 3.5,
              "stroke-linecap": "round",
              "stroke-linejoin": "round",
            }
          : {
              d: "M-7 0L8 -6L3 7L-1 2Z",
              fill: INK,
              stroke: INK,
              "stroke-width": 2,
              "stroke-linejoin": "round",
            },
      );
      return mark;
    });
    const name = words(stage, 0, FLOOR + 34, "", 18, "#ffffff");

    return (time, pointer) => {
      const now = Math.floor(time / EACH) % GUESTS.length;
      const t = time % EACH;
      const { name: called, isOwn: is_own } = GUESTS[now] ?? GUESTS[0];
      const stops = [40, 160] as const;
      const x = is_own
        ? mix(
            mix(-110, stops[0], smooth(between(t, 0, 0.9))),
            stops[1],
            smooth(between(t, 1.5, 2.2)),
          ) +
          smooth(between(t, 2.9, 4)) * 186
        : mix(-110, 346, smooth(between(t, 0.2, 3.6)));
      const walks = is_own
        ? t < 0.9 || (t > 1.5 && t < 2.2) || (t > 2.9 && t < 4)
        : t > 0.2 && t < 3.6;
      const y = FLOOR + 6 - (walks ? Math.abs(Math.sin(time * 10)) * 7 : 0);
      const inside = between(t, is_own ? 3.9 : 3.4, is_own ? 4.3 : 3.8);
      const hits = is_own ? [between(t, 1, 1.4), between(t, 2.3, 2.7)] : [0, 0];
      name.setText(called);
      name.set({ x: Math.min(300, Math.max(-6, x)), opacity: 1 - inside });
      for (const [index, guest] of guests.entries()) {
        const { skin } = GUESTS[index] ?? GUESTS[0];
        guest.draw(
          {
            x,
            y,
            size: 0.95 - inside * 0.35,
            skin,
            opacity: index === now && inside < 1 ? 1 : 0,
            look: [1, hits.some((hit) => hit > 0 && hit < 1) ? -1 : 0],
            turn: walks ? Math.sin(time * 10) * 4 : 0,
            squash:
              hits.reduce((sum, hit) => sum + hump(hit) * 0.24, 0) +
              quiver(between(t, 2.7, 3.3)) * (is_own ? 0.08 : 0),
            hand: is_own ? undefined : { x: 38, y: -58 + Math.sin(time * 9) * 5, reach: 1 },
            curious: !walks,
          },
          time,
          pointer,
        );
      }
      for (const [index, press] of stamps.entries())
        press.set({
          transform: `translate(${stops[index] ?? 0} ${62 + hump(hits[index] ?? 0) * 46})`,
        });
      for (const [index, mark] of marks.entries())
        mark.set({
          opacity: (hits[index] ?? 0) > 0.5 && inside < 0.5 ? 1 : 0,
          transform: `translate(${x - 26 + index * 52} ${y - 54}) scale(${0.85 + hump(between(hits[index] ?? 0, 0.5, 1)) * 0.3})`,
        });
    };
  },
};

export default scene;
