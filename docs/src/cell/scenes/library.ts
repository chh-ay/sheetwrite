// The reference is a library: the cell rolls along the shelves on its ladder and pulls out
// exactly the book you asked for.
import { Creature, INK } from "../creature.js";
import { between, chance, hump, mix, quiver, smooth } from "../motion.js";
import { band, CARD, MARGIN, words } from "../scenery.js";
import { paint, type Scene } from "../stage.js";

const EACH = 3.2;
const SHELVES = [66, 124, 182] as const;
const STOPS = [
  { x: 262, shelf: 0, letter: "S" },
  { x: 82, shelf: 1, letter: "E" },
  { x: 306, shelf: 2, letter: "V" },
  { x: 128, shelf: 0, letter: "G" },
] as const;
const COLORS = [
  "#ff5fa2",
  "#ff7b54",
  "#ffc93c",
  "#8fe36a",
  "#58c4dc",
  "#7f8cff",
  "#b99bff",
  "#ffffff",
] as const;

const scene: Scene = {
  ...CARD,
  margin: MARGIN,
  still: 2,
  build(stage) {
    band(stage, paint("#a85f3b", "#26131b"));
    for (const [shelf, y] of SHELVES.entries()) {
      band(stage, paint("#7d3f27", "#180b12"), y - 50, 50);
      let x = -68;
      for (let book = 0; x < 426; book++) {
        const wide = 10 + Math.floor(chance(book + shelf * 40) * 9);
        const high = 28 + chance(book + shelf * 40 + 7) * 17;
        if (chance(book + shelf * 40 + 3) > 0.1)
          stage.add("rect", {
            x,
            y: y - high,
            width: wide,
            height: high,
            fill: COLORS[Math.floor(chance(book + shelf * 40 + 11) * COLORS.length)] ?? "",
            stroke: INK,
            "stroke-width": 2.5,
          });
        x += wide + 1;
      }
      band(stage, paint("#d99058", "#4a2a2b"), y, 8);
    }
    const ladder = stage.add("g");
    ladder.add("path", {
      d: "M-24 0V204M24 0V204M-24 40H24M-24 78H24M-24 116H24M-24 154H24M-24 190H24",
      stroke: INK,
      "stroke-width": 9,
      "stroke-linecap": "round",
    });
    ladder.add("path", {
      d: "M-24 0V204M24 0V204M-24 40H24M-24 78H24M-24 116H24M-24 154H24M-24 190H24",
      stroke: "#ffd08a",
      "stroke-width": 4,
      "stroke-linecap": "round",
    });
    const cell = new Creature(stage, 191);
    const book = stage.add("g");
    const cover = book.add("rect", {
      x: -21,
      y: -28,
      width: 42,
      height: 52,
      stroke: INK,
      "stroke-width": 4,
    });
    book.add("path", { d: "M-13 -28V24", stroke: INK, "stroke-width": 3 });
    const title = words(book, 4, 7, "", 25, INK);

    return (time, pointer) => {
      const now = Math.floor(time / EACH) % STOPS.length;
      const t = time % EACH;
      const from = STOPS[(now + STOPS.length - 1) % STOPS.length] ?? STOPS[0];
      const to = STOPS[now] ?? STOPS[0];
      const rolls = smooth(between(t, 0, 0.9));
      const climbs = smooth(between(t, 0.45, 1.1));
      const lean = hump(between(t, 0, 0.9)) * Math.sign(to.x - from.x);
      const x = mix(from.x, to.x, rolls);
      const y = mix(SHELVES[from.shelf] ?? 0, SHELVES[to.shelf] ?? 0, climbs) + 4;
      const side = to.x > 180 ? -1 : 1;
      const pulls = smooth(between(t, 1.2, 1.6));
      const puts = smooth(between(t, 2.7, 3.05));
      ladder.set({ transform: `translate(${x} 0) skewX(${lean * -5})` });
      const at = { x: 58 * side, y: -36 };
      cell.draw(
        {
          x,
          y,
          size: 0.94,
          turn: lean * -10,
          squash: quiver(between(t, 0.9, 1.6)) * 0.14,
          look: [pulls > 0 ? side * 0.9 : Math.sign(to.x - from.x) * (rolls < 1 ? 1 : 0), 0],
          hand: { x: at.x - 18 * side, y: at.y + 16, reach: pulls - puts },
          curious: t > 2 && t < 2.6,
        },
        time,
        pointer,
      );
      const shown = pulls - puts;
      cover.set({ fill: COLORS[(now * 3) % 7] ?? "" });
      title.setText(to.letter);
      book.set({
        opacity: shown > 0.03 ? 1 : 0,
        transform: `translate(${x + at.x * 0.94} ${y + at.y}) rotate(${Math.sin(time * 4) * 4 * shown}) scale(${Math.max(0.01, shown * 0.95)})`,
      });
    };
  },
};

export default scene;
