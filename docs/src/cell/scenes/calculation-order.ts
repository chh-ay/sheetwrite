// Four cells sleep on their shelves, tied by strings to the cells that they read. A new
// number wakes the first; the pull goes along the strings. C1 reads two cells, so it has to
// wait for the slower one. D1 reads none of them and sleeps on.
import { Creature, INK, Snore } from "../creature.js";
import { between, hump, mix, onCurve, slowDown, smooth, speedUp, spring } from "../motion.js";
import { inFineUnits, pointerInFineUnits } from "../scenery.js";
import { paint, type Scene, type Shape } from "../stage.js";

const SIZE = 1.25;
const SHELF = paint("#c98256", "#4b3a86");
const SHELF_EDGE = paint("#a9653d", "#382a6b");
const STRING = paint("#b0533a", "#8f7be0");
const PULL = "#ffb01f";
const ROUND = 13;

const CELLS = [
  { name: "A1", formula: "", x: 110, y: 236, first: "3", second: "5" },
  { name: "B1", formula: "=A1*2", x: 330, y: 116, first: "6", second: "10" },
  { name: "C1", formula: "=A1+B1", x: 574, y: 236, first: "9", second: "15" },
  { name: "D1", formula: "=9*9", x: 624, y: 92, first: "81", second: "81" },
] as const;
type Point = readonly [number, number];
const STRINGS: readonly { from: Point; over: Point; to: Point }[] = [
  { from: [168, 196], over: [200, 80], to: [270, 78] },
  { from: [168, 214], over: [330, 262], to: [512, 206] },
  { from: [390, 78], over: [464, 96], to: [526, 158] },
];

function shelf(stage: Shape, x: number, y: number, width: number, name: string, formula: string) {
  stage.add("rect", { x, y, width, height: 38, rx: 3, fill: SHELF });
  stage.add("rect", { x, y, width, height: 6, fill: SHELF_EDGE });
  const label = stage.add("text", {
    class: "cell-code",
    x: x + 14,
    y: y + 31,
    "font-size": 25,
    fill: paint("#ffffff", "#e9e3ff"),
  });
  label.setText(formula === "" ? name : `${name}  ${formula}`);
}

const scene: Scene = {
  still: 6.05,
  build(card) {
    const stage = inFineUnits(card);
    stage.add("rect", { width: 720, height: 300, fill: paint("#ffe1cc", "#231a4d") });
    for (let stripe = 0; stripe < 12; stripe++) {
      stage.add("rect", {
        x: stripe * 60,
        width: 30,
        height: 300,
        fill: paint("#ffd7bd", "#271e55"),
      });
    }
    const strings = STRINGS.map(({ from, over, to }) =>
      stage.add("path", {
        d: `M${from.join(" ")}Q${over.join(" ")} ${to.join(" ")}`,
        fill: "none",
        stroke: STRING,
        "stroke-width": 4,
        "stroke-linecap": "round",
      }),
    );
    const pulls = STRINGS.map(() =>
      stage.add("circle", { r: 9, fill: PULL, stroke: INK, "stroke-width": 3 }),
    );
    shelf(stage, 34, 236, 152, "A1", "");
    shelf(stage, 226, 116, 196, "B1", "=A1*2");
    shelf(stage, 446, 236, 236, "C1", "=A1+B1");
    shelf(stage, 512, 92, 194, "D1", "=9*9");
    const cells = CELLS.map((_, index) => new Creature(stage, index + 5));
    const snores = CELLS.map(() => new Snore(stage, paint("#a9653d", "#b9a8ff")));
    const numbers = [1, 2, 3].map((number) => {
      const flag = stage.add("g");
      flag.add("circle", { r: 18, fill: PULL, stroke: INK, "stroke-width": 3.5 });
      flag.add(
        "text",
        { class: "cell-value", y: 9, "font-size": 25, "text-anchor": "middle", fill: INK },
        String(number),
      );
      return flag;
    });
    const tile = stage.add("g");
    tile.add("rect", {
      x: -24,
      y: -22,
      width: 48,
      height: 44,
      fill: "#ffffff",
      stroke: INK,
      "stroke-width": 4,
    });
    const tile_number = tile.add("text", {
      class: "cell-value",
      y: 9,
      "font-size": 27,
      "text-anchor": "middle",
      fill: INK,
    });

    return (time, card_pointer) => {
      const pointer = pointerInFineUnits(card_pointer);
      const t = time % ROUND;
      const is_odd = Math.floor(time / ROUND) % 2 === 1;
      const before = (index: number): string =>
        (is_odd ? CELLS[index]?.second : CELLS[index]?.first) ?? "";
      const after = (index: number): string =>
        (is_odd ? CELLS[index]?.first : CELLS[index]?.second) ?? "";

      // When each cell is woken, and when it knows its new number.
      const wakes = [1.3, 2.6, 2.9];
      const knows = [1.3, 3.7, 5.6];
      const sleeps = 8.2;

      const fall = speedUp(between(t, 0.7, 1.25));
      tile_number.setText(after(0));
      tile.set({
        opacity: t > 0.65 && t < 1.3 ? 1 : 0,
        transform: `translate(110 ${mix(-40, 150, fall)}) rotate(${fall * -14})`,
      });

      const ways = [between(t, 1.6, 2.6), between(t, 1.6, 2.9), between(t, 3.9, 4.8)];
      for (const [index, pull] of pulls.entries()) {
        const way = ways[index] ?? 0;
        const line = STRINGS[index];
        if (line === undefined) continue;

        const at = onCurve(line.from, line.over, line.to, smooth(way));
        pull.set({ cx: at.x, cy: at.y, opacity: way > 0 && way < 1 ? 1 : 0 });
        const swing = way > 0 && way < 1 ? Math.sin(time * 30) * 5 * hump(way) : 0;
        strings[index]?.set({
          d: `M${line.from.join(" ")}Q${line.over[0]} ${line.over[1] + swing} ${line.to.join(" ")}`,
        });
      }

      for (const [index, cell] of cells.entries()) {
        const place = CELLS[index];
        if (place === undefined) continue;
        const wake = wakes[index];
        const know = knows[index];
        if (wake === undefined || know === undefined) {
          cell.draw(
            { x: place.x, y: place.y, size: SIZE, open: 0, squash: 0.05, value: place.first },
            time * 0.6,
          );
          snores[index]?.draw(place.x + 34, place.y - 70, 1.35, time);
          continue;
        }

        const is_new = t >= know;
        const is_waiting = index === 2 && t > wake && t < 4.8;
        const is_thinking = !is_new && t > (index === 2 ? 4.8 : wake);
        const awake =
          smooth(between(t, wake, wake + 0.25)) * (1 - smooth(between(t, sleeps, sleeps + 0.5)));
        const pop = is_new ? hump(between(t, know, know + 0.5)) : 0;
        const startled = index === 0 ? hump(between(t, 1.22, 1.5)) * 0.3 : 0;
        const settle = hump(between(t, know + 0.42, know + 0.66)) * 0.2;
        const looks: readonly [number, number] = is_waiting
          ? [-0.9, -0.7]
          : is_thinking
            ? [Math.sin(time * 5) * 0.8, -0.9]
            : index === 0
              ? [0.9, -0.3]
              : index === 1
                ? [t < 4.8 ? 0.9 : 0, 0.6]
                : [0, 0];
        cell.draw(
          {
            x: place.x,
            y: place.y - pop * 26,
            size: SIZE,
            squash: startled + settle + (is_thinking ? Math.sin(time * 16) * 0.035 : 0),
            open: awake,
            lid: is_waiting ? 0.55 : 0,
            look: looks,
            value: is_new ? after(index) : is_thinking ? "=" : before(index),
            hand: {
              x: 22 + Math.sin(time * 16) * 2,
              y: -72 + Math.cos(time * 16) * 2,
              reach: is_thinking ? smooth(between(t, know - 0.8, know - 0.6)) : 0,
            },
            curious: is_new && t > know + 0.9,
          },
          time,
          pointer,
        );
        snores[index]?.draw(
          place.x + (index === 2 ? -96 : 34),
          place.y - 70,
          1.35,
          time + index,
          1 - awake,
        );

        const shown =
          spring(between(t, know + 0.15, know + 0.75)) *
          (1 - slowDown(between(t, sleeps + 0.3, sleeps + 0.7)));
        numbers[index]?.set({
          opacity: shown > 0.02 ? 1 : 0,
          transform: `translate(${place.x + (index === 2 ? 48 : -46)} ${place.y - 84 - pop * 12}) scale(${shown})`,
        });
      }
    };
  },
};

export default scene;
